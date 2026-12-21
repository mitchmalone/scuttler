//! Agent session monitoring (plans/agent-monitoring.md): scuttler absorbs the
//! sketchybar-agent-status daemon. A unix-socket listener speaks that project's
//! newline-JSON event protocol unchanged — Claude Code hooks (and any future
//! adapter) emit `{session, agent, state, title, detail, tmux}` lines; the
//! store folds them into per-session state for the bar and the `agents` panel.
//! Local IPC only — the socket is a filesystem object, not a network listener
//! (invariant 2 holds).

use std::io::BufRead;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::config::Terminal;
use crate::error::{CmdError, CmdResult};

/// Sessions untouched for this long are pruned — the old daemon kept every
/// idle session forever and the bar filled with week-old ghosts. Default;
/// configurable via `agents.pruneHours`.
const DEFAULT_STALE_SECS: u64 = 12 * 3600;

/// How long a session with *nothing to check* — no tmux pane, no pid — may sit
/// silent before we call it gone. `pruneHours` is a bulk sweep, not a liveness
/// test, and a session offering no evidence of life shouldn't get the same
/// benefit of the doubt as one we merely failed to reach (field report
/// 2026-08-18: a quit agent still on the bar half an hour later). Every current
/// adapter reports a pid, so this only catches legacy records and adapters that
/// don't; both come back on their next event if we called it early.
const UNVERIFIABLE_STALE_SECS: u64 = 15 * 60;

/// Only enabled monitors own a listener. A generation invalidates old connections
/// even when the user turns monitoring straight back on.
struct Listener {
    thread: std::thread::JoinHandle<()>,
    stop: std::sync::mpsc::Sender<()>,
}
static LISTENER: Mutex<Option<Listener>> = Mutex::new(None);
static GENERATION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static MONITOR: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static PRUNE_SECS: std::sync::atomic::AtomicU64 =
    std::sync::atomic::AtomicU64::new(DEFAULT_STALE_SECS);

/// Apply settings; called at setup and from the config watcher.
pub fn configure(cfg: &crate::config::AgentsConfig) {
    use std::sync::atomic::Ordering;
    let mut listener = LISTENER.lock().unwrap();
    if cfg.monitor != listener.is_some() {
        MONITOR.store(false, Ordering::Release);
        GENERATION.fetch_add(1, Ordering::SeqCst);
        let mut sessions = SESSIONS.lock().unwrap();
        sessions.clear();
        if cfg.monitor {
            match load(&state_file()) {
                Ok(saved) => *sessions = saved,
                Err(e) => eprintln!("[scuttler agents] load failed: {e}"),
            }
        }
        if let Err(e) = set_listener(&mut listener, cfg.monitor, &socket_path()) {
            sessions.clear();
            eprintln!("[scuttler agents] socket failed: {e}");
        }
        MONITOR.store(listener.is_some(), Ordering::Release);
    }
    PRUNE_SECS.store(u64::from(cfg.prune_hours.max(1)) * 3600, Ordering::Relaxed);
}

fn monitoring() -> bool {
    MONITOR.load(std::sync::atomic::Ordering::Acquire)
}

fn stale_secs() -> u64 {
    PRUNE_SECS.load(std::sync::atomic::Ordering::Relaxed)
}

/// Multiplexer kinds. Free-form on the wire, but these two are the ones the
/// app knows how to group and jump into.
pub const MUX_TMUX: &str = "tmux";
pub const MUX_HERDR: &str = "herdr";

/// One live agent session. Mirrored as `AgentSession` in the frontend.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentSession {
    pub session: String,
    pub agent: String,
    /// Free-form state string from the adapter: working | idle | attention | …
    /// Unknown states render with a fallback glyph, never break.
    pub state: String,
    pub title: String,
    pub detail: String,
    /// Which multiplexer the agent lives in: `tmux`, `herdr`, or empty for
    /// neither. The wire's `tmux` field still means tmux — adapters don't have
    /// to know this field exists.
    #[serde(default)]
    pub mux: String,
    /// Pane id within that multiplexer: `%12` for tmux, `w1:p1` for herdr.
    /// Empty when the agent isn't in one.
    #[serde(alias = "tmux")]
    pub mux_target: String,
    /// Unix seconds of the last event.
    pub updated_at: u64,
    /// Where the pane sits, refreshed at read time from the multiplexer itself
    /// and never trusted from disk: tmux session/window or herdr
    /// workspace/tab. All None when the pane is gone, or there's no pane.
    #[serde(default, alias = "tmux_session")]
    pub mux_group: Option<String>,
    #[serde(default, alias = "tmux_window")]
    pub mux_index: Option<u32>,
    #[serde(default, alias = "tmux_window_name")]
    pub mux_label: Option<String>,
    /// The agent process, when its adapter can name one. Liveness is checked
    /// against `pid` *and* `pid_comm` — a recycled pid running something else
    /// is not our agent.
    #[serde(default)]
    pub pid: Option<u32>,
    /// The pid's command as observed the first time we saw it. Recorded, never
    /// matched against a known agent name: a new adapter needs no reaper change.
    #[serde(default)]
    pub pid_comm: Option<String>,
    /// Unix seconds of the first event — the session's age. 0 in records
    /// persisted before 2026-10-28; readers fall back to `updated_at`.
    #[serde(default)]
    pub started_at: u64,
    /// Unix seconds the current `state` was entered: how long this turn has
    /// run, how long a question has waited. Tool chatter inside a turn keeps
    /// the state and so keeps the stamp.
    #[serde(default)]
    pub state_since: u64,
    /// The screen rule that last decided this session's state (rules.rs), so
    /// the card can say why; `None` until the pane has been looked at.
    #[serde(default)]
    pub rule: Option<String>,
    /// How full the agent's context is, 0–100, only when its window is known
    /// (Claude only: claude_sessions.rs). None means unknown, not empty.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context_pct: Option<u8>,
    /// Context tokens used, when the transcript says, window known or not;
    /// the card shows these raw when `context_pct` is None (DECISIONS
    /// 2026-11-30).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context_tokens: Option<u64>,
    /// The session's own name when its agent reports one (Claude's session
    /// file); the card titles a tile with it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

/// Incoming wire event: an `AgentSession` minus the timestamp, all fields
/// optional-by-default so partial emitters degrade instead of erroring.
#[derive(Debug, Clone, Default, Deserialize)]
struct AgentEvent {
    #[serde(default)]
    session: String,
    #[serde(default)]
    agent: String,
    #[serde(default)]
    state: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    detail: String,
    #[serde(default)]
    tmux: String,
    /// Optional: the agent process's pid, for liveness checks off tmux.
    #[serde(default)]
    pid: Option<u32>,
    /// The emitter is infrastructure (Claude's background daemon: spare and
    /// pty-hosted sessions). Such an event updates a session we already show
    /// but never creates one — unless it carries a prompt, i.e. someone is
    /// actually driving that session (diagnosis 2026-08-19).
    #[serde(default)]
    background: bool,
    /// Present when the event is about a subagent of this session (the Claude
    /// hook's SubagentStart/SubagentStop), not the session itself. Such an
    /// event never changes a known session's state: the parent's own
    /// lifecycle says whether it is working, and a subagent can finish after
    /// the parent's turn ended (Claude's away recap runs one three minutes
    /// after every Stop, which left four cells spinning for a day,
    /// 2026-11-06). The payload is not read; only its presence matters.
    #[serde(default)]
    subagent: Option<serde_json::Value>,
}

static SESSIONS: Mutex<Vec<AgentSession>> = Mutex::new(Vec::new());

/// Snapshot for the bar and panel: fresh sessions only, newest first, each
/// stamped with its current tmux location so the UI can group by session and
/// order by tab.
pub fn list() -> Vec<AgentSession> {
    if !monitoring() {
        return Vec::new();
    }
    let mut all = own_list();
    all.extend(crate::herdr::list());
    all.sort_by(|a, b| {
        b.updated_at
            .cmp(&a.updated_at)
            .then(a.session.cmp(&b.session))
    });
    all
}

/// The sessions *we* keep — hook-fed, reaped, and the only ones that belong in
/// our state file. herdr's are read fresh every time and never persisted: herdr
/// is the durable one, and a stale copy of its agents in our file would outlive
/// the server that owned them (field bug 2026-08-18, caught within a minute of
/// the first live merge).
fn own_list() -> Vec<AgentSession> {
    if !monitoring() {
        return Vec::new();
    }
    let (layout, layout_fresh) = tmux_layout();
    let mut sessions = SESSIONS.lock().unwrap();
    if !monitoring() {
        return Vec::new();
    }
    let now = now_secs();
    let stale = stale_secs();
    let dropped = reap(&mut sessions, &layout, layout_fresh, now, stale, comm_of);
    let reports = claude_reports(&sessions);
    let placed = place_claude(&mut sessions, &reports, &layout);
    let found = discover(&mut sessions, &layout, now);
    let quiet = quiet_claude(&sessions, &reports);
    let looked = look(&mut sessions, &layout, now, &quiet);
    let agreed = reconcile_claude(&mut sessions, &reports, now);
    let dropped = dropped || placed || found || looked || agreed;
    let mut fresh: Vec<AgentSession> = sessions
        .iter()
        .cloned()
        .map(|mut s| {
            let loc = layout.get(&s.mux_target);
            s.mux_group = loc.map(|l| l.session.clone());
            s.mux_index = loc.map(|l| l.window);
            s.mux_label = loc.map(|l| l.window_name.clone());
            s
        })
        .collect();
    fresh.sort_by(|a, b| {
        b.updated_at
            .cmp(&a.updated_at)
            .then(a.session.cmp(&b.session))
    });
    drop(sessions);
    // Reaping is the one mutation that happens on a read; persist it so a
    // restart doesn't resurrect what we just buried. Only our own sessions are
    // persisted — herdr's are appended after, because herdr is the durable one
    // and a stale copy in our file would outlive the server that owned it.
    if dropped {
        if let Err(e) = save(&state_file(), &fresh) {
            eprintln!("[scuttler agents] state save failed: {e}");
        }
    }
    fresh
}

/// Drop sessions whose agent is provably gone, and stamp `pid_comm` the first
/// time a pid is seen. Returns whether anything changed.
///
/// The rules, cheapest first — and every one of them errs towards keeping a
/// session, because a ghost cell is an annoyance while a vanished live agent is
/// a lie:
/// - `pruneHours` is a backstop for sessions nothing can vouch for, never a
///   verdict on one whose pane is listed or whose process is alive (field
///   report 2026-10-28: four agents, silent for days in open panes, swept off
///   the bar while their siblings stayed);
/// - has a tmux pane a `list-panes` read did list → alive, and cheaply: the
///   process table is never consulted for a pane we can see;
/// - otherwise, if a pid is known, it decides: `comm` says gone, or now belongs
///   to a different command → gone, whatever the layout thinks. A missing pane
///   is a question for the process, not a death certificate (field bug
///   2026-08-26: one empty pane read deleted every agent on the bar);
/// - a pid-less session with a pane is reaped only by a *successful* read that
///   didn't list it. A failed read (tmux missing, cold start) reaps nothing;
/// - a session with neither a pane nor a pid can only be judged on silence, and
///   is held to `UNVERIFIABLE_STALE_SECS` rather than the full prune window.
fn reap(
    sessions: &mut Vec<AgentSession>,
    layout: &Layout,
    layout_fresh: bool,
    now: u64,
    stale: u64,
    comm: impl Fn(u32) -> Option<String>,
) -> bool {
    let before = sessions.len();
    let mut stamped = false;
    sessions.retain_mut(|s| {
        // A live pane is proof of life, and a cheap one — settled without
        // waking the process table at all, and whatever the age: idle is a
        // state, not a death.
        if !s.mux_target.is_empty() && layout.contains_key(&s.mux_target) {
            return true;
        }
        let Some(pid) = s.pid else {
            // No process to interrogate. A pane we couldn't find in a layout we
            // couldn't trust is ignorance, and ignorance keeps the session — up
            // to the prune window; one missing from a layout we could trust is
            // the death certificate. With no pane either, silence is the only
            // signal left, and it's held to a much shorter window.
            if !s.mux_target.is_empty() {
                return !layout_fresh && now.saturating_sub(s.updated_at) <= stale;
            }
            return now.saturating_sub(s.updated_at) <= UNVERIFIABLE_STALE_SECS;
        };
        match (comm(pid), s.pid_comm.as_deref()) {
            (None, _) => false,
            (Some(now_comm), Some(seen)) => now_comm == seen,
            (Some(now_comm), None) => {
                s.pid_comm = Some(now_comm);
                stamped = true;
                true
            }
        }
    });
    stamped || sessions.len() != before
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct PaneLocation {
    session: String,
    window: u32,
    window_name: String,
    /// `#{pane_current_command}`: the foreground process name, which names
    /// the agent (rules.rs) or an interpreter to look behind.
    command: String,
    /// `#{pane_tty}`, for the `ps` behind an interpreter.
    tty: String,
    /// `#{pane_title}`: the agent's OSC title, a rule region.
    title: String,
}

type Layout = std::collections::HashMap<String, PaneLocation>;

/// Which reads of the pane list are worth believing. A run that failed is
/// obviously worthless — but so is one that succeeded and found nothing: a tmux
/// server with zero panes doesn't stay running, so an empty answer is a broken
/// read, not an empty world. Believing one is catastrophic, because `reap`
/// treats a trusted layout as a death certificate and every agent here lives in
/// a pane (field bug 2026-08-26: the whole bar emptied, permanently).
fn trusted_layout(parsed: Option<Layout>) -> Option<Layout> {
    parsed.filter(|layout| !layout.is_empty())
}

/// pane id → location from `tmux list-panes -a`, plus whether that layout is a
/// *trusted* one — a read that both succeeded and found panes (`trusted_layout`),
/// cached or not. Cached briefly:
/// list() runs on the 1 Hz bar push and must not pay a process spawn per tick.
///
/// The flag is what lets the reaper treat a missing pane as a dead agent: a
/// layout we failed to fetch says nothing about who is alive.
fn tmux_layout() -> (Layout, bool) {
    use std::time::{Duration, Instant};
    static CACHE: Mutex<Option<(Instant, Layout)>> = Mutex::new(None);
    let mut cache = CACHE.lock().unwrap();
    if let Some((at, layout)) = cache.as_ref() {
        if at.elapsed() < Duration::from_secs(2) {
            return (layout.clone(), true);
        }
    }
    let fresh = trusted_layout(
        tmux_out(&[
            "list-panes",
            "-a",
            "-F",
            "#{pane_id}\t#{session_name}\t#{window_index}\t#{window_name}\t#{pane_current_command}\t#{pane_tty}\t#{pane_title}",
        ])
        .as_deref()
        .map(parse_panes),
    );
    match fresh {
        // Only trustworthy reads are cached: a failed spawn during app cold
        // start used to pin an empty layout for 2s and the bar painted agents
        // without their tmux group borders (field report 2026-08-16). On a
        // failed — or empty, see `trusted_layout` — read, serve the previous
        // layout (if any), marked untrusted, and retry next call: stale panes
        // are better than reaping a live fleet.
        Some(layout) => {
            *cache = Some((Instant::now(), layout.clone()));
            (layout, true)
        }
        None => (
            cache
                .as_ref()
                .map(|(_, layout)| layout.clone())
                .unwrap_or_default(),
            false,
        ),
    }
}

/// A pid's command, or None when no such process exists. Backed by one cached
/// `ps` sweep — built lazily, so a fleet whose panes all turn up in the layout
/// never spawns anything.
fn comm_of(pid: u32) -> Option<String> {
    use std::time::{Duration, Instant};
    type Procs = std::collections::HashMap<u32, String>;
    static CACHE: Mutex<Option<(Instant, Procs)>> = Mutex::new(None);
    let mut cache = CACHE.lock().unwrap();
    let usable = cache
        .as_ref()
        .is_some_and(|(at, _)| at.elapsed() < Duration::from_secs(2));
    if !usable {
        // A failed sweep must not read as "every process died": keep the last
        // good table rather than reporting an empty world.
        if let Some(procs) = ps_procs() {
            *cache = Some((Instant::now(), procs));
        }
    }
    cache
        .as_ref()
        .and_then(|(_, procs)| procs.get(&pid).cloned())
}

fn ps_procs() -> Option<std::collections::HashMap<u32, String>> {
    let out = std::process::Command::new("/bin/ps")
        .args(["-Ao", "pid=,comm="])
        .output()
        .ok()?;
    out.status
        .success()
        .then(|| parse_procs(&String::from_utf8_lossy(&out.stdout)))
}

fn parse_procs(out: &str) -> std::collections::HashMap<u32, String> {
    out.lines()
        .filter_map(|line| {
            let (pid, comm) = line.trim_start().split_once(char::is_whitespace)?;
            let comm = comm.trim();
            if comm.is_empty() {
                return None;
            }
            Some((pid.parse().ok()?, comm.to_owned()))
        })
        .collect()
}

fn parse_panes(out: &str) -> Layout {
    out.lines()
        .filter_map(|line| {
            let mut parts = line.split('\t');
            let pane = parts.next()?.trim();
            let session = parts.next()?.trim();
            let window = parts.next()?.trim().parse().ok()?;
            let window_name = parts.next().unwrap_or_default().trim();
            let command = parts.next().unwrap_or_default().trim();
            let tty = parts.next().unwrap_or_default().trim();
            let title = parts.next().unwrap_or_default().trim();
            (!pane.is_empty() && !session.is_empty()).then(|| {
                (
                    pane.to_owned(),
                    PaneLocation {
                        session: session.to_owned(),
                        window,
                        window_name: strip_status_suffix(window_name).to_owned(),
                        command: command.to_owned(),
                        tty: tty.to_owned(),
                        title: title.to_owned(),
                    },
                )
            })
        })
        .collect()
}

/// Old tmux integrations rename windows with a trailing status tag
/// (`Scuttler [🧑‍🍳]`) — drop it, the cell already shows state.
fn strip_status_suffix(name: &str) -> &str {
    match name.rsplit_once(" [") {
        Some((base, rest)) if rest.ends_with(']') => base.trim_end(),
        _ => name,
    }
}

/// Drop the listening socket on disable. A wake connection releases blocking
/// accept without an idle polling loop. No other thread unlinks the socket.
fn set_listener(
    worker: &mut Option<Listener>,
    enabled: bool,
    path: &std::path::Path,
) -> std::io::Result<()> {
    use std::sync::atomic::Ordering;
    if enabled == worker.is_some() {
        return Ok(());
    }
    if let Some(Listener { thread, stop }) = worker.take() {
        drop(stop);
        if UnixStream::connect(path).is_ok() {
            let _ = thread.join();
        }
        return std::fs::remove_file(path);
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    use std::os::unix::fs::FileTypeExt;
    if std::fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_socket()) {
        std::fs::remove_file(path)?;
    }
    let listener = UnixListener::bind(path)?;
    restrict_permissions(path)?;
    let generation = GENERATION.load(Ordering::SeqCst);
    let (stop, rx) = std::sync::mpsc::channel();
    let thread = std::thread::spawn(move || {
        for stream in listener.incoming() {
            if matches!(
                rx.try_recv(),
                Err(std::sync::mpsc::TryRecvError::Disconnected)
            ) {
                break;
            }
            let Ok(stream) = stream else { continue };
            std::thread::spawn(move || handle(stream, generation));
        }
    });
    *worker = Some(Listener { thread, stop });
    Ok(())
}

fn handle(stream: UnixStream, generation: u64) {
    let current =
        || monitoring() && generation == GENERATION.load(std::sync::atomic::Ordering::SeqCst);
    let _ = stream.set_read_timeout(Some(std::time::Duration::from_secs(5)));
    let reader = std::io::BufReader::new(stream);
    for line in reader.lines() {
        let Ok(line) = line else { break };
        if !current() {
            return;
        }
        let Ok(event) = serde_json::from_str::<AgentEvent>(&line) else {
            continue;
        };
        let session = event.session.clone();
        let applied = {
            let mut sessions = SESSIONS.lock().unwrap();
            if !current() {
                return;
            }
            apply(&mut sessions, event, now_secs())
        };
        if applied {
            poke_look(&session);
            let snapshot = own_list();
            let guard = LISTENER.lock().unwrap();
            if !current() {
                return;
            }
            if let Err(e) = save(&state_file(), &snapshot) {
                eprintln!("[scuttler agents] state save failed: {e}");
            }
            drop(guard);
            // The bar re-snapshots immediately — state flips beat the 1 Hz tick.
            crate::bar::push();
        }
    }
}

/// Fold one event into the session list. Semantics ported from the retired Go
/// store: `ended` deletes; blank title/detail/tmux inherit the previous value;
/// everything else upserts. Nothing is pruned here — liveness is `reap`'s job,
/// on read, where the pane layout and process table are at hand.
fn apply(sessions: &mut Vec<AgentSession>, event: AgentEvent, now: u64) -> bool {
    if event.session.is_empty() || event.agent.is_empty() {
        return false;
    }
    if event.state == "ended" {
        sessions.retain(|s| s.session != event.session);
        return true;
    }
    // A pane we found by looking (a `pane:%N` session) belongs to the hook's
    // session id once the hook speaks: one cell, the hook's name and title.
    let mut inherited_start = 0;
    if !event.tmux.is_empty() {
        if let Some(i) = sessions.iter().position(|s| {
            s.session != event.session
                && s.session.starts_with(DISCOVERED_PREFIX)
                && s.mux_target == event.tmux
        }) {
            inherited_start = sessions[i].started_at;
            sessions.remove(i);
        }
    }
    let previous = sessions.iter().position(|s| s.session == event.session);
    let title = if is_machine_title(&event.title) {
        String::new()
    } else {
        event.title
    };
    if previous.is_none() && event.background && title.is_empty() {
        return false;
    }
    let mut next = AgentSession {
        session: event.session,
        agent: event.agent,
        state: event.state,
        title,
        detail: event.detail,
        mux: if event.tmux.is_empty() {
            String::new()
        } else {
            MUX_TMUX.to_owned()
        },
        mux_target: event.tmux,
        updated_at: now,
        pid: event.pid,
        started_at: now,
        state_since: now,
        ..Default::default()
    };
    if next.state.is_empty() && previous.is_none() {
        next.state = "idle".to_owned();
    }
    if inherited_start != 0 {
        next.started_at = inherited_start;
    }
    if let Some(i) = previous {
        let old = &sessions[i];
        // A stateless event (the hook sends none for notifications and
        // subagents, 2026-11-06) and a subagent event both leave the state
        // alone: the parent's own lifecycle, or the screen, says what it is.
        if next.state.is_empty() || event.subagent.is_some() {
            next.state = old.state.clone();
        }
        next.rule = old.rule.clone();
        if next.title.is_empty() {
            next.title = old.title.clone();
        }
        if next.detail.is_empty() {
            next.detail = old.detail.clone();
        }
        if next.mux_target.is_empty() {
            next.mux_target = old.mux_target.clone();
            next.mux = old.mux.clone();
        }
        if next.pid.is_none() {
            next.pid = old.pid;
        }
        // The comm belongs to the pid that was observed with it.
        if next.pid == old.pid {
            next.pid_comm = old.pid_comm.clone();
        }
        // The clocks: the session is as old as its first event, and the state
        // stamp survives any event that doesn't change the state.
        next.started_at = if old.started_at == 0 {
            old.updated_at
        } else {
            old.started_at
        };
        if next.state == old.state {
            next.state_since = if old.state_since == 0 {
                old.updated_at
            } else {
                old.state_since
            };
        }
        sessions[i] = next;
    } else {
        sessions.push(next);
    }
    true
}

/// Jump to a session's pane by session id, marking a `done` session read
/// (done → read) on the way — "done · unread" wears the filled disc until visited.
///
/// herdr sessions aren't in our store at all: herdr owns their state, so the
/// jump is dispatched straight from the session key it minted.
pub fn jump_session(session_id: &str, terminal: Terminal) -> CmdResult<()> {
    if let Some((herdr_session, pane)) = parse_herdr_key(session_id) {
        if !crate::herdr::focus(herdr_session, pane) {
            return Err(CmdError::Internal("herdr would not focus that pane".into()));
        }
        return crate::terminal::raise_tty(terminal, crate::herdr::client_tty().as_deref());
    }
    let target = {
        let sessions = SESSIONS.lock().unwrap();
        sessions
            .iter()
            .find(|s| s.session == session_id)
            .map(|s| s.mux_target.clone())
            .ok_or_else(|| CmdError::Internal("unknown agent session".into()))?
    };
    if target.is_empty() {
        return Err(CmdError::Internal("session has no pane".into()));
    }
    // Read *after* landing, never before: a jump that goes nowhere used to
    // still consume the blue "done, unread" marker, so a run of failed clicks
    // quietly turned the whole bar green (field report 2026-08-18).
    jump(&target, terminal)?;
    mark_read(&mut SESSIONS.lock().unwrap(), session_id);
    if let Err(e) = save(&state_file(), &own_list()) {
        eprintln!("[scuttler agents] state save failed: {e}");
    }
    crate::bar::push();
    Ok(())
}

/// Split a herdr session key (`herdr:<session>:<pane>`) back into its parts.
/// Pane ids contain colons themselves (`w1:p1`), so only the first two
/// segments are fixed.
fn parse_herdr_key(session_id: &str) -> Option<(&str, &str)> {
    let rest = session_id.strip_prefix("herdr:")?;
    let (session, pane) = rest.split_once(':')?;
    (!session.is_empty() && !pane.is_empty()).then_some((session, pane))
}

/// Drop a session by hand. Every liveness heuristic has a blind spot — an
/// adapter that never reports a pid, an agent that died with tmux unreachable —
/// and the answer to a stuck cell must not be "edit agents.json".
pub fn forget_session(session_id: &str) -> CmdResult<()> {
    {
        let mut sessions = SESSIONS.lock().unwrap();
        let before = sessions.len();
        sessions.retain(|s| s.session != session_id);
        if sessions.len() == before {
            return Err(CmdError::Internal("unknown agent session".into()));
        }
    }
    if let Err(e) = save(&state_file(), &own_list()) {
        eprintln!("[scuttler agents] state save failed: {e}");
    }
    crate::bar::push();
    Ok(())
}

/// Visiting a session reads it: done → read. Returns its pane target. `read`
/// is ours alone — no adapter emits it, and any event overwrites it.
fn mark_read(sessions: &mut [AgentSession], session_id: &str) -> Option<String> {
    let session = sessions.iter_mut().find(|s| s.session == session_id)?;
    if session.state == "done" {
        session.state = "read".into();
    }
    Some(session.mux_target.clone())
}

/// Jump to a session's tmux pane and bring the terminal frontmost.
///
/// The pane's own session decides everything: select the window and pane inside
/// it, hand *that session's* client the switch (never an unnamed "current"
/// client — with two clients attached, tmux picks the most recently active one,
/// which is how a click used to shuffle a terminal Mitch wasn't looking at),
/// and raise the terminal window hosting that client rather than whatever was
/// frontmost. Selection is best-effort because pane ids go stale when panes
/// close; the raise is what the user actually sees.
fn jump(target: &str, terminal: Terminal) -> CmdResult<()> {
    validate_target(target)?;
    let session = pane_session(target);
    let _ = tmux(&["select-window", "-t", target]);
    let _ = tmux(&["select-pane", "-t", target]);
    let tty = session.as_deref().and_then(session_client_tty);
    match (&session, &tty) {
        // A client is already looking at that session: nothing to switch.
        (_, Some(_)) => {}
        // Attached nowhere — point some client at it, then raise that client.
        (Some(name), None) => {
            let _ = tmux(&["switch-client", "-t", name]);
        }
        (None, None) => {
            let _ = tmux(&["switch-client", "-t", target]);
        }
    }
    let tty = tty.or_else(|| session.as_deref().and_then(session_client_tty));
    crate::logbook::breadcrumb(
        "agents",
        &format!(
            "jump target={target} session={} tty={} → raise {terminal:?}",
            session.as_deref().unwrap_or("?"),
            tty.as_deref().unwrap_or("none")
        ),
    );
    crate::terminal::raise_tty(terminal, tty.as_deref())
}

/// The tmux session a pane belongs to.
fn pane_session(target: &str) -> Option<String> {
    let out = tmux_out(&["display-message", "-p", "-t", target, "#{session_name}"])?;
    let name = out.trim().to_owned();
    (!name.is_empty()).then_some(name)
}

/// The tty of a client already attached to `session`, if any. This is the
/// bridge between the multiplexer and the terminal window we have to raise.
fn session_client_tty(session: &str) -> Option<String> {
    let out = tmux_out(&["list-clients", "-t", session, "-F", "#{client_tty}"])?;
    out.lines()
        .map(str::trim)
        .find(|t| !t.is_empty())
        .map(str::to_owned)
}

/// Targets come from our own store, but they end up as process arguments —
/// allow only tmux's id/name alphabet.
fn validate_target(target: &str) -> CmdResult<()> {
    let ok = !target.is_empty()
        && target
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '%' | ':' | '.' | '_' | '-' | '@'));
    ok.then_some(())
        .ok_or_else(|| CmdError::Internal(format!("bad tmux target: {target:?}")))
}

/// Where tmux may live: PATH first, then Homebrew's two prefixes — a login
/// item run by launchd gets `/usr/bin:/bin:/usr/sbin:/sbin` and nothing else.
pub(crate) const TMUX_BINS: [&str; 3] = ["tmux", "/opt/homebrew/bin/tmux", "/usr/local/bin/tmux"];

/// A tmux invocation with `-u`. Without a UTF-8 locale (launchd sets no
/// LANG/LC_*) tmux escapes every non-ASCII byte *and the tab* in `-F` output
/// to `_`, so tab-separated reads parse to nothing and agents lose their
/// groups (field bug 2026-10-01, JOURNAL). `-u` forces UTF-8 regardless.
pub(crate) fn tmux_command(bin: &str) -> std::process::Command {
    let mut cmd = std::process::Command::new(bin);
    cmd.arg("-u");
    cmd
}

fn tmux(args: &[&str]) -> Option<()> {
    for bin in TMUX_BINS {
        if let Ok(status) = tmux_command(bin).args(args).status() {
            return status.success().then_some(());
        }
    }
    None
}

fn tmux_out(args: &[&str]) -> Option<String> {
    for bin in TMUX_BINS {
        if let Ok(out) = tmux_command(bin).args(args).output() {
            if out.status.success() {
                return Some(String::from_utf8_lossy(&out.stdout).into_owned());
            }
        }
    }
    None
}

// ---- The screen -------------------------------------------------------------
//
// plans/active/2026-11-06-make-agent-statuses-correct.md, DECISIONS 2026-11-06:
// a cell says what the pane shows. Hooks identify and label; the screen decides.

/// Sessions found by looking at panes rather than told about by a hook.
const DISCOVERED_PREFIX: &str = "pane:";

/// How often one pane's screen is read at most, outside a poke.
const LOOK_EVERY: std::time::Duration = std::time::Duration::from_secs(2);

/// How many lines from the bottom the classifier sees.
const SCREEN_LINES: &str = "-40";

/// How long after a hook event the pane is read. The hook runs while the
/// agent is between frames: at PreToolUse/PostToolUse Claude Code has not
/// drawn its activity line yet, so a look at that instant read "idle" and
/// turned a working cell `done` on every tool call (2026-11-06). Half a
/// second later the screen shows what the event meant; the bar's 1 Hz list
/// picks it up.
const POKE_DELAY: std::time::Duration = std::time::Duration::from_millis(500);

/// Sessions a hook just spoke for: looked at once `POKE_DELAY` has passed,
/// whatever their state, so a Stop or a question shows within a second.
static POKED: Mutex<Vec<(String, std::time::Instant)>> = Mutex::new(Vec::new());

fn poke_look(session: &str) {
    let mut poked = POKED.lock().unwrap();
    match poked.iter_mut().find(|(s, _)| s == session) {
        Some((_, at)) => *at = std::time::Instant::now(),
        None => poked.push((session.to_owned(), std::time::Instant::now())),
    }
}

/// Which agent runs in a pane, from its foreground process; behind an
/// interpreter (`node`, `bun`, …) the command line is asked. Cached per pane
/// and command for a while: `ps` per pane per tick would be the cost herdr
/// pays for owning the terminal, and we do not.
type AgentCache = std::collections::HashMap<String, (std::time::Instant, Option<&'static str>)>;

fn agent_of(pane: &str, loc: &PaneLocation) -> Option<&'static str> {
    use std::time::{Duration, Instant};
    static CACHE: Mutex<Option<AgentCache>> = Mutex::new(None);
    if let Some(id) = crate::rules::agent_for_command(&loc.command) {
        return Some(id);
    }
    if !crate::rules::is_interpreter(&loc.command) || loc.tty.is_empty() {
        return None;
    }
    let key = format!("{pane}\t{}", loc.command);
    let mut cache = CACHE.lock().unwrap();
    let cache = cache.get_or_insert_with(Default::default);
    if let Some((at, id)) = cache.get(&key) {
        if at.elapsed() < Duration::from_secs(30) {
            return *id;
        }
    }
    let id = std::process::Command::new("/bin/ps")
        .args(["-t", loc.tty.trim_start_matches("/dev/"), "-o", "command="])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| {
            String::from_utf8_lossy(&o.stdout)
                .lines()
                .find_map(crate::rules::agent_for_argv)
        });
    cache.insert(key, (Instant::now(), id));
    id
}

/// Every pane running a known agent that no session names becomes one, so an
/// agent with no hook (Codex, Cursor, Gemini, …) is on the bar the way herdr
/// would show it. Returns whether anything was added.
fn discover(sessions: &mut Vec<AgentSession>, layout: &Layout, now: u64) -> bool {
    let mut added = false;
    for (pane, loc) in layout {
        if sessions.iter().any(|s| s.mux_target == *pane) {
            continue;
        }
        let Some(agent) = agent_of(pane, loc) else {
            continue;
        };
        let id = format!("{DISCOVERED_PREFIX}{pane}");
        sessions.push(AgentSession {
            session: id.clone(),
            agent: agent.to_owned(),
            state: "idle".to_owned(),
            mux: MUX_TMUX.to_owned(),
            mux_target: pane.clone(),
            updated_at: now,
            started_at: now,
            state_since: now,
            ..Default::default()
        });
        poke_look(&id);
        added = true;
    }
    added
}

/// Read the pane's bottom and let the rules say. Only sessions that are
/// `working` or `attention`, or were just poked, are read: an idle or done
/// cell changes on its next hook event, and an idle pane costs nothing.
/// Returns whether a state changed.
fn look(
    sessions: &mut [AgentSession],
    layout: &Layout,
    now: u64,
    quiet: &std::collections::HashSet<String>,
) -> bool {
    use std::time::Instant;
    static LAST: Mutex<Option<std::collections::HashMap<String, Instant>>> = Mutex::new(None);
    let poked: Vec<String> = {
        let mut all = POKED.lock().unwrap();
        let (due, later): (Vec<_>, Vec<_>) = all
            .drain(..)
            .partition(|(_, at)| at.elapsed() >= POKE_DELAY);
        *all = later;
        due.into_iter().map(|(s, _)| s).collect()
    };
    let mut last = LAST.lock().unwrap();
    let last = last.get_or_insert_with(Default::default);
    let mut changed = false;
    for s in sessions.iter_mut() {
        let Some(loc) = layout.get(&s.mux_target) else {
            continue;
        };
        let active = s.state == "working" || s.state == "attention";
        let wanted = poked.contains(&s.session);
        if !active && !wanted {
            continue;
        }
        // Claude says it's idle and nothing asks for attention: the screen has
        // nothing to add, so it isn't read (reconcile_claude settles it).
        if quiet.contains(&s.session) && !wanted {
            continue;
        }
        if !wanted
            && last
                .get(&s.session)
                .is_some_and(|at| at.elapsed() < LOOK_EVERY)
        {
            continue;
        }
        last.insert(s.session.clone(), Instant::now());
        let Some(body) = tmux_out(&[
            "capture-pane",
            "-p",
            "-t",
            &s.mux_target,
            "-S",
            SCREEN_LINES,
        ]) else {
            continue;
        };
        let screen = crate::rules::Screen {
            title: loc.title.clone(),
            lines: body.lines().map(str::to_owned).collect(),
        };
        if settle(s, crate::rules::classify(&s.agent, &screen), now) {
            changed = true;
        }
    }
    last.retain(|k, _| sessions.iter().any(|s| s.session == *k));
    changed
}

/// Fold a verdict into a session: the screen's working and blocked are ours;
/// its idle after work is `done` (unread until a jump); an overlay says
/// nothing. Returns whether the state changed.
fn settle(s: &mut AgentSession, verdict: Option<crate::rules::Verdict>, now: u64) -> bool {
    use crate::rules::State;
    let Some(v) = verdict else { return false };
    s.rule = Some(v.rule);
    let next = match v.state {
        Some(State::Working) => "working",
        Some(State::Blocked) => "attention",
        Some(State::Idle) if s.state == "working" || s.state == "attention" => "done",
        _ => return false,
    };
    if s.state == next {
        return false;
    }
    s.state = next.to_owned();
    s.state_since = now;
    s.updated_at = now;
    true
}

// ---- Claude Code's own report (claude_sessions.rs) -------------------------

/// The agent id the rules give Claude Code (agents/claude.toml).
const CLAUDE: &str = "claude";
/// How long the screen may keep saying working after the transcript says the
/// turn ended, before the transcript wins (Esc emits no hook; agents-deck's
/// `Settle()` uses the same grace).
const TURN_END_GRACE_SECS: u64 = 30;
/// Claude rewrites its session file a moment after a hook or the screen has
/// spoken. A status older than our state wins only once the two have
/// disagreed this long; a newer one wins at once.
const FILE_LAG_SECS: u64 = 5;

/// A transcript's context reading: tokens always, a percentage only when the
/// window is known.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Context {
    tokens: u64,
    pct: Option<u8>,
}

/// What Claude says about one of our sessions this tick.
#[derive(Debug, Clone, PartialEq, Eq)]
struct ClaudeReport {
    /// Which `AgentSession` it belongs to.
    session: String,
    status: Option<crate::claude_sessions::Status>,
    /// Unix seconds Claude last set `status`; 0 when unknown.
    status_at: u64,
    pane: Option<String>,
    /// The transcript's turn verdict.
    tail: Option<crate::claude_sessions::Tail>,
    /// Context used, from the transcript's last usage.
    context: Option<Context>,
    /// Claude's name for the session.
    name: Option<String>,
}

/// The session files matched to our sessions: by Claude's session id (hook
/// sessions), else the pane, else the pid. Discovered panes match by pane.
fn match_reports(
    sessions: &[AgentSession],
    files: &[crate::claude_sessions::ClaudeSession],
) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    for (i, s) in sessions.iter().enumerate() {
        if s.agent != CLAUDE {
            continue;
        }
        let hit = files
            .iter()
            .position(|f| f.session_id == s.session)
            .or_else(|| {
                (!s.mux_target.is_empty())
                    .then(|| {
                        files
                            .iter()
                            .position(|f| f.pane.as_deref() == Some(s.mux_target.as_str()))
                    })
                    .flatten()
            })
            .or_else(|| {
                s.pid
                    .and_then(|pid| files.iter().position(|f| f.pid == pid))
            });
        if let Some(j) = hit {
            out.push((i, j));
        }
    }
    out
}

/// Read Claude's session files (and, for working sessions, their transcript
/// tails) for this tick. Empty when Claude Code isn't here.
fn claude_reports(sessions: &[AgentSession]) -> Vec<ClaudeReport> {
    use crate::claude_sessions::{config_dir, transcript_path, Scanner, Tails};
    static SCANNER: Mutex<Option<(Scanner, Tails)>> = Mutex::new(None);
    let Some(config) = config_dir() else {
        return Vec::new();
    };
    let mut guard = SCANNER.lock().unwrap();
    let (scanner, tails) = guard.get_or_insert_with(Default::default);
    let files = scanner.scan(&config.join("sessions"));
    let mut read = Vec::new();
    let reports = match_reports(sessions, &files)
        .into_iter()
        .map(|(i, j)| {
            let (s, f) = (&sessions[i], &files[j]);
            let path = transcript_path(&config, &f.cwd, &f.session_id);
            let state = tails.read(&path).unwrap_or_default();
            read.push(path);
            ClaudeReport {
                session: s.session.clone(),
                status: f.status,
                status_at: f.status_at,
                pane: f.pane.clone(),
                tail: state.tail,
                context: state.tokens.map(|tokens| Context {
                    tokens,
                    pct: crate::claude_sessions::context_pct(tokens, state.window),
                }),
                name: f.name.clone(),
            }
        })
        .collect();
    tails.retain(&read);
    reports
}

/// A Claude session that lost its pane id (TMUX_PANE scrubbed, JOURNAL
/// 2026-08-19) gets the one Claude reports, when tmux lists it. Returns
/// whether anything changed.
fn place_claude(sessions: &mut [AgentSession], reports: &[ClaudeReport], layout: &Layout) -> bool {
    let mut changed = false;
    for r in reports {
        let Some(pane) = r.pane.as_ref().filter(|p| layout.contains_key(*p)) else {
            continue;
        };
        if let Some(s) = sessions
            .iter_mut()
            .find(|s| s.session == r.session && s.mux_target.is_empty())
        {
            s.mux = MUX_TMUX.to_owned();
            s.mux_target = pane.clone();
            changed = true;
        }
    }
    changed
}

/// Claude sessions whose file says idle and that aren't in attention: the
/// screen isn't read for them.
fn quiet_claude(
    sessions: &[AgentSession],
    reports: &[ClaudeReport],
) -> std::collections::HashSet<String> {
    use crate::claude_sessions::Status;
    reports
        .iter()
        .filter(|r| r.status == Some(Status::Idle))
        .filter(|r| {
            sessions
                .iter()
                .any(|s| s.session == r.session && s.state != "attention")
        })
        .map(|r| r.session.clone())
        .collect()
}

/// The second signal, after the screen has spoken (DECISIONS 2026-11-27):
/// attention is the screen's alone; otherwise Claude's `busy`/`idle` settles
/// working vs not where the screen disagrees; and a transcript whose turn
/// ended settles working → done once the screen has held on for the grace.
/// No status (`shell`, unknown) and no transcript verdict is no opinion.
/// Returns whether a state changed.
fn reconcile_claude(sessions: &mut [AgentSession], reports: &[ClaudeReport], now: u64) -> bool {
    let mut changed = false;
    for r in reports {
        if let Some(s) = sessions.iter_mut().find(|s| s.session == r.session) {
            changed |= reconcile(s, r, now);
            if let Some(c) = r.context {
                if s.context_tokens != Some(c.tokens) || s.context_pct != c.pct {
                    s.context_tokens = Some(c.tokens);
                    s.context_pct = c.pct;
                    changed = true;
                }
            }
            if r.name.is_some() && s.name != r.name {
                s.name = r.name.clone();
                changed = true;
            }
        }
    }
    changed
}

fn reconcile(s: &mut AgentSession, r: &ClaudeReport, now: u64) -> bool {
    use crate::claude_sessions::{Status, Tail};
    if s.state == "attention" {
        return false;
    }
    let held = now.saturating_sub(s.state_since);
    let file_counts = r.status_at >= s.state_since || held >= FILE_LAG_SECS;
    let (next, rule) = match (r.status.filter(|_| file_counts), r.tail) {
        (Some(Status::Busy), _) if s.state != "working" => {
            ("working", "seen: session file busy".to_owned())
        }
        (Some(Status::Idle), _) if s.state == "working" => {
            ("done", "seen: session file idle".to_owned())
        }
        (Some(Status::Busy), _) => return false,
        (None, _) if r.status == Some(Status::Busy) => return false,
        (_, Some(Tail::Ended(end))) if s.state == "working" && held >= TURN_END_GRACE_SECS => {
            ("done", format!("seen: transcript {}", end.label()))
        }
        _ => return false,
    };
    s.state = next.to_owned();
    s.state_since = now;
    s.updated_at = now;
    s.rule = Some(rule);
    true
}

// ---- Persistence ------------------------------------------------------------

fn state_dir() -> PathBuf {
    std::env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| dirs::home_dir().unwrap_or_default().join(".local/state"))
        .join("scuttler")
}

/// The socket adapters emit to. Documented in the hook script and plan.
pub fn socket_path() -> PathBuf {
    state_dir().join("agents.sock")
}

fn state_file() -> PathBuf {
    state_dir().join("agents.json")
}

/// Serialized + atomic: every connection gets its own handler thread, and hook
/// events arrive in bursts — naive concurrent `fs::write`s tore the file in
/// the first live test (JOURNAL 2026-08-16). Write-to-temp + rename under a
/// lock; readers only ever see a complete document.
fn save(path: &std::path::Path, sessions: &[AgentSession]) -> std::io::Result<()> {
    static SAVING: Mutex<()> = Mutex::new(());
    let _guard = SAVING.lock().unwrap();
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let json = serde_json::to_vec(sessions).map_err(std::io::Error::other)?;
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, json)?;
    std::fs::rename(&tmp, path)
}

fn load(path: &std::path::Path) -> std::io::Result<Vec<AgentSession>> {
    match std::fs::read(path) {
        Ok(bytes) => Ok(adopt_stored(
            serde_json::from_slice(&bytes).unwrap_or_default(),
        )),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(e),
    }
}

/// A title the agent's harness wrote rather than the user: Claude Code hands
/// task notifications, cross-session and subagent hand-back messages to the
/// prompt hook wrapped in an XML-ish tag (`<task-notification>`,
/// `<agent-message from="...">`, `<<autonomous-loop>>`). The hook already drops
/// these; the store drops them too so an older hook, or another adapter, can
/// never make a cell read like a template. A dropped title inherits the last
/// real one.
fn is_machine_title(title: &str) -> bool {
    let body = title.trim_start_matches('<');
    if body.len() == title.len() || title.len() - body.len() > 2 {
        return false;
    }
    let mut chars = body.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if !first.is_ascii_lowercase() {
        return false;
    }
    for c in chars {
        if c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_' {
            continue;
        }
        return c == '>' || c.is_whitespace();
    }
    false
}

/// Fix up what a state file may contain: records written before `mux` existed
/// carry a pane id and no kind (back then there was only one multiplexer it
/// could have been), and any herdr record is a leftover from a build that
/// persisted them — herdr's agents are read live or not at all, so a copy on
/// disk can only ever be a ghost of a server that has moved on.
fn adopt_stored(sessions: Vec<AgentSession>) -> Vec<AgentSession> {
    sessions
        .into_iter()
        .filter(|s| parse_herdr_key(&s.session).is_none())
        .map(|mut s| {
            if s.mux.is_empty() && !s.mux_target.is_empty() {
                s.mux = MUX_TMUX.to_owned();
            }
            if is_machine_title(&s.title) {
                s.title.clear();
            }
            s
        })
        .collect()
}

fn restrict_permissions(path: &std::path::Path) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn socket_lives_only_while_enabled() {
        let dir = std::env::temp_dir().join(format!("scuttler-monitor-{}", std::process::id()));
        let path = dir.join("test.sock");
        let mut listener = None;
        set_listener(&mut listener, false, &path).unwrap();
        assert!(!path.exists());
        set_listener(&mut listener, true, &path).unwrap();
        let first = listener.as_ref().unwrap().thread.thread().id();
        set_listener(&mut listener, true, &path).unwrap();
        assert_eq!(listener.as_ref().unwrap().thread.thread().id(), first);
        set_listener(&mut listener, false, &path).unwrap();
        assert!(listener.is_none());
        assert!(!path.exists());
        std::fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn tmux_is_always_forced_to_utf8() {
        // launchd gives the app no locale; without -u tmux turns the -F tabs
        // into `_` and every layout read parses empty.
        let cmd = tmux_command("tmux");
        assert_eq!(cmd.get_args().next(), Some(std::ffi::OsStr::new("-u")));
    }

    fn event(session: &str, state: &str) -> AgentEvent {
        AgentEvent {
            session: session.into(),
            agent: "claude".into(),
            state: state.into(),
            ..Default::default()
        }
    }

    #[test]
    fn upserts_and_times_stamps() {
        let mut s = Vec::new();
        assert!(apply(&mut s, event("a", "working"), 100));
        assert_eq!(s.len(), 1);
        assert_eq!(s[0].state, "working");
        assert_eq!(s[0].updated_at, 100);
        assert!(apply(&mut s, event("a", "idle"), 200));
        assert_eq!(s.len(), 1);
        assert_eq!(s[0].state, "idle");
        assert_eq!(s[0].updated_at, 200);
    }

    #[test]
    fn rejects_anonymous_events() {
        let mut s = Vec::new();
        assert!(!apply(&mut s, AgentEvent::default(), 100));
        let mut no_agent = event("a", "working");
        no_agent.agent = String::new();
        assert!(!apply(&mut s, no_agent, 100));
        assert!(s.is_empty());
    }

    #[test]
    fn blank_fields_inherit_previous_values() {
        let mut s = Vec::new();
        let mut first = event("a", "working");
        first.title = "Fix auth".into();
        first.tmux = "%3".into();
        apply(&mut s, first, 100);
        apply(&mut s, event("a", "idle"), 200);
        assert_eq!(s[0].title, "Fix auth");
        assert_eq!(s[0].mux_target, "%3");
        let mut retitled = event("a", "working");
        retitled.title = "New task".into();
        apply(&mut s, retitled, 300);
        assert_eq!(s[0].title, "New task");
        assert_eq!(s[0].mux_target, "%3");
    }

    #[test]
    fn harness_written_prompts_never_become_titles() {
        for t in [
            "<task-notification> <task-id>bngwbk323</task-id>",
            "<agent-message from=\"a12bc\"> [Subagent hand-back]",
            "<cross-session-message from=\"uds:/tmp/x.sock\" from-name=\"Testing\"",
            "<<autonomous-loop-dynamic>>",
            "<system-reminder>",
        ] {
            assert!(is_machine_title(t), "{t}");
        }
        for t in [
            "Fix auth",
            "<3 this",
            "< 5 items",
            "<T> generics",
            "a <b>",
            "",
        ] {
            assert!(!is_machine_title(t), "{t}");
        }
        let mut s = Vec::new();
        let mut first = event("a", "working");
        first.title = "Fix auth".into();
        apply(&mut s, first, 100);
        let mut notified = event("a", "working");
        notified.title = "<task-notification> <task-id>x</task-id>".into();
        apply(&mut s, notified, 200);
        assert_eq!(s[0].title, "Fix auth");
        // A new session whose first prompt is the harness's gets no title at
        // all rather than a tag; and a stored tag is scrubbed on load.
        let mut fresh = event("b", "working");
        fresh.title = "<agent-message from=\"z\"> hi".into();
        apply(&mut s, fresh, 300);
        assert_eq!(s[1].title, "");
        let stored = adopt_stored(vec![AgentSession {
            session: "c".into(),
            title: "<cross-session-message from=\"q\">".into(),
            ..Default::default()
        }]);
        assert_eq!(stored[0].title, "");
    }

    #[test]
    fn background_events_never_create_a_session_without_a_prompt() {
        // Claude's daemon spare / idle pty sessions: SessionStart, then tool
        // chatter, never a prompt — no cell.
        let mut s = Vec::new();
        let mut bg = event("spare", "idle");
        bg.background = true;
        assert!(!apply(&mut s, bg.clone(), 100));
        bg.state = "working".into();
        assert!(!apply(&mut s, bg, 101));
        assert!(s.is_empty());
        // Someone drives it: the prompt surfaces it, and later events stick.
        let mut driven = event("pty", "working");
        driven.background = true;
        driven.title = "fix the build".into();
        assert!(apply(&mut s, driven, 200));
        let mut follow = event("pty", "done");
        follow.background = true;
        assert!(apply(&mut s, follow, 201));
        assert_eq!(s.len(), 1);
        assert_eq!(s[0].state, "done");
        assert_eq!(s[0].title, "fix the build");
    }

    #[test]
    fn ended_deletes_the_session() {
        let mut s = Vec::new();
        apply(&mut s, event("a", "working"), 100);
        apply(&mut s, event("b", "working"), 100);
        assert!(apply(&mut s, event("a", "ended"), 200));
        assert_eq!(s.len(), 1);
        assert_eq!(s[0].session, "b");
    }

    #[test]
    fn a_subagent_event_never_changes_a_known_sessions_state() {
        // The away recap: Stop, the idle notification, then a subagent that
        // ran after the turn ended. The cell must still read as it did.
        let mut sessions = Vec::new();
        apply(&mut sessions, event("s", "done"), 100);
        let mut note = event("s", "attention");
        note.detail = "Claude is waiting for your input".into();
        apply(&mut sessions, note, 160);
        let mut recap = event("s", "working");
        recap.subagent = Some(serde_json::json!({"op": "stop"}));
        assert!(apply(&mut sessions, recap, 340));
        assert_eq!(sessions[0].state, "attention");
        assert_eq!(sessions[0].detail, "Claude is waiting for your input");
        assert_eq!(sessions[0].state_since, 160, "the stamp survives");
        assert_eq!(
            sessions[0].updated_at, 340,
            "but it is still a sign of life"
        );
        // A subagent in a session we have never seen is still a session.
        let mut fresh = event("t", "working");
        fresh.subagent = Some(serde_json::json!({"op": "start"}));
        apply(&mut sessions, fresh, 400);
        assert_eq!(
            sessions.iter().find(|s| s.session == "t").unwrap().state,
            "working"
        );
    }

    #[test]
    fn a_stateless_event_inherits_and_a_new_one_starts_idle() {
        let mut sessions = Vec::new();
        apply(&mut sessions, event("s", "attention"), 100);
        let mut note = event("s", "");
        note.detail = "Claude is waiting for your input".into();
        assert!(apply(&mut sessions, note, 160));
        assert_eq!(sessions[0].state, "attention");
        assert_eq!(sessions[0].detail, "Claude is waiting for your input");
        apply(&mut sessions, event("t", ""), 200);
        assert_eq!(
            sessions.iter().find(|s| s.session == "t").unwrap().state,
            "idle"
        );
    }

    #[test]
    fn a_discovered_pane_hands_over_to_the_hooks_session() {
        let mut sessions = Vec::new();
        let layout = layout(&["%7"]);
        let mut found = Layout::new();
        for (k, mut v) in layout {
            v.command = "codex".into();
            found.insert(k, v);
        }
        assert!(discover(&mut sessions, &found, 100));
        assert_eq!(sessions[0].session, "pane:%7");
        assert_eq!(sessions[0].agent, "codex");
        assert!(!discover(&mut sessions, &found, 101), "found once");
        let mut hook = event("real-id", "working");
        hook.tmux = "%7".into();
        apply(&mut sessions, hook, 200);
        assert_eq!(sessions.len(), 1, "one cell for the pane");
        assert_eq!(sessions[0].session, "real-id");
        assert_eq!(sessions[0].started_at, 100, "the pane's age carries over");
    }

    #[test]
    fn the_screen_settles_the_state_and_idle_after_work_is_done() {
        use crate::rules::{State, Verdict};
        let v = |state| {
            Some(Verdict {
                rule: "r".into(),
                state,
            })
        };
        let mut s = paned("s", "%1");
        s.state = "attention".into();
        assert!(settle(&mut s, v(Some(State::Working)), 10));
        assert_eq!(s.state, "working");
        assert_eq!((s.state_since, s.updated_at), (10, 10));
        assert!(
            !settle(&mut s, v(Some(State::Working)), 11),
            "same state, no change"
        );
        assert!(!settle(&mut s, v(None), 12), "an overlay says nothing");
        assert_eq!(s.rule.as_deref(), Some("r"));
        assert!(settle(&mut s, v(Some(State::Idle)), 13));
        assert_eq!(s.state, "done", "idle after work is done, unread");
        assert!(!settle(&mut s, v(Some(State::Idle)), 14), "and stays so");
        s.state = "read".into();
        assert!(
            !settle(&mut s, v(Some(State::Idle)), 15),
            "read is not re-marked"
        );
        assert!(settle(&mut s, v(Some(State::Blocked)), 16));
        assert_eq!(s.state, "attention");
        assert!(!settle(&mut s, None, 17), "no verdict keeps the state");
    }

    #[test]
    fn apply_never_prunes_by_silence() {
        // Age is not evidence; `reap` judges liveness with the layout and the
        // process table in hand, and an event has neither.
        let mut s = Vec::new();
        apply(&mut s, event("old", "idle"), 100);
        apply(
            &mut s,
            event("new", "working"),
            100 + DEFAULT_STALE_SECS * 10,
        );
        assert_eq!(s.len(), 2);
    }

    #[test]
    fn turn_and_session_clocks() {
        let mut s = Vec::new();
        apply(&mut s, event("a", "working"), 100);
        assert_eq!((s[0].started_at, s[0].state_since), (100, 100));
        // Tool chatter inside the turn keeps the turn's stamp.
        apply(&mut s, event("a", "working"), 150);
        assert_eq!((s[0].started_at, s[0].state_since), (100, 100));
        apply(&mut s, event("a", "done"), 200);
        assert_eq!((s[0].started_at, s[0].state_since), (100, 200));
        // A record from before the clocks existed reads its age off updated_at.
        let mut legacy = vec![AgentSession {
            session: "b".into(),
            agent: "claude".into(),
            state: "idle".into(),
            updated_at: 50,
            ..Default::default()
        }];
        apply(&mut legacy, event("b", "idle"), 90);
        assert_eq!((legacy[0].started_at, legacy[0].state_since), (50, 50));
    }

    fn layout(panes: &[&str]) -> std::collections::HashMap<String, PaneLocation> {
        panes
            .iter()
            .map(|p| {
                (
                    (*p).to_owned(),
                    PaneLocation {
                        session: "s".into(),
                        window: 1,
                        window_name: "w".into(),
                        ..Default::default()
                    },
                )
            })
            .collect()
    }

    fn file(pid: u32, id: &str, pane: Option<&str>) -> crate::claude_sessions::ClaudeSession {
        crate::claude_sessions::ClaudeSession {
            pid,
            session_id: id.into(),
            cwd: "/x".into(),
            name: None,
            status: None,
            status_at: 0,
            pane: pane.map(str::to_owned),
        }
    }

    fn report(
        session: &str,
        status: Option<crate::claude_sessions::Status>,
        status_at: u64,
        tail: Option<crate::claude_sessions::Tail>,
    ) -> ClaudeReport {
        ClaudeReport {
            session: session.into(),
            status,
            status_at,
            pane: None,
            tail,
            context: None,
            name: None,
        }
    }

    #[test]
    fn session_files_match_by_id_then_pane_then_pid() {
        let mut by_pid = pidded("hook-2", 77, None);
        by_pid.mux_target.clear();
        let mut other = paned("codex-pane", "%9");
        other.agent = "codex".into();
        let sessions = vec![paned("sess-a", ""), paned("pane:%5", "%5"), by_pid, other];
        let files = vec![
            file(1, "sess-a", Some("%1")),
            file(2, "unrelated", Some("%5")),
            file(77, "zzz", None),
            file(9, "codex-file", Some("%9")),
        ];
        assert_eq!(
            match_reports(&sessions, &files),
            vec![(0, 0), (1, 1), (2, 2)]
        );
    }

    #[test]
    fn a_scrubbed_pane_is_filled_from_the_session_file() {
        let mut sessions = vec![paned("sess-a", "")];
        let mut r = report("sess-a", None, 0, None);
        r.pane = Some("%7".into());
        assert!(
            !place_claude(&mut sessions, &[r.clone()], &layout(&["%1"])),
            "not listed"
        );
        assert!(place_claude(&mut sessions, &[r.clone()], &layout(&["%7"])));
        assert_eq!(
            (sessions[0].mux.as_str(), sessions[0].mux_target.as_str()),
            ("tmux", "%7")
        );
        assert!(
            !place_claude(&mut sessions, &[r], &layout(&["%7"])),
            "only once"
        );
    }

    #[test]
    fn idle_claude_panes_are_not_read_unless_asking() {
        use crate::claude_sessions::Status;
        let mut asking = paned("b", "%2");
        asking.state = "attention".into();
        let sessions = vec![paned("a", "%1"), asking, paned("c", "%3")];
        let quiet = quiet_claude(
            &sessions,
            &[
                report("a", Some(Status::Idle), 0, None),
                report("b", Some(Status::Idle), 0, None),
                report("c", Some(Status::Busy), 0, None),
            ],
        );
        assert_eq!(quiet.into_iter().collect::<Vec<_>>(), vec!["a".to_string()]);
    }

    #[test]
    fn the_session_file_settles_disagreements_but_never_attention() {
        use crate::claude_sessions::Status;
        let mut s = paned("a", "%1");
        s.state = "idle".into();
        s.state_since = 100;
        // Busy, newer than our state: working at once, and the card says why.
        assert!(reconcile(
            &mut s,
            &report("a", Some(Status::Busy), 101, None),
            102
        ));
        assert_eq!(s.state, "working");
        assert_eq!(s.rule.as_deref(), Some("seen: session file busy"));
        assert!(!reconcile(
            &mut s,
            &report("a", Some(Status::Busy), 101, None),
            103
        ));
        // Idle, newer: done.
        assert!(reconcile(
            &mut s,
            &report("a", Some(Status::Idle), 104, None),
            104
        ));
        assert_eq!(s.state, "done");
        assert_eq!(s.rule.as_deref(), Some("seen: session file idle"));
        // Attention is the screen's alone.
        s.state = "attention".into();
        assert!(!reconcile(
            &mut s,
            &report("a", Some(Status::Busy), 200, None),
            200
        ));
        assert!(!reconcile(
            &mut s,
            &report("a", Some(Status::Idle), 200, None),
            200
        ));
        assert_eq!(s.state, "attention");
    }

    #[test]
    fn a_lagging_session_file_waits_before_it_overrides() {
        use crate::claude_sessions::Status;
        let mut s = paned("a", "%1");
        s.state = "working".into();
        s.state_since = 100; // a hook said working at 100
        let stale_idle = report("a", Some(Status::Idle), 90, None);
        assert!(
            !reconcile(&mut s, &stale_idle, 102),
            "Claude hasn't caught up yet"
        );
        assert_eq!(s.state, "working");
        assert!(
            reconcile(&mut s, &stale_idle, 105),
            "held past the lag: the file wins"
        );
        assert_eq!(s.state, "done");
    }

    #[test]
    fn context_lands_on_the_session_and_unknown_keeps_the_last() {
        let mut sessions = vec![paned("a", "%1")];
        let mut r = report("a", None, 0, None);
        r.context = Some(Context {
            tokens: 480_000,
            pct: Some(48),
        });
        assert!(reconcile_claude(&mut sessions, &[r.clone()], 10));
        assert_eq!(sessions[0].context_pct, Some(48));
        assert_eq!(sessions[0].context_tokens, Some(480_000));
        assert!(
            !reconcile_claude(&mut sessions, &[r.clone()], 11),
            "unchanged"
        );
        r.context = None;
        assert!(!reconcile_claude(&mut sessions, &[r.clone()], 12));
        assert_eq!(sessions[0].context_pct, Some(48));
        r.context = Some(Context {
            tokens: 412_000,
            pct: None,
        });
        assert!(reconcile_claude(&mut sessions, &[r.clone()], 12));
        assert_eq!(
            sessions[0].context_pct, None,
            "window unknown: the old percentage goes, tokens stay"
        );
        assert_eq!(sessions[0].context_tokens, Some(412_000));
        r.name = Some("Scuttler".into());
        assert!(reconcile_claude(&mut sessions, &[r], 13));
        assert_eq!(sessions[0].name.as_deref(), Some("Scuttler"));
    }

    #[test]
    fn shell_or_missing_status_is_no_opinion() {
        let mut s = paned("a", "%1");
        s.state = "working".into();
        s.state_since = 100;
        assert!(!reconcile(&mut s, &report("a", None, 500, None), 500));
        s.state = "idle".into();
        assert!(!reconcile(&mut s, &report("a", None, 500, None), 500));
    }

    #[test]
    fn a_transcript_turn_end_settles_working_after_the_grace() {
        use crate::claude_sessions::{Status, Tail, TurnEnd};
        let mut s = paned("a", "%1");
        s.state = "working".into();
        s.state_since = 100;
        let ended = report("a", None, 0, Some(Tail::Ended(TurnEnd::Interrupted)));
        assert!(!reconcile(&mut s, &ended, 120), "within the grace");
        assert!(reconcile(&mut s, &ended, 130));
        assert_eq!(s.state, "done");
        assert_eq!(s.rule.as_deref(), Some("seen: transcript interrupted"));

        s.state = "working".into();
        s.state_since = 100;
        let open = report("a", None, 0, Some(Tail::Open));
        assert!(!reconcile(&mut s, &open, 500), "an open turn keeps working");
        let busy_but_ended = report(
            "a",
            Some(Status::Busy),
            90,
            Some(Tail::Ended(TurnEnd::EndTurn)),
        );
        assert!(
            !reconcile(&mut s, &busy_but_ended, 500),
            "busy outranks the transcript"
        );
    }

    fn paned(session: &str, pane: &str) -> AgentSession {
        AgentSession {
            session: session.into(),
            agent: "claude".into(),
            mux: MUX_TMUX.into(),
            mux_target: pane.into(),
            updated_at: 100,
            ..Default::default()
        }
    }

    fn pidded(session: &str, pid: u32, comm: Option<&str>) -> AgentSession {
        AgentSession {
            session: session.into(),
            agent: "claude".into(),
            pid: Some(pid),
            pid_comm: comm.map(str::to_owned),
            updated_at: 100,
            ..Default::default()
        }
    }

    fn no_procs(_: u32) -> Option<String> {
        None
    }

    #[test]
    fn reaps_sessions_whose_pane_is_gone() {
        let mut s = vec![paned("live", "%1"), paned("dead", "%2")];
        assert!(reap(
            &mut s,
            &layout(&["%1"]),
            true,
            100,
            DEFAULT_STALE_SECS,
            no_procs
        ));
        assert_eq!(s.len(), 1);
        assert_eq!(s[0].session, "live");
    }

    #[test]
    fn an_untrusted_layout_reaps_nothing() {
        // tmux missing or the spawn failed: we know nothing, so we keep
        // everything. Reaping a live fleet is the one unacceptable outcome.
        let mut s = vec![paned("a", "%1"), paned("b", "%2")];
        assert!(!reap(
            &mut s,
            &layout(&[]),
            false,
            100,
            DEFAULT_STALE_SECS,
            no_procs
        ));
        assert_eq!(s.len(), 2);
    }

    #[test]
    fn a_live_pane_outranks_a_missing_process() {
        // The pane is proof of life; the pid check never even runs.
        let mut s = vec![AgentSession {
            pid: Some(42),
            pid_comm: Some("claude".into()),
            ..paned("a", "%1")
        }];
        assert!(!reap(
            &mut s,
            &layout(&["%1"]),
            true,
            100,
            DEFAULT_STALE_SECS,
            no_procs
        ));
        assert_eq!(s.len(), 1);
    }

    #[test]
    fn a_live_process_outlives_a_layout_that_lost_its_pane() {
        // Field bug 2026-08-26: a successful-but-empty `list-panes` read made
        // every pane look dead and the bar emptied. A pane we can't find is a
        // question for the process, never a death certificate on its own.
        let live = || {
            vec![AgentSession {
                pid: Some(42),
                pid_comm: Some("claude".into()),
                ..paned("a", "%1")
            }]
        };
        let claude = |_: u32| Some("claude".to_owned());
        let mut s = live();
        assert!(!reap(
            &mut s,
            &layout(&[]),
            true,
            100,
            DEFAULT_STALE_SECS,
            claude
        ));
        assert_eq!(s.len(), 1, "the process is alive; the layout is wrong");
        // The process going away is what reaps it — layout or no layout.
        let mut s = live();
        assert!(reap(
            &mut s,
            &layout(&[]),
            true,
            100,
            DEFAULT_STALE_SECS,
            no_procs
        ));
        assert!(s.is_empty());
    }

    #[test]
    fn an_empty_pane_read_is_never_trusted() {
        // A tmux server with no panes doesn't stay running, so this can only be
        // a broken read — and a trusted one reaps the entire fleet.
        assert!(trusted_layout(None).is_none());
        assert!(trusted_layout(Some(layout(&[]))).is_none());
        assert!(trusted_layout(Some(layout(&["%1"]))).is_some());
    }

    #[test]
    fn reaps_pane_less_sessions_by_process() {
        let mut s = vec![
            pidded("live", 1, Some("claude")),
            pidded("gone", 2, Some("claude")),
            pidded("recycled", 3, Some("claude")),
        ];
        let comm = |pid: u32| match pid {
            1 => Some("claude".to_owned()),
            3 => Some("Safari".to_owned()),
            _ => None,
        };
        assert!(reap(
            &mut s,
            &layout(&[]),
            true,
            100,
            DEFAULT_STALE_SECS,
            comm
        ));
        assert_eq!(s.len(), 1);
        assert_eq!(s[0].session, "live");
    }

    #[test]
    fn first_sight_of_a_pid_records_its_command() {
        // Adapter-agnostic: whatever the pid is running becomes the fingerprint,
        // so a new adapter (herdr, …) needs no change here.
        let mut s = vec![pidded("a", 7, None)];
        let comm = |_: u32| Some("herdr".to_owned());
        assert!(reap(
            &mut s,
            &layout(&[]),
            true,
            100,
            DEFAULT_STALE_SECS,
            comm
        ));
        assert_eq!(s[0].pid_comm.as_deref(), Some("herdr"));
        // Second pass is a no-op — nothing changed, nothing to persist.
        assert!(!reap(
            &mut s,
            &layout(&[]),
            true,
            100,
            DEFAULT_STALE_SECS,
            comm
        ));
    }

    #[test]
    fn a_session_with_nothing_to_check_is_judged_on_silence() {
        // No pane, no pid — the 2026-08-18 field orphan's shape. Nothing here
        // is evidence of life, so it gets the short window, not the 12h sweep.
        let bare = || {
            vec![AgentSession {
                session: "a".into(),
                agent: "claude".into(),
                updated_at: 100,
                ..Default::default()
            }]
        };
        let mut s = bare();
        assert!(!reap(
            &mut s,
            &layout(&[]),
            true,
            100 + UNVERIFIABLE_STALE_SECS,
            DEFAULT_STALE_SECS,
            no_procs
        ));
        assert_eq!(s.len(), 1);
        let mut s = bare();
        assert!(reap(
            &mut s,
            &layout(&[]),
            true,
            100 + UNVERIFIABLE_STALE_SECS + 1,
            DEFAULT_STALE_SECS,
            no_procs
        ));
        assert!(s.is_empty(), "silent far past the window, nothing to ask");
    }

    #[test]
    fn a_pid_less_pane_holder_keeps_the_full_prune_window() {
        // A pane we couldn't look up is ignorance, not death: this one must
        // outlive the short window that catches the pane-less case above.
        let mut s = vec![paned("a", "%1")];
        assert!(!reap(
            &mut s,
            &layout(&[]),
            false,
            100 + UNVERIFIABLE_STALE_SECS + 1,
            DEFAULT_STALE_SECS,
            no_procs
        ));
        assert_eq!(s.len(), 1);
    }

    #[test]
    fn a_live_pane_outlives_the_prune_window() {
        // 2026-10-28: nine agents in panes, five on the bar — the silent four
        // had been swept by age although tmux still listed every pane.
        let mut s = vec![paned("a", "%1")];
        assert!(!reap(
            &mut s,
            &layout(&["%1"]),
            true,
            100 + DEFAULT_STALE_SECS * 10,
            DEFAULT_STALE_SECS,
            no_procs
        ));
        assert_eq!(s.len(), 1);
    }

    #[test]
    fn a_live_process_outlives_the_prune_window() {
        let mut s = vec![pidded("a", 7, Some("claude"))];
        assert!(!reap(
            &mut s,
            &layout(&[]),
            true,
            100 + DEFAULT_STALE_SECS * 10,
            DEFAULT_STALE_SECS,
            |_| Some("claude".to_owned())
        ));
        assert_eq!(s.len(), 1);
        // ...and a dead one is gone however recent the last event.
        let mut s = vec![pidded("a", 7, Some("claude"))];
        assert!(reap(
            &mut s,
            &layout(&[]),
            true,
            101,
            DEFAULT_STALE_SECS,
            no_procs
        ));
        assert!(s.is_empty());
    }

    #[test]
    fn an_unverifiable_pane_holder_still_hits_the_prune_window() {
        // Ignorance keeps a session, but not forever: with tmux unreachable the
        // bulk sweep is the only thing left to stop the bar filling with ghosts.
        let mut s = vec![paned("a", "%1")];
        assert!(reap(
            &mut s,
            &layout(&[]),
            false,
            100 + DEFAULT_STALE_SECS + 1,
            DEFAULT_STALE_SECS,
            no_procs
        ));
        assert!(s.is_empty());
    }

    #[test]
    fn pid_survives_events_that_omit_it_and_resets_the_comm_when_it_moves() {
        let mut s = Vec::new();
        let mut first = event("a", "working");
        first.pid = Some(11);
        apply(&mut s, first, 100);
        s[0].pid_comm = Some("claude".into());
        apply(&mut s, event("a", "idle"), 200);
        assert_eq!(s[0].pid, Some(11));
        assert_eq!(s[0].pid_comm.as_deref(), Some("claude"));
        let mut moved = event("a", "working");
        moved.pid = Some(22);
        apply(&mut s, moved, 300);
        assert_eq!(s[0].pid, Some(22));
        assert_eq!(s[0].pid_comm, None, "a new pid re-earns its fingerprint");
    }

    #[test]
    fn parses_ps_output() {
        let procs = parse_procs(
            "  501 claude
 1234 /usr/bin/some app
bad

",
        );
        assert_eq!(procs.get(&501).map(String::as_str), Some("claude"));
        assert_eq!(
            procs.get(&1234).map(String::as_str),
            Some("/usr/bin/some app")
        );
        assert_eq!(procs.len(), 2);
        assert!(parse_procs("").is_empty());
    }

    #[test]
    fn parses_tmux_pane_layout() {
        let out = "%7\tgogogo\t1\tInfisical [😴]\n%23\tgogogo\t2\tScuttler\nbad line\n";
        let layout = parse_panes(out);
        assert_eq!(
            layout.get("%7"),
            Some(&PaneLocation {
                session: "gogogo".into(),
                window: 1,
                window_name: "Infisical".into(),
                ..Default::default()
            })
        );
        assert_eq!(layout.get("%23").map(|l| l.window), Some(2));
        assert_eq!(layout.len(), 2);
        assert!(parse_panes("").is_empty());
    }

    #[test]
    fn strips_window_status_suffix() {
        assert_eq!(strip_status_suffix("Scuttler [🧑‍🍳]"), "Scuttler");
        assert_eq!(strip_status_suffix("plain"), "plain");
        assert_eq!(
            strip_status_suffix("keeps [brackets] inside"),
            "keeps [brackets] inside"
        );
    }

    #[test]
    fn jump_reads_done_sessions() {
        let mut s = Vec::new();
        let mut done = event("a", "done");
        done.tmux = "%3".into();
        apply(&mut s, done, 100);
        assert_eq!(mark_read(&mut s, "a"), Some("%3".into()));
        assert_eq!(s[0].state, "read");
        // Non-done states are untouched by a visit.
        apply(&mut s, event("a", "working"), 200);
        mark_read(&mut s, "a");
        assert_eq!(s[0].state, "working");
        assert_eq!(mark_read(&mut s, "missing"), None);
    }

    #[test]
    fn splits_herdr_session_keys() {
        // Pane ids carry their own colons, so only the first two segments are
        // structure: herdr:<session>:<pane>.
        assert_eq!(
            parse_herdr_key("herdr:default:w1:p1"),
            Some(("default", "w1:p1"))
        );
        assert_eq!(
            parse_herdr_key("herdr:work:w12:p3"),
            Some(("work", "w12:p3"))
        );
        assert_eq!(parse_herdr_key("herdr:default:"), None);
        assert_eq!(parse_herdr_key("herdr:default"), None);
        // A hook-fed session id must never be mistaken for one.
        assert_eq!(
            parse_herdr_key("74926675-ce0a-42eb-b1cb-1fcd79b461d3"),
            None
        );
    }

    #[test]
    fn validates_tmux_targets() {
        assert!(validate_target("%23").is_ok());
        assert!(validate_target("work:1.0").is_ok());
        assert!(validate_target("").is_err());
        assert!(validate_target("x; rm -rf /").is_err());
    }

    #[test]
    fn wire_events_tolerate_missing_fields() {
        let e: AgentEvent = serde_json::from_str(r#"{"session":"a","agent":"claude"}"#)
            .expect("partial event parses");
        assert_eq!(e.session, "a");
        assert_eq!(e.state, "");
        assert!(serde_json::from_str::<AgentEvent>("not json").is_err());
    }

    #[test]
    fn concurrent_saves_never_tear_the_file() {
        let dir = std::env::temp_dir().join(format!("scuttler-agents-race-{}", std::process::id()));
        let path = dir.join("agents.json");
        let make = |n: usize| {
            (0..n)
                .map(|i| AgentSession {
                    session: format!("s{i}"),
                    agent: "claude".into(),
                    title: "x".repeat(50 * (n + 1)),
                    ..Default::default()
                })
                .collect::<Vec<_>>()
        };
        save(&path, &make(1)).expect("seed save");
        let writers: Vec<_> = (0..4)
            .map(|t| {
                let path = path.clone();
                let sessions = make(t + 1);
                std::thread::spawn(move || {
                    for _ in 0..50 {
                        save(&path, &sessions).expect("save");
                    }
                })
            })
            .collect();
        for _ in 0..200 {
            let bytes = std::fs::read(&path).expect("read");
            serde_json::from_slice::<Vec<AgentSession>>(&bytes).expect("file is never torn");
        }
        for w in writers {
            w.join().expect("writer thread");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn old_records_are_read_as_tmux() {
        // agents.json from before the mux rename: `tmux` aliases the pane id,
        // and the kind has to be inferred rather than left blank.
        let old: Vec<AgentSession> = serde_json::from_str(
            r#"[{"session":"a","agent":"claude","state":"idle","title":"",
              "detail":"","tmux":"%3","updatedAt":42},
              {"session":"b","agent":"claude","state":"idle","title":"","detail":"",
              "tmux":"","updatedAt":42}]"#,
        )
        .expect("legacy state parses");
        let filled = adopt_stored(old);
        assert_eq!(filled[0].mux_target, "%3");
        assert_eq!(filled[0].mux, MUX_TMUX);
        assert_eq!(filled[1].mux, "", "no pane, no multiplexer to infer");
    }

    #[test]
    fn stored_herdr_records_are_dropped_on_load() {
        let stored: Vec<AgentSession> = serde_json::from_str(
            r#"[{"session":"herdr:default:w1:p1","agent":"claude","state":"idle","title":"",
                 "detail":"","mux":"herdr","muxTarget":"w1:p1","updatedAt":42},
                {"session":"a","agent":"claude","state":"idle","title":"","detail":"",
                 "tmux":"%3","updatedAt":42}]"#,
        )
        .expect("state parses");
        let kept = adopt_stored(stored);
        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0].session, "a", "herdr owns its own agents, not us");
    }

    #[test]
    fn state_roundtrips_through_disk() {
        let dir = std::env::temp_dir().join(format!("scuttler-agents-test-{}", std::process::id()));
        let path = dir.join("agents.json");
        let sessions = vec![AgentSession {
            session: "a".into(),
            agent: "claude".into(),
            state: "working".into(),
            title: "Fix auth".into(),
            detail: "PreToolUse · Bash".into(),
            mux: MUX_TMUX.into(),
            mux_target: "%3".into(),
            updated_at: 42,
            ..Default::default()
        }];
        save(&path, &sessions).expect("save");
        assert_eq!(load(&path).expect("load"), sessions);
        assert_eq!(load(&dir.join("missing.json")).expect("missing ok"), vec![]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
