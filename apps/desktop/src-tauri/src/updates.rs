//! App-updates monitor (docs/plans/done/app-updates-plugin.md): a cached
//! report of what's outdated across every package manager installed on this
//! Mac — Homebrew, the App Store, pnpm, mise. (npm is deliberately absent:
//! its only globals are node's own bundled `npm`/`corepack`, which mise
//! manages; pnpm is the global JS package manager here.) Modelled on usage.rs: a
//! cached read plus a background refresh on a long TTL, so the 1 Hz bar
//! snapshot never blocks on a shell-out. Every check is the user's own
//! package manager doing what it already does on `brew outdated` — no
//! request scuttler makes on its own behalf (DECISIONS 2026-09-04) — with one
//! exception since 2026-09-16: the `scuttler` source (selfupdate.rs) reads the
//! public GitHub Releases feed, sending nothing about the user. And one more
//! since 2026-12-03: the App Store row asks Apple's lookup which installed
//! apps have an available successor (superseded.rs), sending only known
//! successor ids once a day from the App Store worker.

use std::collections::{BTreeMap, VecDeque};
use std::io::{BufRead, Read};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::superseded::{self, Action, Superseded};

/// Each source is re-checked on its own interval: `CHEAP` for a check that
/// finishes in well under a second, `SLOW` (the ceiling) for one that costs
/// seconds of CPU or reaches someone else's rate-limited server.
const CHEAP: Duration = Duration::from_secs(5 * 60);
const SLOW: Duration = Duration::from_secs(30 * 60);
/// A source whose last check failed is retried this soon, whatever its
/// interval — a timeout on wake shouldn't sit in the bar for half an hour.
const ERROR_RETRY: Duration = Duration::from_secs(5 * 60);
/// A source's check command is killed if it runs longer than this.
const CHECK_TIMEOUT: Duration = Duration::from_secs(60);
/// A panel upgrade with no output for this long is stalled: killed, its tail
/// saying so, rather than holding the queue (the twenty-minute sudo of
/// 2026-11-06, JOURNAL).
const UPGRADE_STALL: Duration = Duration::from_secs(15 * 60);
/// A root (App Store) upgrade prints one "Downloading" line and nothing more
/// until the app is in: Final Cut Pro is gigabytes. `sudo -n` cannot sit at
/// a prompt, which is what the shorter stall guards against, so it gets
/// hours, not minutes.
const ROOT_UPGRADE_STALL: Duration = Duration::from_secs(3 * 60 * 60);

/// How long `source`'s upgrade may stay silent before it counts as stalled.
fn stall_for(source: &str) -> Duration {
    if is_root(source) || source == superseded::SOURCE_ID {
        ROOT_UPGRADE_STALL
    } else {
        UPGRADE_STALL
    }
}
/// Cancel sends TERM to the child's process group, then KILL to whatever is
/// still there after this: sudo inside PAM ignores TERM.
const KILL_GRACE: Duration = Duration::from_secs(5);
/// The `sudo` a panel child finds first on its PATH: `sudo -n`, so anything
/// that reaches for root fails at once with "a password is required" instead
/// of waiting on a terminal that is not there.
const SUDO_SHIM: &str = "#!/bin/sh\n# Written by scuttler (updates.rs): a panel upgrade never waits on a password.\nexec /usr/bin/sudo -n \"$@\"\n";

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdatesReport {
    /// Unix seconds of the last completed refresh; 0 = never run.
    pub generated_at: u64,
    /// A refresh is in flight (the cell/panel can show it).
    pub refreshing: bool,
    /// Only present sources (binary found on PATH), in table order.
    pub sources: Vec<UpdateSource>,
    /// The run in flight, or the last one finished; None until the first
    /// `upgrade`.
    pub upgrade: Option<UpgradeRun>,
    /// Jobs waiting behind `upgrade`, in the order they will run.
    pub queue: Vec<UpgradeJob>,
    /// Runs finished this session, oldest first, the last `RECENT_RUNS` —
    /// how the panel marks a row "upgraded" before the re-check removes it.
    pub recent: Vec<UpgradeRun>,
    /// Progress of the current batch: jobs enqueued since the runner was
    /// last idle, and how many of them have finished.
    pub batch: UpgradeBatch,
    /// The system approval sheet for root jobs (localauth.rs): present while
    /// it is up, and after a refusal until the next click, so the panel can
    /// say why nothing ran.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub approval: Option<Approval>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Approval {
    pub state: ApprovalState,
    /// Source ids the sheet covers.
    pub sources: Vec<String>,
    /// Why, when declined (`localauth::Declined`'s wording); empty while pending.
    pub detail: String,
    /// Unix seconds the sheet went up, or the refusal came back.
    pub at: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ApprovalState {
    Pending,
    Declined,
}

/// Root sources only: whether the sudoers rule names this binary.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AdminAccess {
    /// The rule names this binary: the panel runs
    /// it under `sudo -n` after the approval sheet.
    Ready,
    /// No rule names it: the row offers the admin dialog once (`admin_rule`).
    /// From a terminal, `scuttler sudoers on` does the same.
    NeedsRule,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpgradeBatch {
    pub done: u32,
    pub total: u32,
    /// Of `done`, how many exited non-zero (a cancel is not a failure).
    pub failed: u32,
    /// Unix seconds the batch began — the UI picks this batch's runs out of
    /// `recent` by it.
    pub started_at: u64,
}

/// One thing to upgrade: a whole source (`item` None) or a single package
/// of it. `command` is what `/bin/sh -c` gets.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpgradeJob {
    pub source: String,
    pub item: Option<String>,
    pub command: String,
    /// Original approval, retained through the queue for native verification.
    #[serde(skip)]
    replacement: Option<Superseded>,
}

/// An upgrade running (or finished) inside the app rather than a terminal —
/// `upgrade()`. The panel polls this at 1 Hz and shows the tail.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpgradeRun {
    /// Source id.
    pub source: String,
    /// The package, when the job was one package rather than the source.
    pub item: Option<String>,
    pub command: String,
    pub started_at: u64,
    /// 0 while running.
    pub finished_at: u64,
    /// None while running or when killed by a signal (cancel).
    pub exit_code: Option<i32>,
    /// True once `cancel_upgrade` killed it.
    pub cancelled: bool,
    /// Last `TAIL_LINES` lines of stdout+stderr, in order.
    pub tail: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateSource {
    pub id: String,
    pub label: String,
    pub upgrade_command: String,
    /// Unix seconds; 0 if this source's first check hasn't finished.
    pub checked_at: u64,
    /// Last non-empty stderr line, or a timeout message; None while healthy.
    pub error: Option<String>,
    /// Outdated and pending. When `dismissed` is non-empty, `upgrade_command`
    /// is these packages' own commands joined with ` && ` (empty when none
    /// is pending) so a bulk upgrade leaves the dismissed ones alone.
    pub items: Vec<UpdateItem>,
    /// Outdated packages the user put aside (`dismiss`), out of the count
    /// until their `dismissed_until` or a newer version. Empty in the raw
    /// report; `apply_dismissals` fills it on read.
    #[serde(default)]
    pub dismissed: Vec<UpdateItem>,
    /// Root sources only (mas 7 requires root to update): see `AdminAccess`.
    /// Absent on sources that run as the user.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub admin: Option<AdminAccess>,
    /// Homebrew only: formulae whose links point at a keg that was never
    /// installed (brewlinks.rs). Any one of them aborts every `brew upgrade`,
    /// so the panel and the card ask for the fix above the packages.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub broken: Vec<crate::brewlinks::BrokenFormula>,
    /// Homebrew only: renamed formulae `brew outdated` refuses to look past
    /// until each is migrated (`brew migrate <from>`). Absent when none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub migrations: Vec<Migration>,
    /// App Store only: installed apps a newer app has replaced
    /// (superseded.rs). Rows of their own, one action each; never counted
    /// with `items` and never part of "upgrade everything". Absent when none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub superseded: Vec<Superseded>,
    /// App Store only: why the look for superseded apps came up short (the
    /// App Store lookup failed, `mas list` did); the rows found without it
    /// still show. Absent while healthy.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub superseded_error: Option<String>,
    /// App Store only: whether the sudoers rule also allows replacing an app
    /// (`install`, `get`, `uninstall`). A rule written before 2026-12-03
    /// upgrades and no more: `admin` stays `Ready`, this is `NeedsRule`, and
    /// a superseded row offers the admin dialog once more to widen it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub replace_admin: Option<AdminAccess>,
}

/// A formula Homebrew renamed and wants migrated before it will check
/// anything — mirrored by `Migration` in the updates plugin's model.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Migration {
    pub from: String,
    pub to: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateItem {
    pub name: String,
    pub installed: String,
    pub available: String,
    pub kind: Option<String>,
    /// The command that upgrades this one package (`brew upgrade gcc`,
    /// `mas upgrade 409183694`) — what a click on its row runs.
    pub upgrade_command: String,
    /// Unix seconds the dismissal lapses; 0 on a pending package.
    #[serde(default)]
    pub dismissed_until: u64,
}

static REPORT: Mutex<Option<UpdatesReport>> = Mutex::new(None);
/// Odd generations are active. A disable/re-enable invalidates every older scan.
static GENERATION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
fn active(generation: u64) -> bool {
    generation % 2 == 1 && GENERATION.load(Ordering::SeqCst) == generation
}
static REFRESHING: AtomicBool = AtomicBool::new(false);

/// The panel-owned upgrade runner: one child at a time, a queue behind it,
/// the finished runs of this session. Kept apart from REPORT so a refresh
/// landing mid-upgrade never clobbers the tail.
struct Runner {
    /// The run in flight (or the last finished) plus the child's pid while
    /// it runs (for `cancel_upgrade`).
    current: Option<(UpgradeRun, Option<u32>)>,
    queue: VecDeque<UpgradeJob>,
    recent: Vec<UpgradeRun>,
    batch: UpgradeBatch,
    /// Unix seconds the current run last wrote a line (or started): the
    /// stall watchdog's clock.
    last_output: u64,
    /// The current run's whole output on disk (`open_run_log`): the tail
    /// keeps forty lines, and the run of 2026-11-22 needed the rest.
    log: Option<std::fs::File>,
}

static RUNNER: Mutex<Runner> = Mutex::new(Runner {
    current: None,
    queue: VecDeque::new(),
    recent: Vec::new(),
    batch: UpgradeBatch {
        done: 0,
        total: 0,
        failed: 0,
        started_at: 0,
    },
    last_output: 0,
    log: None,
});
/// The approval sheet's state (`Approval`); None when no root job is waiting
/// on one and the last answer was yes.
static APPROVAL: Mutex<Option<Approval>> = Mutex::new(None);
/// Lines of output kept per run — enough to see what brew is doing.
const TAIL_LINES: usize = 40;
/// Finished runs remembered for the panel's "upgraded" marks.
const RECENT_RUNS: usize = 40;

impl Runner {
    fn running(&self) -> bool {
        matches!(self.current.as_ref(), Some((run, _)) if run.finished_at == 0)
    }

    /// Whether `job` is already in flight or waiting — a second click on the
    /// same row must not run it twice.
    fn holds(&self, job: &UpgradeJob) -> bool {
        let same = |run: &UpgradeRun| run.source == job.source && run.item == job.item;
        (self.running() && self.current.as_ref().is_some_and(|(run, _)| same(run)))
            || self.queue.iter().any(|q| q == job)
    }

    /// Queue `jobs`, starting a new batch when the runner is idle. Returns
    /// how many were new.
    fn enqueue(&mut self, jobs: Vec<UpgradeJob>) -> u32 {
        if !self.running() && self.queue.is_empty() {
            self.batch = UpgradeBatch {
                started_at: now_secs(),
                ..Default::default()
            };
        }
        let mut added = 0;
        for job in jobs {
            if self.holds(&job) {
                continue;
            }
            self.queue.push_back(job);
            added += 1;
        }
        self.batch.total += added;
        added
    }

    /// Record the current run as finished and remember it.
    fn finish(&mut self, exit_code: Option<i32>) {
        if let Some((run, pid)) = self.current.as_mut() {
            run.finished_at = now_secs();
            run.exit_code = exit_code;
            *pid = None;
            self.batch.done += 1;
            if !run.cancelled && exit_code != Some(0) {
                self.batch.failed += 1;
            }
            crate::logbook::breadcrumb(
                "updates",
                &format!(
                    "upgrade {}{} finished: {}",
                    run.source,
                    run.item
                        .as_deref()
                        .map(|i| format!(" {i}"))
                        .unwrap_or_default(),
                    match (run.cancelled, run.exit_code) {
                        (true, _) => "cancelled".to_string(),
                        (false, Some(c)) => format!("exit {c}"),
                        (false, None) => "killed".to_string(),
                    }
                ),
            );
            if let Some(mut log) = self.log.take() {
                use std::io::Write;
                let _ = writeln!(
                    log,
                    "# finished {}: {}",
                    run.finished_at,
                    match (run.cancelled, run.exit_code) {
                        (true, _) => "cancelled".to_string(),
                        (false, Some(c)) => format!("exit {c}"),
                        (false, None) => "killed".to_string(),
                    }
                );
            }
            self.recent.push(run.clone());
            if self.recent.len() > RECENT_RUNS {
                let drop_n = self.recent.len() - RECENT_RUNS;
                self.recent.drain(..drop_n);
            }
        }
    }

    /// Drop every waiting job of `source`; the batch shrinks with them.
    /// Returns how many went.
    fn drop_queued(&mut self, source: &str) -> u32 {
        let before = self.queue.len();
        self.queue.retain(|job| job.source != source);
        let dropped = (before - self.queue.len()) as u32;
        self.batch.total = self.batch.total.saturating_sub(dropped);
        dropped
    }

    fn push_tail(&mut self, line: String) {
        self.last_output = now_secs();
        if let Some(log) = self.log.as_mut() {
            use std::io::Write;
            let _ = writeln!(log, "{line}");
        }
        if let Some((run, _)) = self.current.as_mut() {
            run.tail.push(line);
            if run.tail.len() > TAIL_LINES {
                let drop_n = run.tail.len() - TAIL_LINES;
                run.tail.drain(..drop_n);
            }
        }
    }
}

/// Cached report now; kicks a background refresh of the due rows when never
/// run or any row is due. Never blocks — the bar's 1 Hz snapshot always
/// reads the cache.
pub fn report() -> UpdatesReport {
    if !active(GENERATION.load(Ordering::SeqCst)) {
        return UpdatesReport::default();
    }
    if report_due(REPORT.lock().unwrap().as_ref(), now_secs()) {
        kick(false);
    }
    let mut r = effective().unwrap_or_default();
    r.refreshing = REFRESHING.load(Ordering::Relaxed);
    let runner = RUNNER.lock().unwrap();
    r.upgrade = runner.current.as_ref().map(|(run, _)| run.clone());
    r.queue = runner.queue.iter().cloned().collect();
    r.recent = runner.recent.clone();
    r.batch = runner.batch;
    r.approval = APPROVAL.lock().unwrap().clone();
    r
}

/// Queue an upgrade to run inside the app: a whole source (`item` None), one
/// package of it, or `"all"` — every present package manager, one job each,
/// so a failure in one does not stop the rest. Jobs run one at a time in
/// order; a job already running or waiting is not queued twice. Each child
/// is `/bin/sh -c <command>` with the environment the checks get
/// (`check_env`) plus the `sudo -n` shim first on PATH, stdin closed, in its
/// own process group, both streams merged into the run's tail; a child silent
/// for `UPGRADE_STALL` is killed. Jobs of a root source (`SourceDef::root`)
/// take another door: with the sudoers rule in place they wait on the system
/// approval sheet (localauth.rs) and join the queue when it is approved, as
/// `/usr/bin/sudo -n <binary> …`; without the rule they are skipped and the
/// row says what to run once. The bar/panel read the runner through
/// `report()`; when the queue drains a re-check runs so the count drops. Err
/// for an unknown source or package.
pub fn upgrade(source: &str, item: Option<&str>) -> Result<(), String> {
    let mut jobs = jobs_for(source, item)?;
    if let Some(name) = item {
        // Upgrading a dismissed package by hand is the end of its dismissal.
        forget_dismissal(source, name);
    }
    // A half-upgraded formula aborts every brew job on its first line: look
    // before queueing, and leave Homebrew out until its links are fixed (the
    // panel asks, above the packages) rather than failing once per package.
    if jobs.iter().any(|job| job.source == BREW) {
        let broken = brew_broken();
        let blocked = broken.iter().filter(|f| f.repairable()).count();
        set_broken(broken);
        if blocked > 0 {
            crate::logbook::breadcrumb(
                "updates",
                &format!("skipped brew: {blocked} half-upgraded formula(e), fix the links first"),
            );
            jobs.retain(|job| job.source != BREW);
        }
    }
    // A new click retires the last refusal's line.
    {
        let mut approval = APPROVAL.lock().unwrap();
        if matches!(approval.as_ref(), Some(a) if a.state == ApprovalState::Declined) {
            *approval = None;
        }
    }
    let (root_jobs, jobs) = split_root(jobs);
    let mut runner = RUNNER.lock().unwrap();
    let added = runner.enqueue(jobs);
    if added > 0 {
        crate::logbook::breadcrumb(
            "updates",
            &format!(
                "queued {added} upgrade job(s): {source}{}",
                item.map(|i| format!(" {i}")).unwrap_or_default()
            ),
        );
    }
    pump(&mut runner);
    drop(runner);
    let (ready, unruled): (Vec<_>, Vec<_>) = root_jobs
        .into_iter()
        .partition(|job| admin_access_of(&job.source) == Some(AdminAccess::Ready));
    for job in &unruled {
        crate::logbook::breadcrumb(
            "updates",
            &format!(
                "skipped {}: no sudoers rule (allow admin on the row)",
                job.source
            ),
        );
    }
    if !ready.is_empty() {
        let reason = approval_reason(&ready);
        request_approval(ready, reason);
    }
    Ok(())
}

/// Root jobs out of a batch: (root, the rest), order kept.
fn split_root(jobs: Vec<UpgradeJob>) -> (Vec<UpgradeJob>, Vec<UpgradeJob>) {
    jobs.into_iter().partition(|job| is_root(&job.source))
}

fn is_root(source: &str) -> bool {
    SOURCES.iter().any(|def| def.id == source && def.root)
}

/// Re-read every root source's access into the cached report: the rule or
/// the copy it names just changed, and the rows should say so before the
/// next check.
fn recheck_admin() {
    if let Some(report) = REPORT.lock().unwrap().as_mut() {
        for source in &mut report.sources {
            if let Some(def) = SOURCES.iter().find(|d| d.id == source.id && d.root) {
                source.admin =
                    Some(root_path(def).map_or(AdminAccess::NeedsRule, |p| admin_access(&p)));
                if def.id == MAS {
                    source.replace_admin =
                        Some(replace_access(Path::new(crate::sudoers::MAS_COPY)));
                }
            }
        }
    }
}

/// The cached row's `admin`; None for a source that is not root or not in
/// the last report.
fn admin_access_of(source: &str) -> Option<AdminAccess> {
    REPORT
        .lock()
        .unwrap()
        .as_ref()?
        .sources
        .iter()
        .find(|s| s.id == source)?
        .admin
}

/// Put the approval sheet up for `jobs` (all root, all ruled) on its own
/// thread; yes queues them as `root_command`s, no leaves a `Declined` for
/// the panel. One sheet at a time: a click while one is up is ignored.
/// `reason` is the sheet's line, in Apple's template ("scuttler is trying
/// to …"). A superseded job's command is already spelled with `sudo -n`
/// (`superseded::switch_command`) and is queued as it is; the sheet names
/// the App Store as its source.
fn request_approval(jobs: Vec<UpgradeJob>, reason: String) {
    let mut sources: Vec<String> = Vec::new();
    for job in &jobs {
        let source = if job.source == superseded::SOURCE_ID {
            MAS
        } else {
            job.source.as_str()
        };
        if !sources.iter().any(|s| s == source) {
            sources.push(source.to_owned());
        }
    }
    {
        let mut approval = APPROVAL.lock().unwrap();
        if matches!(approval.as_ref(), Some(a) if a.state == ApprovalState::Pending) {
            crate::logbook::breadcrumb("updates", "approval sheet already up; click ignored");
            return;
        }
        *approval = Some(Approval {
            state: ApprovalState::Pending,
            sources: sources.clone(),
            detail: String::new(),
            at: now_secs(),
        });
    }
    crate::logbook::breadcrumb("updates", &format!("approval sheet up: {reason}"));
    std::thread::spawn(move || match crate::localauth::approve(&reason) {
        Ok(()) => {
            *APPROVAL.lock().unwrap() = None;
            let jobs: Vec<UpgradeJob> = jobs
                .into_iter()
                .filter_map(|mut job| {
                    if job.source == superseded::SOURCE_ID {
                        return Some(job);
                    }
                    let def = SOURCES.iter().find(|def| def.id == job.source)?;
                    let path = root_path(def)?;
                    match root_command(&job.command, def.binary, &path) {
                        Some(command) => job.command = command,
                        None => {
                            crate::logbook::breadcrumb(
                                "updates",
                                &format!("refused root job: {}", job.command),
                            );
                            return None;
                        }
                    }
                    Some(job)
                })
                .collect();
            let mut runner = RUNNER.lock().unwrap();
            let added = runner.enqueue(jobs);
            crate::logbook::breadcrumb(
                "updates",
                &format!("approved: queued {added} root upgrade job(s)"),
            );
            pump(&mut runner);
        }
        Err(declined) => {
            crate::logbook::breadcrumb("updates", &format!("approval: {declined}"));
            *APPROVAL.lock().unwrap() = Some(Approval {
                state: ApprovalState::Declined,
                sources,
                detail: declined.to_string(),
                at: now_secs(),
            });
        }
    });
}

/// The sheet's line for an upgrade: the one package by name, else the
/// source's apps.
fn approval_reason(jobs: &[UpgradeJob]) -> String {
    match jobs {
        [job] if job.item.is_some() => format!("upgrade {}", job.item.as_deref().unwrap_or("")),
        _ => {
            let labels: Vec<&str> = jobs
                .iter()
                .filter_map(|job| SOURCES.iter().find(|def| def.id == job.source))
                .map(|def| def.label)
                .fold(Vec::new(), |mut acc, l| {
                    if !acc.contains(&l) {
                        acc.push(l);
                    }
                    acc
                });
            format!("upgrade your {} apps", labels.join(" and "))
        }
    }
}

/// The path a root source runs under `sudo -n`: the one the sudoers rule
/// names. For mas that is scuttler's root-owned copy (`sudoers::MAS_COPY`),
/// never the Homebrew binary the user can overwrite (DECISIONS 2026-11-08).
fn root_path(def: &SourceDef) -> Option<PathBuf> {
    if def.id == "mas" {
        Some(PathBuf::from(crate::sudoers::MAS_COPY))
    } else {
        locate(def.binary)
    }
}

/// `mas upgrade 1 && mas upgrade 2` → each segment that starts with the bare
/// binary runs as `/usr/bin/sudo -n <path> …`: the string the sudoers rule
/// names, matched byte for byte. Segments that are not the binary are left
/// alone.
///
/// The rule allows `mas upgrade *`, so whatever follows `upgrade` runs as
/// root: a binary segment is rewritten only when it is the bare binary or
/// `upgrade` followed by App Store ids (`is_mas_id`). Anything else (a flag,
/// a quoted word, a shell metacharacter) refuses the whole command: `None`.
fn root_command(command: &str, binary: &str, path: &Path) -> Option<String> {
    let prefix = format!("{binary} ");
    command
        .split(" && ")
        .map(str::trim)
        .map(|seg| {
            if seg == binary {
                Some(format!("/usr/bin/sudo -n {}", path.display()))
            } else if let Some(rest) = seg.strip_prefix(&prefix) {
                let mut args = rest.split(' ');
                let ok = args.next() == Some("upgrade") && args.all(is_mas_id);
                ok.then(|| format!("/usr/bin/sudo -n {} {rest}", path.display()))
            } else {
                Some(seg.to_owned())
            }
        })
        .collect::<Option<Vec<_>>>()
        .map(|segs| segs.join(" && "))
}

/// An App Store id as mas prints and takes it: ASCII digits, nothing else
/// (so never a flag). Checked where the id enters (`parse_mas`) and again
/// where it reaches root (`root_command`).
fn is_mas_id(id: &str) -> bool {
    !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit())
}

/// Does the installed sudoers rule name the path this source runs, and is
/// that path there? Read, not probed: the file is root-owned 0444 for exactly
/// this (`sudoers.zsh`); `sudo -l` would say yes for an admin's
/// password-gated `ALL` too. A rule naming any other path (the pre-2026-11-08
/// Homebrew one) is not access: the row asks for admin again, which rewrites
/// it.
///
/// The path must also hold a real binary: a copy made before 0.9 is mas 7's
/// zsh wrapper, which exits 127 under sudo's reset environment, so App Store
/// upgrades failed while the row said ready (2026-11-28). A script means the
/// rule is offered again; writing it copies the real binary.
fn admin_access(bin: &Path) -> AdminAccess {
    let rule = std::fs::read_to_string("/etc/sudoers.d/scuttler").ok();
    access_from(bin, rule.as_deref())
}

/// `admin_access` over an already-read rule file: testable without root.
fn access_from(bin: &Path, rule: Option<&str>) -> AdminAccess {
    let ruled = bin.is_file() && rule.is_some_and(|r| rule_names(r, bin));
    let real = ruled && !file_head(bin).is_some_and(|head| is_script(&head));
    if real {
        AdminAccess::Ready
    } else {
        AdminAccess::NeedsRule
    }
}

/// The first bytes of a file: enough to tell a script from a binary without
/// reading a multi-megabyte executable.
fn file_head(path: &Path) -> Option<Vec<u8>> {
    use std::io::Read;
    let mut head = Vec::with_capacity(2);
    std::fs::File::open(path)
        .ok()?
        .take(2)
        .read_to_end(&mut head)
        .ok()?;
    Some(head)
}

/// A file that starts `#!` is a script, not the binary the rule means.
fn is_script(head: &[u8]) -> bool {
    head.starts_with(b"#!")
}

/// A non-comment line of `sudoers` grants `<bin> upgrade`.
fn rule_names(sudoers: &str, bin: &Path) -> bool {
    let needle = format!("{} upgrade", bin.display());
    sudoers
        .lines()
        .map(str::trim)
        .filter(|line| !line.starts_with('#'))
        .any(|line| line.contains(&needle))
}

/// Whether the installed rule also lets the panel replace a superseded app:
/// everything `admin_access` asks, plus `install`, `get` and `uninstall` of
/// one App Store id at the same path. A rule from before 2026-12-03 names
/// `upgrade` only, so it reads `NeedsRule` here while upgrades stay `Ready`.
fn replace_access(bin: &Path) -> AdminAccess {
    let rule = std::fs::read_to_string("/etc/sudoers.d/scuttler").ok();
    replace_access_from(bin, rule.as_deref())
}

/// `replace_access` over an already-read rule file.
fn replace_access_from(bin: &Path, rule: Option<&str>) -> AdminAccess {
    let widened = access_from(bin, rule) == AdminAccess::Ready
        && rule.is_some_and(|r| rule_allows_replace(r, bin));
    if widened {
        AdminAccess::Ready
    } else {
        AdminAccess::NeedsRule
    }
}

/// A non-comment line of `sudoers` grants each of `<bin> install <id>`,
/// `<bin> get <id>` and `<bin> uninstall <id>`, the id spelled as digits.
fn rule_allows_replace(sudoers: &str, bin: &Path) -> bool {
    ["install", "get", "uninstall"].iter().all(|verb| {
        let needle = format!("{} {verb} [0-9]", bin.display());
        sudoers
            .lines()
            .map(str::trim)
            .filter(|line| !line.starts_with('#'))
            .any(|line| line.contains(&needle))
    })
}

/// The jobs an `upgrade` request expands to.
fn jobs_for(source: &str, item: Option<&str>) -> Result<Vec<UpgradeJob>, String> {
    if source == "all" {
        // The package managers only: the app's own update relaunches, which
        // would cut a batch short — it is one click on its own row.
        let mut jobs = Vec::new();
        for def in SOURCES.iter().filter(|def| locate(def.binary).is_some()) {
            jobs.extend(jobs_for(def.id, None)?);
        }
        return Ok(jobs);
    }
    if item.is_none() {
        // Some of this manager's packages are dismissed, and its bare command
        // would upgrade them too — so one job per pending package instead
        // (none when every outdated package is dismissed). A root source
        // (App Store) is always one job per app: each app that lands drops
        // the count at once, one slow download does not hold the rest's
        // result, and the one approval sheet still covers them all.
        let per_item = if is_root(source) {
            effective().and_then(|r| r.sources.into_iter().find(|s| s.id == source))
        } else {
            dismissal_aware(source)
        };
        if let Some(src) = per_item {
            return Ok(src
                .items
                .iter()
                .map(|i| UpgradeJob {
                    replacement: None,
                    source: source.to_owned(),
                    item: Some(i.name.clone()),
                    command: i.upgrade_command.clone(),
                })
                .collect());
        }
    }
    let command = match item {
        // The app row is one item that is the source: either way, selfupdate.
        Some(_) if source == crate::selfupdate::SOURCE_ID => upgrade_command(source),
        Some(name) => item_command(source, name),
        None => upgrade_command(source),
    }
    .ok_or_else(|| match item {
        Some(name) => format!("unknown package {name} in {source}"),
        None => format!("unknown update source: {source}"),
    })?;
    Ok(vec![UpgradeJob {
        replacement: None,
        source: source.to_owned(),
        item: item
            .filter(|_| source != crate::selfupdate::SOURCE_ID)
            .map(str::to_owned),
        command,
    }])
}

/// Start the next queued job if nothing is running. Called with the runner
/// locked; the child's completion thread calls it again.
fn pump(runner: &mut Runner) {
    if runner.running() {
        return;
    }
    let Some(job) = runner.queue.pop_front() else {
        return;
    };
    if job.source == crate::selfupdate::SOURCE_ID {
        start_selfupdate(runner, job);
        return;
    }
    let mut cmd = Command::new("/bin/sh");
    cmd.args(["-c", &job.command])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        // Its own group, so cancel and the watchdog reach grandchildren too.
        .process_group(0)
        // Quiet brew's post-run advice; the tail is short.
        .env("HOMEBREW_NO_ENV_HINTS", "1");
    for (k, v) in check_env(Path::new("/bin/sh")) {
        let v = if k == "PATH" { with_sudo_shim(v) } else { v };
        cmd.env(k, v);
    }
    let run = UpgradeRun {
        source: job.source.clone(),
        item: job.item.clone(),
        command: job.command.clone(),
        started_at: now_secs(),
        ..Default::default()
    };
    crate::logbook::breadcrumb("updates", &format!("upgrade in panel: {}", job.command));
    let mut child = match cmd.spawn() {
        Ok(child) => child,
        Err(e) => {
            runner.current = Some((run, None));
            runner.push_tail(format!("spawn failed: {e}"));
            runner.finish(Some(127));
            pump(runner);
            return;
        }
    };
    let started_at = run.started_at;
    runner.log = open_run_log(&run);
    runner.current = Some((run, Some(child.id())));
    runner.last_output = now_secs();
    let pid = child.id();
    std::thread::spawn(move || watchdog(pid, started_at));
    let out_h = tail_lines(child.stdout.take(), job.source.clone());
    let err_h = tail_lines(child.stderr.take(), job.source.clone());
    std::thread::spawn(move || {
        let mut code = child.wait().ok().and_then(|status| status.code());
        let _ = out_h.join();
        let _ = err_h.join();
        if let Some(entry) = &job.replacement {
            if let Some((_, pid)) = RUNNER.lock().unwrap().current.as_mut() {
                *pid = None;
            }
            if code == Some(0) {
                code = match remove_confirmed(entry) {
                    Ok(exit) => exit,
                    Err(why) => {
                        RUNNER.lock().unwrap().push_tail(why);
                        Some(1)
                    }
                };
            }
        }
        let mut runner = RUNNER.lock().unwrap();
        runner.finish(code);
        let landed = (code == Some(0)).then(|| job.item.clone()).flatten();
        let replaced = job.source == superseded::SOURCE_ID;
        // One dangling link fails every brew job the same way: stop at the
        // first, so the panel reports one cause instead of one per package.
        let broken_links = runner
            .current
            .as_ref()
            .is_some_and(|(run, _)| link_failure(run));
        if broken_links {
            let dropped = runner.drop_queued(BREW);
            crate::logbook::breadcrumb(
                "updates",
                &format!("brew stopped on a dangling link: dropped {dropped} queued brew job(s)"),
            );
        }
        pump(&mut runner);
        let drained = !runner.running();
        drop(runner);
        if broken_links {
            set_broken(brew_broken());
        }
        match landed {
            // The old app is gone: its row goes now, the check confirms it.
            Some(key) if replaced => drop_superseded(&key),
            Some(name) => drop_item(&job.source, &name),
            None => {}
        }
        if drained {
            kick(true);
        } else {
            recheck_source(if replaced { MAS } else { &job.source });
        }
    });
}

/// The app's own update: in-process, not a shell — download → verify → swap
/// → relaunch (selfupdate.rs). The run's tail carries the steps; `x` cannot
/// cancel it (a half-swapped bundle is worse than a finished one).
fn start_selfupdate(runner: &mut Runner, job: UpgradeJob) {
    runner.current = Some((
        UpgradeRun {
            source: job.source,
            item: None,
            command: "scuttler update".into(),
            started_at: now_secs(),
            ..Default::default()
        },
        None,
    ));
    crate::logbook::breadcrumb("updates", "upgrade scuttler in panel (selfupdate)");
    std::thread::spawn(|| {
        let push = |line: String| RUNNER.lock().unwrap().push_tail(line);
        let result = crate::selfupdate::install(&push);
        // Ok never returns: the process relaunched.
        if let Err(e) = result {
            push(format!("error: {e}"));
            let mut runner = RUNNER.lock().unwrap();
            runner.finish(Some(1));
            crate::logbook::breadcrumb("selfupdate", &format!("failed: {e}"));
            pump(&mut runner);
        }
    });
}

/// Upgrade runs kept on disk, newest last to go.
const RUN_LOGS_KEPT: usize = 20;

/// `~/Library/Logs/scuttler-upgrades/<started>-<source>[-<item>].log`: the
/// command, then every line the run prints, then how it ended. Best-effort;
/// None in tests (they must not write the developer's logs) or when the
/// directory cannot be made. Older logs past `RUN_LOGS_KEPT` are removed.
fn open_run_log(run: &UpgradeRun) -> Option<std::fs::File> {
    use std::io::Write;
    if cfg!(test) {
        return None;
    }
    let dir = dirs::home_dir()?.join("Library/Logs/scuttler-upgrades");
    std::fs::create_dir_all(&dir).ok()?;
    let mut old: Vec<PathBuf> = std::fs::read_dir(&dir)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "log"))
        .collect();
    // Names start with the epoch second, so name order is age order.
    old.sort();
    let excess = (old.len() + 1).saturating_sub(RUN_LOGS_KEPT);
    for path in old.iter().take(excess) {
        let _ = std::fs::remove_file(path);
    }
    let mut file = std::fs::File::create(dir.join(run_log_name(run))).ok()?;
    let _ = writeln!(file, "# {}", run.command);
    Some(file)
}

/// The log file's name for a run; the item is reduced to file-safe characters.
fn run_log_name(run: &UpgradeRun) -> String {
    let item: String = run
        .item
        .as_deref()
        .unwrap_or_default()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '@' | '-') {
                c
            } else {
                '_'
            }
        })
        .collect();
    let sep = if item.is_empty() { "" } else { "-" };
    format!("{}-{}{sep}{item}.log", run.started_at, run.source)
}

/// Kill the in-flight panel upgrade and drop everything queued behind it; a
/// no-op when nothing is running.
pub fn cancel_upgrade() {
    let mut runner = RUNNER.lock().unwrap();
    let dropped = runner.queue.len() as u32;
    runner.queue.clear();
    runner.batch.total = runner.batch.total.saturating_sub(dropped);
    if let Some((run, None)) = runner.current.as_mut() {
        if run.source == superseded::SOURCE_ID && run.finished_at == 0 {
            run.cancelled = true;
        }
    }
    if let Some((run, Some(pid))) = runner.current.as_mut() {
        run.cancelled = true;
        let pid = *pid;
        // TERM to the group (brew forwards it anyway); KILL after the grace
        // for anything that ignored it, if the same run is still in flight.
        kill_group(pid, "-TERM");
        std::thread::spawn(move || {
            std::thread::sleep(KILL_GRACE);
            if run_live(&RUNNER.lock().unwrap(), pid) {
                kill_group(pid, "-KILL");
            }
        });
    }
}

/// `/bin/kill <sig> -- -<pid>`: the child's whole process group, no libc dep
/// for one signal.
fn kill_group(pid: u32, sig: &str) {
    let _ = Command::new("/bin/kill")
        .args([sig, "--", &format!("-{pid}")])
        .status();
}

/// The run with child `pid` is still the one in flight.
fn run_live(runner: &Runner, pid: u32) -> bool {
    matches!(runner.current.as_ref(), Some((run, Some(p))) if *p == pid && run.finished_at == 0)
}

/// Kill a run that has gone silent for `UPGRADE_STALL`; returns when the run
/// ends either way. One per run, sleeping between looks.
fn watchdog(pid: u32, started_at: u64) {
    loop {
        std::thread::sleep(Duration::from_secs(30));
        let mut runner = RUNNER.lock().unwrap();
        let source = match runner.current.as_ref() {
            Some((run, _)) if run.started_at == started_at => run.source.clone(),
            _ => return,
        };
        if !run_live(&runner, pid) {
            return;
        }
        let limit = stall_for(&source);
        if stalled(runner.last_output, now_secs(), limit) {
            runner.push_tail(format!(
                "no output for {} min: killed",
                limit.as_secs() / 60
            ));
            crate::logbook::breadcrumb("updates", "upgrade stalled: killed");
            kill_group(pid, "-KILL");
            return;
        }
    }
}

fn stalled(last_output: u64, now: u64, limit: Duration) -> bool {
    now.saturating_sub(last_output) >= limit.as_secs()
}

/// The shim dir (`SUDO_SHIM`) ahead of `path`. Written under the state dir
/// when missing or stale; on any failure the plain PATH is used.
fn with_sudo_shim(path: std::ffi::OsString) -> std::ffi::OsString {
    let Some(dir) = sudo_shim_dir() else {
        return path;
    };
    let mut all = vec![dir];
    all.extend(std::env::split_paths(&path));
    std::env::join_paths(all).unwrap_or(path)
}

fn sudo_shim_dir() -> Option<PathBuf> {
    let dir = crate::config::state_dir().join("shim");
    write_sudo_shim(&dir).ok()?;
    Some(dir)
}

fn write_sudo_shim(dir: &Path) -> std::io::Result<()> {
    let shim = dir.join("sudo");
    if std::fs::read_to_string(&shim).ok().as_deref() == Some(SUDO_SHIM) {
        return Ok(());
    }
    std::fs::create_dir_all(dir)?;
    std::fs::write(&shim, SUDO_SHIM)?;
    std::fs::set_permissions(&shim, std::fs::Permissions::from_mode(0o755))
}

/// Pipe → the run's tail, line by line as they arrive (so the panel sees
/// progress, not a dump at the end). Both streams feed the same tail.
/// A package the line says just finished (Homebrew's bottle and cask lines)
/// leaves the cached report at once, so the bar counts down during a
/// one-command `brew upgrade` rather than at its end.
fn tail_lines<R: Read + Send + 'static>(
    pipe: Option<R>,
    source: String,
) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        let Some(pipe) = pipe else { return };
        for line in std::io::BufReader::new(pipe).lines().map_while(Result::ok) {
            let line = line.trim_end().to_owned();
            if line.is_empty() {
                continue;
            }
            let done = (source == BREW)
                .then(|| brew_upgraded(&line))
                .flatten()
                .map(str::to_owned);
            RUNNER.lock().unwrap().push_tail(line);
            if let Some(name) = done {
                drop_item(&source, &name);
            }
        }
    })
}

/// The formula or cask a Homebrew output line reports as installed: the
/// beer-mug line (U+1F37A) then `/opt/homebrew/Cellar/<name>/<version>: 12
/// files, 3MB`, or then `<name> was successfully upgraded!`.
fn brew_upgraded(line: &str) -> Option<&str> {
    let rest = line.trim_start().strip_prefix('\u{1f37a}')?.trim_start();
    if let Some(name) = rest.strip_suffix(" was successfully upgraded!") {
        return Some(name.trim()).filter(|n| !n.is_empty() && !n.contains(' '));
    }
    let (_, after) = rest.split_once("/Cellar/")?;
    after.split('/').next().filter(|n| !n.is_empty())
}

/// Take one package out of `source`'s cached row: it was just upgraded. A
/// tap-qualified name (`user/tap/name`) matches its last part.
fn drop_item(source: &str, name: &str) {
    if let Some(report) = REPORT.lock().unwrap().as_mut() {
        if let Some(row) = report.sources.iter_mut().find(|s| s.id == source) {
            row.items
                .retain(|i| i.name != name && i.name.rsplit('/').next() != Some(name));
        }
    }
}

/// Check one source again on its own thread and put its fresh row in the
/// cached report: after each job, so the bar follows the batch instead of
/// waiting for it to drain.
fn recheck_source(id: &str) {
    let generation = GENERATION.load(Ordering::SeqCst);
    if !active(generation) {
        return;
    }
    let Some(def) = SOURCES.iter().find(|d| d.id == id) else {
        return;
    };
    let Some(bin) = locate(def.binary) else {
        return;
    };
    std::thread::spawn(move || {
        let fresh = check_source(def, &bin, generation);
        if let Some(report) = REPORT.lock().unwrap().as_mut() {
            if !active(generation) {
                return;
            }
            if let Some(row) = report.sources.iter_mut().find(|s| s.id == fresh.id) {
                *row = fresh;
            }
        }
    });
}

/// Force a refresh now; a no-op while one is already in flight (`r` in the
/// panel, `touch triggers/plugin.updates`).
pub fn refresh() {
    kick(true);
}

/// After an upgrade is handed to the terminal the report is stale but we
/// can't see when the upgrade finishes — so re-check a couple of times on a
/// short fuse (brew takes a minute or two; a long cask install, longer)
/// instead of leaving the old count in the bar until the next interval.
pub fn refresh_after_upgrade() {
    let generation = GENERATION.load(Ordering::SeqCst);
    if !active(generation) {
        return;
    }
    std::thread::spawn(move || {
        for secs in [90, 300, 900] {
            std::thread::sleep(Duration::from_secs(secs));
            if !active(generation) {
                return;
            }
            kick(true);
        }
    });
}

/// The shell command that upgrades one source (`SOURCES`' `upgrade_command`),
/// or — for `"all"` — every *present* source's command (binary locates, via
/// `locate`) joined with ` && ` in table order (the terminal hand-off's
/// shape; the in-app runner queues one job per source instead). A source
/// with dismissed packages contributes its pending packages' own commands
/// (nothing when none is pending). `None` for an unknown source id.
pub fn upgrade_command(source: &str) -> Option<String> {
    if source == crate::selfupdate::SOURCE_ID {
        return Some(crate::selfupdate::UPGRADE_COMMAND.to_string());
    }
    if source == "all" {
        let joined = SOURCES
            .iter()
            .filter(|def| locate(def.binary).is_some())
            .map(|def| match dismissal_aware(def.id) {
                Some(src) => src.upgrade_command,
                None => def.upgrade_command.to_owned(),
            })
            .filter(|cmd| !cmd.is_empty())
            .collect::<Vec<_>>()
            .join(" && ");
        return Some(joined);
    }
    if let Some(src) = dismissal_aware(source) {
        return Some(src.upgrade_command);
    }
    SOURCES
        .iter()
        .find(|def| def.id == source)
        .map(|def| def.upgrade_command.to_string())
}

/// The command that upgrades one package, read off the cached report (the
/// parsers compute it with the item). `None` when the source or the package
/// is not in the last report — a click on a stale row does nothing rather
/// than guessing.
pub fn item_command(source: &str, item: &str) -> Option<String> {
    let report = REPORT.lock().unwrap();
    report
        .as_ref()?
        .sources
        .iter()
        .find(|s| s.id == source)?
        .items
        .iter()
        .find(|i| i.name == item)
        .map(|i| i.upgrade_command.clone())
}

/// Called at boot and on configuration changes. Serialize with publication.
pub fn configure(enabled: bool) {
    let mut report = REPORT.lock().unwrap();
    if (GENERATION.load(Ordering::SeqCst) % 2 == 1) == enabled {
        return;
    }
    GENERATION.fetch_add(1, Ordering::SeqCst);
    *report = None;
    drop(report);
    if enabled {
        kick(true);
    } else {
        TRASH_ERRORS.lock().unwrap().clear();
        *DISMISSALS.lock().unwrap() = None;
        *BREW_PREFIX.lock().unwrap() = None;
    }
}

/// Refresh in the background: every present source when `force`, else only
/// the rows that are due (or new). No-op while a refresh is in flight.
fn kick(force: bool) {
    let generation = GENERATION.load(Ordering::SeqCst);
    if !active(generation) || REFRESHING.swap(true, Ordering::SeqCst) {
        return;
    }
    std::thread::spawn(move || {
        let prev = REPORT.lock().unwrap().clone();
        let report = scan(prev.as_ref(), force, generation);
        if force || moved(prev.as_ref(), &report) {
            crate::logbook::breadcrumb("updates", &summary(&report));
        }
        let mut slot = REPORT.lock().unwrap();
        if active(generation) {
            *slot = Some(report);
        }
        REFRESHING.store(false, Ordering::SeqCst);
        drop(slot);
        if !active(generation) {
            kick(true);
        }
    });
}

/// How often a source is re-checked; zero (always due) for an unknown id.
fn interval(id: &str) -> Duration {
    if id == crate::selfupdate::SOURCE_ID {
        // One request to GitHub's unauthenticated API (60/hour per IP), for
        // releases that land days apart.
        return SLOW;
    }
    SOURCES
        .iter()
        .find(|def| def.id == id)
        .map_or(Duration::ZERO, |def| def.interval)
}

/// A row needs re-checking once its interval has passed, or `ERROR_RETRY`
/// after a failed check. Wall-clock seconds, not `Instant`: macOS's
/// monotonic clock stops during sleep, so a Mac that slept overnight would
/// otherwise keep serving last night's rows.
fn is_due(source: &UpdateSource, interval: Duration, now: u64) -> bool {
    let wait = if source.error.is_some() {
        interval.min(ERROR_RETRY)
    } else {
        interval
    };
    now.saturating_sub(source.checked_at) >= wait.as_secs()
}

fn report_due(cached: Option<&UpdatesReport>, now: u64) -> bool {
    cached.is_none_or(|r| r.sources.iter().any(|s| is_due(s, interval(&s.id), now)))
}

/// Whether any row's result (count or error) differs from the last report —
/// a five-minute cadence logs only what moved, not a line per tick.
fn moved(prev: Option<&UpdatesReport>, next: &UpdatesReport) -> bool {
    prev.is_none_or(|p| summary(p) != summary(next))
}

/// One log line per refresh that changed something — what it found
/// (`brew 3 · mas 0 · pnpm error: …`), without opening the panel.
fn summary(report: &UpdatesReport) -> String {
    let parts: Vec<String> = report
        .sources
        .iter()
        .map(|s| match &s.error {
            Some(e) => format!("{} error: {e}", s.id),
            None => format!("{} {}", s.id, s.items.len()),
        })
        .collect();
    if parts.is_empty() {
        "refreshed: no package managers found".to_string()
    } else {
        format!("refreshed: {}", parts.join(" · "))
    }
}

// ---- dismissals ----------------------------------------------------------

/// A package the user put aside for a while (`d` in the panel, "dismiss
/// 24h" on a failed row): out of the count, the cell and the card, listed
/// dim in the panel, until `until` — or until the manager offers a version
/// other than `available`, when the fix may have landed and the row comes
/// back on its own.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Dismissal {
    available: String,
    until: u64,
}

/// Keyed `"<source>:<name>"`. Persisted whole as JSON in the state dir so a
/// dismissal survives a relaunch; a handful of entries at most.
type Dismissals = BTreeMap<String, Dismissal>;

static DISMISSALS: Mutex<Option<Dismissals>> = Mutex::new(None);

fn dismissals_path() -> PathBuf {
    crate::config::state_dir().join("updates-dismissed.json")
}

fn dismissal_key(source: &str, item: &str) -> String {
    format!("{source}:{item}")
}

/// Run `f` over the dismissals, read from disk on first use (an unreadable
/// file counts as none). Under `cargo test` they start empty and
/// `dismiss`/`restore` are never called: the tests must not read or write
/// this Mac's real state.
fn with_dismissals<T>(f: impl FnOnce(&mut Dismissals) -> T) -> T {
    let mut guard = DISMISSALS.lock().unwrap();
    let map = guard.get_or_insert_with(|| {
        if cfg!(test) {
            Dismissals::new()
        } else {
            load_dismissals(&dismissals_path())
        }
    });
    f(map)
}

fn load_dismissals(path: &Path) -> Dismissals {
    std::fs::read(path)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

/// Write-to-temp + rename (agents.rs's shape), lapsed entries dropped on the
/// way out.
fn save_dismissals(path: &Path, map: &mut Dismissals, now: u64) -> std::io::Result<()> {
    map.retain(|_, d| d.until > now);
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let json = serde_json::to_vec_pretty(map).map_err(std::io::Error::other)?;
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, json)?;
    std::fs::rename(&tmp, path)
}

/// Move each source's dismissed packages out of `items` into `dismissed`.
/// A dismissal holds while it has not lapsed and the manager still offers
/// the version it was made against. A source with any dismissed package
/// gets its pending packages' own commands as its `upgrade_command`, so
/// "upgrade all" (and `t`) leave the dismissed ones alone.
fn apply_dismissals(report: &mut UpdatesReport, map: &Dismissals, now: u64) {
    if map.is_empty() {
        return;
    }
    for source in &mut report.sources {
        let mut pending = Vec::new();
        source.dismissed.clear();
        for mut item in std::mem::take(&mut source.items) {
            match map.get(&dismissal_key(&source.id, &item.name)) {
                Some(d) if d.until > now && d.available == item.available => {
                    item.dismissed_until = d.until;
                    source.dismissed.push(item);
                }
                _ => pending.push(item),
            }
        }
        source.items = pending;
        if !source.dismissed.is_empty() {
            source.upgrade_command = source
                .items
                .iter()
                .map(|i| i.upgrade_command.as_str())
                .collect::<Vec<_>>()
                .join(" && ");
        }
    }
}

/// The cached report with dismissals applied — what every reader gets; None
/// before the first refresh.
fn effective() -> Option<UpdatesReport> {
    let mut r = REPORT.lock().unwrap().clone()?;
    let now = now_secs();
    with_dismissals(|map| apply_dismissals(&mut r, map, now));
    Some(r)
}

/// A source as the user sees it, only when some of it is dismissed — the
/// case where its bare command would do too much.
fn dismissal_aware(source: &str) -> Option<UpdateSource> {
    effective()?
        .sources
        .into_iter()
        .find(|s| s.id == source)
        .filter(|s| !s.dismissed.is_empty())
}

/// Put one outdated package aside for `secs` (`d` in the panel, "dismiss
/// 24h" on a failed row): out of the count, the cell and the card, listed
/// dim in the panel, until then — or until the manager offers a version
/// other than today's. Err for a package not in the last report, or when
/// the state file cannot be written.
pub fn dismiss(source: &str, item: &str, secs: u64) -> Result<(), String> {
    let available = REPORT
        .lock()
        .unwrap()
        .as_ref()
        .and_then(|r| r.sources.iter().find(|s| s.id == source))
        .and_then(|s| s.items.iter().find(|i| i.name == item))
        .map(|i| i.available.clone())
        .ok_or_else(|| format!("unknown package {item} in {source}"))?;
    let now = now_secs();
    with_dismissals(|map| {
        map.insert(
            dismissal_key(source, item),
            Dismissal {
                available,
                until: now + secs,
            },
        );
        save_dismissals(&dismissals_path(), map, now)
    })
    .map_err(|e| format!("could not save the dismissal: {e}"))?;
    crate::logbook::breadcrumb(
        "updates",
        &format!("dismissed {source} {item} for {}h", secs / 3600),
    );
    Ok(())
}

/// Bring a dismissed package back now (`↵` on its dim row). Ok, and
/// nothing done, when it was not dismissed.
pub fn restore(source: &str, item: &str) -> Result<(), String> {
    if forget_dismissal(source, item) {
        crate::logbook::breadcrumb("updates", &format!("restored {source} {item}"));
    }
    Ok(())
}

/// Drop a dismissal if there is one; true when there was. A save failure
/// only logs: the in-memory map is already right for this session.
fn forget_dismissal(source: &str, item: &str) -> bool {
    let now = now_secs();
    with_dismissals(|map| {
        if map.remove(&dismissal_key(source, item)).is_none() {
            return false;
        }
        if let Err(e) = save_dismissals(&dismissals_path(), map, now) {
            crate::logbook::breadcrumb("updates", &format!("could not save dismissals: {e}"));
        }
        true
    })
}

// ---- sources -----------------------------------------------------------

struct SourceDef {
    id: &'static str,
    label: &'static str,
    binary: &'static str,
    args: &'static [&'static str],
    upgrade_command: &'static str,
    parser: fn(&str) -> Result<Vec<UpdateItem>, String>,
    interval: Duration,
    /// Upgrading needs root (mas 7): the panel runs it as `sudo -n <binary>`
    /// under the sudoers rule, after the approval sheet (DECISIONS 2026-11-06).
    root: bool,
}

/// Table order from the plan; the report preserves it.
const SOURCES: &[SourceDef] = &[
    SourceDef {
        id: "brew",
        label: "Homebrew",
        binary: "brew",
        // ~3 s of Ruby per run; the other three take ~0.2 s.
        args: &["outdated", "--json=v2"],
        upgrade_command: "brew upgrade",
        parser: parse_brew,
        interval: SLOW,
        root: false,
    },
    SourceDef {
        id: "mas",
        label: "App Store",
        binary: "mas",
        args: &["outdated"],
        upgrade_command: "mas upgrade",
        parser: parse_mas,
        interval: CHEAP,
        root: true,
    },
    SourceDef {
        id: "pnpm",
        label: "pnpm",
        binary: "pnpm",
        args: &["outdated", "-g", "--json"],
        upgrade_command: "pnpm update -g --latest",
        parser: parse_pnpm,
        interval: CHEAP,
        root: false,
    },
    SourceDef {
        id: "mise",
        label: "mise",
        binary: "mise",
        args: &["outdated", "--json"],
        upgrade_command: "mise upgrade",
        parser: parse_mise,
        interval: CHEAP,
        root: false,
    },
];

/// A report row: kept from the last report, or being checked on its thread.
enum Row {
    Kept(Box<UpdateSource>),
    Checking(std::thread::JoinHandle<UpdateSource>),
}

/// Every present source that is due (all of them when `force`, or with no
/// previous report) runs on its own thread, in parallel; the rest keep their
/// last row. The report is assembled once every check has finished (or timed
/// out), in table order.
fn scan(prev: Option<&UpdatesReport>, force: bool, generation: u64) -> UpdatesReport {
    let now = now_secs();
    let keep = |id: &str| {
        prev.and_then(|r| r.sources.iter().find(|s| s.id == id))
            .filter(|s| !force && !is_due(s, interval(id), now))
            .cloned()
    };
    let rows: Vec<Row> = SOURCES
        .iter()
        .take_while(|_| active(generation))
        .filter_map(|def| locate(def.binary).map(|bin| (def, bin)))
        .map(|(def, bin)| match keep(def.id) {
            Some(row) => Row::Kept(Box::new(row)),
            None => Row::Checking(std::thread::spawn(move || {
                check_source(def, &bin, generation)
            })),
        })
        .collect();
    let mut sources: Vec<UpdateSource> = Vec::new();
    // scuttler itself first (selfupdate.rs); absent from dev/unsigned builds
    // and when `config.updates.checkSelf` is off — off means no request.
    if active(generation) && crate::selfupdate::eligible() {
        sources.push(keep(crate::selfupdate::SOURCE_ID).unwrap_or_else(crate::selfupdate::check));
    }
    sources.extend(rows.into_iter().filter_map(|row| match row {
        Row::Kept(source) => Some(*source),
        Row::Checking(handle) => handle.join().ok(),
    }));
    UpdatesReport {
        generated_at: now_secs(),
        sources,
        ..Default::default()
    }
}

/// Run one source's check command and turn the outcome into a report row.
/// pnpm exits non-zero when packages are outdated — that's not an error, so
/// the parser is tried on stdout regardless of exit status; a parse failure
/// (or a timeout) is what makes a source `error`.
fn check_source(def: &'static SourceDef, bin: &Path, generation: u64) -> UpdateSource {
    if !active(generation) {
        return UpdateSource::default();
    }
    let mut migrations = Vec::new();
    let (items, error) = match run_check_with_status(bin, def.args, def.id == "pnpm", CHECK_TIMEOUT)
    {
        Err(e) => (Vec::new(), Some(e)),
        Ok((stdout, stderr)) => {
            if def.id == BREW {
                migrations = parse_migrations(&stderr);
            }
            match (def.parser)(&stdout) {
                Ok(items) => (items, None),
                Err(parse_err) => (Vec::new(), Some(error_line(&stderr).unwrap_or(parse_err))),
            }
        }
    };
    if !active(generation) {
        return UpdateSource::default();
    }
    let (superseded, superseded_error) = if def.id == MAS {
        check_superseded(bin, generation)
    } else {
        (Vec::new(), None)
    };
    UpdateSource {
        id: def.id.into(),
        label: def.label.into(),
        upgrade_command: def.upgrade_command.into(),
        checked_at: now_secs(),
        error,
        items,
        dismissed: Vec::new(),
        admin: def
            .root
            .then(|| root_path(def).map_or(AdminAccess::NeedsRule, |p| admin_access(&p))),
        broken: if def.id == BREW {
            brew_broken()
        } else {
            Vec::new()
        },
        migrations,
        superseded,
        superseded_error,
        replace_admin: (def.id == MAS).then(|| replace_access(Path::new(crate::sudoers::MAS_COPY))),
    }
}

// ---- superseded App Store apps (superseded.rs) ------------------------------

/// The App Store source id: the one source that carries superseded apps.
const MAS: &str = "mas";
/// Serialize the single catalog request across a scan and a post-upgrade check.
static LOOKUP: Mutex<()> = Mutex::new(());
/// A move to the Trash is in flight.
static TRASHING: AtomicBool = AtomicBool::new(false);
/// Why a row's move to the Trash failed, by key, until its next try: kept
/// apart from the report because every check rebuilds the rows.
static TRASH_ERRORS: Mutex<BTreeMap<String, String>> = Mutex::new(BTreeMap::new());

fn store_cache_path() -> PathBuf {
    crate::config::state_dir().join("appstore-lookup.json")
}

/// Resolve the catalog on the App Store worker before publishing the row.
/// The lookup can no longer finish early and patch an older report.
fn check_superseded(bin: &Path, generation: u64) -> (Vec<Superseded>, Option<String>) {
    let installed = match run_check(bin, &["list", "--json"], CHECK_TIMEOUT) {
        Ok((stdout, _)) => superseded::parse_mas_list(&stdout),
        Err(e) => return (Vec::new(), Some(format!("mas list: {e}"))),
    };
    if !active(generation) {
        return (vec![], None);
    }
    let betas = superseded::beta_xcodes(Path::new("/Applications"));
    let mut cache = superseded::StoreCache::default();
    if !cfg!(test) && !superseded::candidates(&installed).is_empty() {
        let _guard = LOOKUP.lock().unwrap();
        if !active(generation) {
            return (vec![], None);
        }
        cache = superseded::load_cache(&store_cache_path());
        let requests =
            superseded::lookup_pass(&installed, &mut cache, now_secs(), &superseded::fetch);
        if requests > 0 && active(generation) {
            if let Err(e) = superseded::save_cache(&store_cache_path(), &cache) {
                crate::logbook::breadcrumb("updates", &format!("could not save the lookup: {e}"));
            }
        }
    }
    let mut found = superseded::detect(&installed, &cache, &betas);
    let error = cache
        .error
        .map(|why| format!("App Store lookup failed: {why}"));
    found.retain(|s| s.path.as_deref().is_none_or(|p| Path::new(p).exists()));
    let errors = TRASH_ERRORS.lock().unwrap();
    for entry in &mut found {
        entry.running = is_running(entry);
        entry.error = errors.get(&entry.key).cloned();
    }
    (found, error)
}

fn is_running(entry: &Superseded) -> bool {
    entry
        .path
        .as_deref()
        .is_some_and(|path| crate::app_bundles::is_running(entry.bundle_id.as_deref(), path))
}

/// One superseded row of the cached report.
fn superseded_entry(key: &str) -> Option<Superseded> {
    REPORT
        .lock()
        .unwrap()
        .as_ref()?
        .sources
        .iter()
        .find(|s| s.id == MAS)?
        .superseded
        .iter()
        .find(|s| s.key == key)
        .cloned()
}

fn set_superseded(key: &str, f: impl FnOnce(&mut Superseded)) {
    if let Some(report) = REPORT.lock().unwrap().as_mut() {
        if let Some(row) = report.sources.iter_mut().find(|s| s.id == MAS) {
            if let Some(entry) = row.superseded.iter_mut().find(|s| s.key == key) {
                f(entry);
            }
        }
    }
}

/// Take one superseded row out of the cached report: it was just dealt with.
fn drop_superseded(key: &str) {
    if let Some(report) = REPORT.lock().unwrap().as_mut() {
        if let Some(row) = report.sources.iter_mut().find(|s| s.id == MAS) {
            row.superseded.retain(|s| s.key != key);
        }
    }
}

/// The cached App Store row's `replace_admin`.
fn replace_access_of_report() -> Option<AdminAccess> {
    REPORT
        .lock()
        .unwrap()
        .as_ref()?
        .sources
        .iter()
        .find(|s| s.id == MAS)?
        .replace_admin
}

fn bundle_matches(app: &superseded::Installed) -> bool {
    app.path
        .as_deref()
        .and_then(|path| superseded::read_bundle(Path::new(path)))
        .is_some_and(|bundle| {
            Some(&bundle.bundle_id) == app.bundle_id.as_ref() && bundle.version == app.version
        })
}

/// Second stage of the approved job. Never put an unconditional uninstall in
/// the shell command. Check both bundles after the queue and install wait.
fn remove_confirmed(entry: &Superseded) -> Result<Option<i32>, String> {
    let mas = crate::sudoers::MAS_COPY;
    let (list, _) = run_check(Path::new(mas), &["list", "--json"], CHECK_TIMEOUT)?;
    let installed = superseded::parse_mas_list(&list);
    let mut runner = RUNNER.lock().unwrap();
    let Some((run, pid)) = runner.current.as_mut().filter(|(run, _)| {
        !run.cancelled
            && run.source == superseded::SOURCE_ID
            && run.item.as_ref() == Some(&entry.key)
    }) else {
        return Err("replacement cancelled".into());
    };
    let old = superseded::confirmed_old_id(entry, &installed, bundle_matches, |app| {
        app.path
            .as_deref()
            .is_none_or(|path| crate::app_bundles::is_running(None, path))
    })
    .ok_or("apps changed or running, refresh before trying again")?;
    let mut child = Command::new("/usr/bin/sudo")
        .args(["-n", mas, "uninstall", &old.to_string()])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .process_group(0)
        .spawn()
        .map_err(|e| format!("uninstall: {e}"))?;
    let child_id = child.id();
    *pid = Some(child_id);
    let started_at = run.started_at;
    runner.push_tail(format!("removing {} {}", entry.name, entry.old_version));
    drop(runner);
    std::thread::spawn(move || watchdog(child_id, started_at));
    let out = tail_lines(child.stdout.take(), superseded::SOURCE_ID.into());
    let err = tail_lines(child.stderr.take(), superseded::SOURCE_ID.into());
    let status = child.wait().map_err(|e| format!("uninstall: {e}"))?;
    let _ = out.join();
    let _ = err.join();
    Ok(status.code())
}

/// The sheet's line for a superseded row.
fn supersede_reason(entry: &Superseded) -> String {
    match entry.action {
        Action::Switch => format!(
            "replace {} {} with {} {}",
            entry.name, entry.old_version, entry.new_name, entry.new_version
        ),
        _ => format!(
            "remove {} {}, which {} {} replaces",
            entry.name, entry.old_version, entry.new_name, entry.new_version
        ),
    }
}

/// The panel's `{"supersede":"<key>"}`: act on one superseded row of the
/// last report. Never part of an upgrade, never more than the one row.
///
/// First the old app is looked for among the running apps, now, not as of
/// the last check: if it is running the row says so and nothing else
/// happens (the user quits it; scuttler never does). Then, for an App Store
/// app, with the widened rule in place: the approval sheet, and on yes one
/// job in the runner, `superseded::switch_command` (install the new id,
/// look for it, only then uninstall the old one). Without the widened rule
/// nothing runs; the row asks for admin (`admin_rule` with
/// `Then::Supersede`). For a beta Xcode: a move to the Trash, no root and
/// no sheet. Err for a key the last report does not hold.
pub fn supersede(key: &str) -> Result<(), String> {
    let entry = superseded_entry(key).ok_or_else(|| format!("unknown superseded app: {key}"))?;
    TRASH_ERRORS.lock().unwrap().remove(key);
    let running = is_running(&entry);
    set_superseded(key, |e| {
        e.running = running;
        e.error = None;
    });
    if running {
        crate::logbook::breadcrumb(
            "updates",
            &format!("{key} is running: nothing removed until it is quit"),
        );
        return Ok(());
    }
    if entry.action == Action::Trash {
        trash_superseded(entry);
        return Ok(());
    }
    if replace_access_of_report() != Some(AdminAccess::Ready) {
        crate::logbook::breadcrumb(
            "updates",
            &format!(
                "skipped {key}: the sudoers rule does not allow replacing apps (allow admin on the row)"
            ),
        );
        return Ok(());
    }
    let command = superseded::switch_command(crate::sudoers::MAS_COPY, &entry)
        .ok_or_else(|| format!("{key} has no App Store id the rule can name"))?;
    // A new click retires the last refusal's line.
    {
        let mut approval = APPROVAL.lock().unwrap();
        if matches!(approval.as_ref(), Some(a) if a.state == ApprovalState::Declined) {
            *approval = None;
        }
    }
    let reason = supersede_reason(&entry);
    request_approval(
        vec![UpgradeJob {
            replacement: Some(entry.clone()),
            source: superseded::SOURCE_ID.to_owned(),
            item: Some(entry.key.clone()),
            command,
        }],
        reason,
    );
    Ok(())
}

/// Move a superseded beta Xcode to the Trash on a worker thread. The bundle
/// is read again first: only an `Xcode…beta….app` in /Applications that is
/// still older than the App Store's Xcode goes. A failure stays on the row.
fn trash_superseded(entry: Superseded) {
    if TRASHING.swap(true, Ordering::SeqCst) {
        return;
    }
    std::thread::spawn(move || {
        let mut installed = locate("mas")
            .and_then(|bin| run_check(&bin, &["list", "--json"], CHECK_TIMEOUT).ok())
            .map(|(stdout, _)| superseded::parse_mas_list(&stdout))
            .unwrap_or_default();
        installed.retain(bundle_matches);
        let betas: Vec<superseded::Bundle> = superseded::beta_xcodes(Path::new("/Applications"))
            .into_iter()
            .filter(|b| Some(b.path.as_str()) == entry.path.as_deref())
            .collect();
        let still = superseded::detect(&installed, &superseded::StoreCache::default(), &betas)
            .into_iter()
            .find(|s| {
                s.action == Action::Trash && s.old_version == entry.old_version && !is_running(s)
            })
            .and_then(|s| s.path);
        let result = match still {
            Some(path) => crate::app_bundles::trash(&path).map(|()| path),
            None => Err("it is no longer an older beta".to_string()),
        };
        match result {
            Ok(path) => {
                crate::logbook::breadcrumb("updates", &format!("moved {path} to the Trash"));
                drop_superseded(&entry.key);
                kick(true);
            }
            Err(why) => {
                crate::logbook::breadcrumb(
                    "updates",
                    &format!("could not move {} to the Trash: {why}", entry.key),
                );
                let why = format!("could not move it to the Trash: {why}");
                TRASH_ERRORS
                    .lock()
                    .unwrap()
                    .insert(entry.key.clone(), why.clone());
                set_superseded(&entry.key, |e| e.error = Some(why));
            }
        }
        TRASHING.store(false, Ordering::SeqCst);
    });
}

// ---- Homebrew's renamed formulae -------------------------------------------
//
// `brew outdated` exits 1 and checks nothing while a renamed formula is still
// installed under its old name: "Error: cloudflare-wrangler was renamed to
// wrangler and needs to be migrated by running: brew migrate
// cloudflare-wrangler" (2026-11-28). The panel offers that command as a row.

/// A Homebrew formula or cask name: letters, digits and `@._+-`.
fn formula_name(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 100
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || "@._+-".contains(c))
}

/// Every "X was renamed to Y and needs to be migrated" in brew's stderr.
fn parse_migrations(stderr: &str) -> Vec<Migration> {
    stderr
        .lines()
        .filter_map(|line| {
            let rest = line.trim().strip_prefix("Error: ")?;
            let (from, rest) = rest.split_once(" was renamed to ")?;
            let (to, _) = rest.split_once(" and needs to be migrated")?;
            (formula_name(from) && formula_name(to)).then(|| Migration {
                from: from.to_owned(),
                to: to.to_owned(),
            })
        })
        .collect()
}

/// The panel's `{"migrate":"<from>"}`: `brew migrate <from>` as a Homebrew
/// job (streamed, logged, then a fresh check), only for a name the last check
/// reported. Refused while an upgrade runs.
pub fn migrate(name: &str) -> Result<(), String> {
    if !formula_name(name) {
        return Err(format!("not a formula name: {name}"));
    }
    let asked = REPORT
        .lock()
        .unwrap()
        .as_ref()
        .and_then(|r| r.sources.iter().find(|s| s.id == BREW))
        .is_some_and(|s| s.migrations.iter().any(|m| m.from == name));
    if !asked {
        return Err(format!("Homebrew did not ask to migrate {name}"));
    }
    let mut runner = RUNNER.lock().unwrap();
    if runner.running() {
        return Err("an upgrade is running".to_string());
    }
    runner.enqueue(vec![UpgradeJob {
        replacement: None,
        source: BREW.to_owned(),
        item: Some(name.to_owned()),
        command: format!("brew migrate {name}"),
    }]);
    crate::logbook::breadcrumb("updates", &format!("queued brew migrate {name}"));
    pump(&mut runner);
    Ok(())
}

// ---- Homebrew's half-upgraded formulae (brewlinks.rs) --------------------

/// The Homebrew source id: the one source with link state to look after.
const BREW: &str = "brew";
/// `brew --prefix` is bash, not Ruby: it answers in milliseconds.
const PREFIX_TIMEOUT: Duration = Duration::from_secs(10);
/// The prefix of the brew at a path, asked once per brew binary.
static BREW_PREFIX: Mutex<Option<(PathBuf, PathBuf)>> = Mutex::new(None);

/// Homebrew's prefix, from `brew --prefix` (never assumed: Intel Macs and
/// custom installs differ). None when brew is absent or does not answer with
/// a directory that holds a Cellar.
fn brew_prefix() -> Option<PathBuf> {
    let bin = locate(BREW)?;
    if let Some((cached_bin, prefix)) = BREW_PREFIX.lock().unwrap().as_ref() {
        if *cached_bin == bin {
            return Some(prefix.clone());
        }
    }
    let (stdout, _) = run_check(&bin, &["--prefix"], PREFIX_TIMEOUT).ok()?;
    let prefix = PathBuf::from(stdout.trim());
    if !prefix.is_absolute() || !prefix.join("Cellar").is_dir() {
        return None;
    }
    *BREW_PREFIX.lock().unwrap() = Some((bin, prefix.clone()));
    Some(prefix)
}

/// Every half-upgraded formula right now; empty when brew is absent. A few
/// hundred `readlink`s, so it rides on every brew check and before every
/// brew upgrade.
fn brew_broken() -> Vec<crate::brewlinks::BrokenFormula> {
    brew_prefix()
        .map(|prefix| crate::brewlinks::scan(&prefix))
        .unwrap_or_default()
}

/// Put a fresh scan on the cached Homebrew row, so the panel shows it now
/// rather than at the next check.
fn set_broken(broken: Vec<crate::brewlinks::BrokenFormula>) {
    if let Some(report) = REPORT.lock().unwrap().as_mut() {
        if let Some(row) = report.sources.iter_mut().find(|s| s.id == BREW) {
            row.broken = broken;
        }
    }
}

/// Remove the dangling links of one class (`repairable` or `stale`), on the
/// user's Enter: only the symlinks a fresh scan finds, never a keg, each one
/// written to the log. Refused while an upgrade runs: brew may be writing
/// those very links.
pub fn repair_links(class: &str) -> Result<(), String> {
    let class = crate::brewlinks::Class::parse(class)
        .ok_or_else(|| format!("unknown link class: {class}"))?;
    if RUNNER.lock().unwrap().running() {
        return Err("an upgrade is running".to_string());
    }
    let prefix = brew_prefix().ok_or("Homebrew's prefix was not found")?;
    let removed = crate::brewlinks::repair(&prefix, class)?;
    for link in &removed {
        crate::logbook::breadcrumb("updates", &format!("removed dangling brew link {link}"));
    }
    set_broken(crate::brewlinks::scan(&prefix));
    kick(true);
    Ok(())
}

/// Whether a finished run died on a dangling link: brew's own words for it,
/// anywhere in the tail of a run that failed.
fn link_failure(run: &UpgradeRun) -> bool {
    run.source == BREW
        && !run.cancelled
        && run.exit_code != Some(0)
        && run
            .tail
            .iter()
            .any(|line| crate::brewlinks::missing_keg_in(line).is_some())
}

/// The mas on this Mac, the source of the root-owned copy the rule names and
/// the panel runs (`sudoers.rs`).
pub fn locate_mas() -> Option<PathBuf> {
    locate("mas")
}

/// The updates panel's `{"sudoers":"on"|"off"}`: the admin dialog on a
/// worker thread, the rule written or removed, the report refreshed. A
/// refusal shows in the approval block like a declined sheet, with its own
/// words; while the dialog is up the block says what it is waiting for.
/// `then` is what the click was for (an "allow" on an upgrade row, or on a
/// superseded row whose rule predates 2026-12-03): once the rule is in, it
/// is queued as if pressed again, so the click ends in the approval sheet
/// and the run, not a row that merely changed its button.
pub fn admin_rule(on: bool, then: Option<Then>) -> Result<(), String> {
    let base = crate::setup::remembered_base().ok_or("setup cli not bundled")?;
    let sources: Vec<String> = SOURCES
        .iter()
        .filter(|d| d.root)
        .map(|d| d.id.to_string())
        .collect();
    {
        let mut approval = APPROVAL.lock().unwrap();
        if matches!(approval.as_ref(), Some(a) if a.state == ApprovalState::Pending) {
            return Err("already waiting on an approval".into());
        }
        *approval = Some(Approval {
            state: ApprovalState::Pending,
            sources: sources.clone(),
            detail: ADMIN_DIALOG_WAIT.into(),
            at: now_secs(),
        });
    }
    std::thread::spawn(move || {
        let verdict = crate::sudoers::set(&base, on);
        let mut approval = APPROVAL.lock().unwrap();
        match verdict {
            Ok(out) if out.ok => {
                crate::logbook::breadcrumb(
                    "updates",
                    &format!("admin rule {}", if on { "installed" } else { "removed" }),
                );
                *approval = None;
                drop(approval);
                // The refresh `sudoers::set` kicked runs on its own thread;
                // `upgrade` reads the cached row's access, so settle it now.
                recheck_admin();
                let after = match then.filter(|_| on) {
                    Some(Then::Upgrade(source, item)) => upgrade(&source, item.as_deref()),
                    Some(Then::Supersede(key)) => supersede(&key),
                    None => Ok(()),
                };
                if let Err(why) = after {
                    crate::logbook::breadcrumb("updates", &format!("after admin rule: {why}"));
                }
            }
            Ok(out) => {
                let why =
                    last_nonempty_line(&out.output).unwrap_or_else(|| "rule not written".into());
                crate::logbook::breadcrumb("updates", &format!("admin rule: {why}"));
                *approval = Some(Approval {
                    state: ApprovalState::Declined,
                    sources,
                    detail: format!("admin rule not written: {why}"),
                    at: now_secs(),
                });
            }
            Err(declined) => {
                crate::logbook::breadcrumb("updates", &format!("admin rule: {declined}"));
                *approval = Some(Approval {
                    state: ApprovalState::Declined,
                    sources,
                    detail: format!("admin rule not written: {declined}"),
                    at: now_secs(),
                });
            }
        }
    });
    Ok(())
}

/// What an "allow" click was for: run once the rule is written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Then {
    /// A source, or one package of it.
    Upgrade(String, Option<String>),
    /// A superseded row, by key.
    Supersede(String),
}

/// The approval block's words while the admin dialog is up (the sheet's
/// pending line has none; the model reads this one).
pub const ADMIN_DIALOG_WAIT: &str = "type your Mac password in the dialog";

/// Find `bin` on PATH or under Homebrew (deps.rs, shared with the desktop
/// deps rows), plus the homes deps.rs doesn't check (`extra_dirs`).
fn locate(bin: &str) -> Option<PathBuf> {
    if let Some(p) = crate::deps::locate(bin) {
        return Some(p);
    }
    extra_dirs()
        .into_iter()
        .map(|d| d.join(bin))
        .find(|p| crate::deps::is_executable(p))
}

/// Tool homes an accessory app's bare PATH doesn't carry: `~/.local/bin`
/// (pnpm's own installer) and mise's shim dir. Homebrew's bin dirs are
/// deps.rs's business (`deps::locate`) and `check_path` adds them too.
fn extra_dirs() -> Vec<PathBuf> {
    let Some(home) = dirs::home_dir() else {
        return Vec::new();
    };
    vec![
        home.join(".local/bin"),
        home.join(".local/share/mise/shims"),
    ]
}

/// Where pnpm keeps its globals: `$PNPM_HOME` when the app inherited one,
/// else the first of pnpm's own conventions that exists on disk —
/// `$XDG_DATA_HOME/pnpm`, `~/.local/share/pnpm`, `~/Library/pnpm` (its
/// macOS default). pnpm's global store is purely env-driven: without
/// `PNPM_HOME` it silently reads an empty default store and reports `{}`,
/// and it refuses to run global commands unless `$PNPM_HOME/bin` is on PATH.
fn pnpm_home() -> Option<PathBuf> {
    if let Some(home) = std::env::var_os("PNPM_HOME") {
        return Some(PathBuf::from(home));
    }
    let home = dirs::home_dir()?;
    let xdg = std::env::var_os("XDG_DATA_HOME").map(PathBuf::from);
    [
        xdg.map(|d| d.join("pnpm")),
        Some(home.join(".local/share/pnpm")),
        Some(home.join("Library/pnpm")),
    ]
    .into_iter()
    .flatten()
    .find(|d| d.is_dir())
}

/// The environment a check (or a panel upgrade) runs with: `check_path` plus
/// `PNPM_HOME` when one can be found.
fn check_env(bin: &Path) -> Vec<(&'static str, std::ffi::OsString)> {
    let mut env = vec![("PATH", check_path(bin))];
    if let Some(pnpm) = pnpm_home() {
        env.push(("PNPM_HOME", pnpm.into_os_string()));
    }
    env
}

/// The PATH a check runs with: the app's own PATH first, then Homebrew,
/// `extra_dirs` and pnpm's bin dir. Launched by its LaunchAgent the app
/// inherits the bare macOS PATH, and pnpm/npm are `#!/usr/bin/env node`
/// scripts — `locate` finds the script but `env` then can't find `node`
/// (JOURNAL 2026-09-10). The located binary's own dir goes in too so a
/// script finds its siblings.
fn check_path(bin: &Path) -> std::ffi::OsString {
    let mut paths: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).collect())
        .unwrap_or_default();
    if let Some(dir) = bin.parent() {
        paths.push(dir.to_path_buf());
    }
    paths.extend(crate::deps::BREW_BINS.iter().map(PathBuf::from));
    paths.extend(extra_dirs());
    if let Some(pnpm) = pnpm_home() {
        paths.push(pnpm.join("bin"));
    }
    std::env::join_paths(paths).unwrap_or_default()
}

// ---- running the check command ------------------------------------------

fn run_check(bin: &Path, args: &[&str], timeout: Duration) -> Result<(String, String), String> {
    run_check_with_status(bin, args, false, timeout)
}

/// pnpm alone returns 1 for outdated packages. Every other failure must be
/// visible, even when stdout would parse as an empty list.
fn run_check_with_status(
    bin: &Path,
    args: &[&str],
    allow_outdated: bool,
    timeout: Duration,
) -> Result<(String, String), String> {
    let generation = GENERATION.load(Ordering::SeqCst);
    let mut child = Command::new(bin)
        .args(args)
        .envs(check_env(bin))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .process_group(0)
        .spawn()
        .map_err(|e| format!("spawn failed: {e}"))?;
    let out = drain(child.stdout.take());
    let err = drain(child.stderr.take());
    let started = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait().map_err(|e| format!("wait failed: {e}"))? {
            if out.is_finished() && err.is_finished() {
                break status;
            }
        }
        let cancelled = GENERATION.load(Ordering::SeqCst) != generation;
        if cancelled || started.elapsed() >= timeout {
            kill_group(child.id(), "-KILL");
            let _ = child.kill();
            let _ = child.wait();
            if cancelled {
                return Err("updates disabled".into());
            }
            // A detached grandchild can retain a pipe. Never join after timeout.
            return Err(format!("timed out after {}s", timeout.as_secs()));
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    let collect = |reader: std::thread::JoinHandle<Result<String, String>>| {
        reader
            .join()
            .map_err(|_| "check reader failed".to_string())?
    };
    let stdout = collect(out)?;
    let stderr = collect(err)?;
    let outdated = allow_outdated && status.code() == Some(1) && !stdout.trim().is_empty();
    if !(status.success() || outdated) {
        return Err(error_line(&stderr).unwrap_or_else(|| format!("check failed: {status}")));
    }
    Ok((stdout, stderr))
}

fn drain<R: Read + Send + 'static>(
    pipe: Option<R>,
) -> std::thread::JoinHandle<Result<String, String>> {
    std::thread::spawn(move || {
        const MAX_BYTES: u64 = 16 * 1024 * 1024;
        let mut out = String::new();
        let mut pipe = pipe.ok_or("missing check output")?;
        pipe.by_ref()
            .take(MAX_BYTES + 1)
            .read_to_string(&mut out)
            .map_err(|e| e.to_string())?;
        if out.len() as u64 > MAX_BYTES {
            let _ = std::io::copy(&mut pipe, &mut std::io::sink());
            return Err("check output exceeded 16 MB".into());
        }
        Ok(out)
    })
}

/// The line of a failed check's stderr that says what went wrong. Most tools
/// end on it, so that is the last line. mise opens with it and ends on a hint
/// (`mise ERROR Run with --verbose …`), and a tool behind a mise shim fails
/// in mise's voice, so mise's first `ERROR` line wins when there is one.
fn error_line(stderr: &str) -> Option<String> {
    const MISE: &str = "mise ERROR ";
    stderr
        .lines()
        .find_map(|l| l.trim().strip_prefix(MISE))
        .map(|l| l.trim().to_owned())
        .filter(|l| !l.is_empty())
        .or_else(|| last_nonempty_line(stderr))
}

fn last_nonempty_line(s: &str) -> Option<String> {
    s.lines()
        .rev()
        .find(|l| !l.trim().is_empty())
        .map(|l| l.trim().to_owned())
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

// ---- parsers -------------------------------------------------------------
//
// Pure functions of stdout so they're testable against captured output
// without spawning anything.

/// A package name as a `/bin/sh` word: bare when it is the plain shape every
/// package manager hands out (`gcc`, `beeper/tap/cli`, `npm:@openai/codex`,
/// `409183694`), single-quoted otherwise — the per-item commands are shown
/// to the user, so the common case stays readable.
fn sh_word(name: &str) -> String {
    let plain = !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "@/:._+-".contains(c));
    if plain {
        name.to_owned()
    } else {
        format!("'{}'", name.replace('\'', "'\\''"))
    }
}

/// `brew outdated --json=v2`: `formulae[]` + `casks[]`, each with `name`,
/// `installed_versions[0]`, `current_version`; pinned entries are skipped —
/// the user asked brew not to touch them.
fn parse_brew(stdout: &str) -> Result<Vec<UpdateItem>, String> {
    let v: serde_json::Value = serde_json::from_str(stdout).map_err(|e| e.to_string())?;
    let mut items = Vec::new();
    for (key, kind) in [("formulae", "formula"), ("casks", "cask")] {
        let entries = v
            .get(key)
            .and_then(|a| a.as_array())
            .map(|a| a.as_slice())
            .unwrap_or_default();
        for entry in entries {
            if entry.get("pinned").and_then(|p| p.as_bool()) == Some(true) {
                continue;
            }
            let name = entry
                .get("name")
                .and_then(|n| n.as_str())
                .unwrap_or_default();
            if name.is_empty() {
                continue;
            }
            let installed = entry
                .get("installed_versions")
                .and_then(|v| v.as_array())
                .and_then(|a| a.first())
                .and_then(|v| v.as_str())
                .unwrap_or_default();
            let available = entry
                .get("current_version")
                .and_then(|v| v.as_str())
                .unwrap_or_default();
            let upgrade_command = if kind == "cask" {
                format!("brew upgrade --cask {}", sh_word(name))
            } else {
                format!("brew upgrade {}", sh_word(name))
            };
            items.push(UpdateItem {
                name: name.to_owned(),
                installed: installed.to_owned(),
                available: available.to_owned(),
                kind: Some(kind.to_owned()),
                upgrade_command,
                dismissed_until: 0,
            });
        }
    }
    Ok(items)
}

/// `mas outdated`: one line per app, `<id> <Name> (<installed> -> <available>)`;
/// no output = nothing outdated. Names may contain spaces (and even "->"-like
/// dashes), so the id is taken as the first token and the version pair from
/// the last parenthesised group.
fn parse_mas(stdout: &str) -> Result<Vec<UpdateItem>, String> {
    let mut items = Vec::new();
    for line in stdout.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let bad = || format!("unparseable mas line: {line}");
        let (id, rest) = line.split_once(' ').ok_or_else(bad)?;
        if !is_mas_id(id) {
            return Err(bad());
        }
        let open = rest.rfind('(').ok_or_else(bad)?;
        let name = rest[..open].trim();
        let inner = rest[open + 1..].trim_end_matches(')').trim();
        let (installed, available) = inner.split_once("->").ok_or_else(bad)?;
        if name.is_empty() {
            return Err(bad());
        }
        items.push(UpdateItem {
            name: name.to_owned(),
            installed: installed.trim().to_owned(),
            available: available.trim().to_owned(),
            kind: None,
            upgrade_command: format!("mas upgrade {id}"),
            dismissed_until: 0,
        });
    }
    Ok(items)
}

/// `pnpm outdated -g --json`: stdout may open with a `[WARN] …` line before
/// the JSON object (observed on this machine, 2026-09-04) — parse from the
/// first `{`. The upgrade carries `--latest` because `pnpm update -g` alone
/// honours the range in the global manifest, and a 0.x caret (`^0.163.0`)
/// never reaches the `latest` the row shows (JOURNAL 2026-11-08).
fn parse_pnpm(stdout: &str) -> Result<Vec<UpdateItem>, String> {
    let json = stdout
        .find('{')
        .map(|i| &stdout[i..])
        .ok_or("no JSON object in pnpm output")?;
    parse_keyed_versions(json, "pnpm update -g --latest")
}

/// pnpm's shape: `{ "<name>": { "current": …, "latest": … } }`.
fn parse_keyed_versions(json: &str, upgrade: &str) -> Result<Vec<UpdateItem>, String> {
    let v: serde_json::Value = serde_json::from_str(json).map_err(|e| e.to_string())?;
    let obj = v.as_object().ok_or("expected a JSON object")?;
    let mut items: Vec<UpdateItem> = obj
        .iter()
        .map(|(name, entry)| UpdateItem {
            name: name.clone(),
            installed: entry
                .get("current")
                .and_then(|s| s.as_str())
                .unwrap_or_default()
                .to_owned(),
            available: entry
                .get("latest")
                .and_then(|s| s.as_str())
                .unwrap_or_default()
                .to_owned(),
            kind: None,
            upgrade_command: format!("{upgrade} {}", sh_word(name)),
            dismissed_until: 0,
        })
        .collect();
    items.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(items)
}

/// `mise outdated --json`: `{ "<tool>": { "name", "current", "latest", … } }`
/// over every tool mise manages, not only outdated ones — so, unlike
/// pnpm, an entry only counts when `current` differs from `latest`.
fn parse_mise(stdout: &str) -> Result<Vec<UpdateItem>, String> {
    let v: serde_json::Value = serde_json::from_str(stdout).map_err(|e| e.to_string())?;
    let obj = v.as_object().ok_or("expected a JSON object")?;
    let mut items: Vec<UpdateItem> = obj
        .iter()
        .filter_map(|(key, entry)| {
            let name = entry
                .get("name")
                .and_then(|s| s.as_str())
                .unwrap_or(key)
                .to_owned();
            let installed = entry.get("current").and_then(|s| s.as_str())?.to_owned();
            let available = entry.get("latest").and_then(|s| s.as_str())?.to_owned();
            if installed == available {
                return None;
            }
            Some(UpdateItem {
                upgrade_command: format!("mise upgrade {}", sh_word(key)),
                name,
                installed,
                available,
                kind: None,
                dismissed_until: 0,
            })
        })
        .collect();
    items.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(items)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_script_at_the_root_path_is_not_the_real_binary() {
        // mas 7 ships a zsh wrapper; a copy of it cannot run under sudo's
        // reset environment (exit 127), so the rule must be offered again.
        assert!(is_script(b"#!/bin/zsh -Ndefgku\n# Copyright"));
        assert!(
            !is_script(&[0xcf, 0xfa, 0xed, 0xfe, 0x0c, 0x00]),
            "Mach-O 64"
        );
        assert!(!is_script(&[0xca, 0xfe, 0xba, 0xbe]), "universal");
        assert!(!is_script(b""));
    }

    #[test]
    fn admin_access_refuses_a_ruled_script() {
        let dir = std::env::temp_dir().join(format!("scuttler-mas-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let script = dir.join("mas");
        std::fs::write(&script, "#!/bin/zsh\nexec mas \"$@\"\n").unwrap();
        let rule = format!("u ALL=(root) NOPASSWD: {} upgrade\n", script.display());
        assert_eq!(access_from(&script, Some(&rule)), AdminAccess::NeedsRule);
        std::fs::write(&script, [0xcf, 0xfa, 0xed, 0xfe]).unwrap();
        assert_eq!(access_from(&script, Some(&rule)), AdminAccess::Ready);
        assert_eq!(
            access_from(&script, None),
            AdminAccess::NeedsRule,
            "no rule file"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    // ---- superseded apps -------------------------------------------------

    /// The rule as written today and as written before 2026-12-03, both
    /// naming a real file standing in for the root-owned mas.
    fn rules_for(bin: &Path) -> (String, String) {
        let new = crate::sudoers::rule_text("u", true)
            .replace(crate::sudoers::MAS_COPY, &bin.display().to_string());
        let old: String = new
            .lines()
            .filter(|l| !l.starts_with("Cmnd_Alias SCUTTLER_REPLACE"))
            .map(|l| format!("{}\n", l.trim_end_matches(", SCUTTLER_REPLACE")))
            .collect();
        (new, old)
    }

    #[test]
    fn a_rule_from_before_the_widening_upgrades_but_does_not_replace() {
        let dir = std::env::temp_dir().join(format!("scuttler-widen-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let bin = dir.join("mas");
        std::fs::write(&bin, [0xcf, 0xfa, 0xed, 0xfe]).unwrap();
        let (new, old) = rules_for(&bin);
        assert!(old.contains("SCUTTLER_UPDATES") && !old.contains("SCUTTLER_REPLACE"));
        // Upgrades are untouched by the widening: ready under either rule.
        assert_eq!(access_from(&bin, Some(&old)), AdminAccess::Ready);
        assert_eq!(access_from(&bin, Some(&new)), AdminAccess::Ready);
        // Replacing needs the new rule: the old one asks for admin once more.
        assert_eq!(
            replace_access_from(&bin, Some(&old)),
            AdminAccess::NeedsRule
        );
        assert_eq!(replace_access_from(&bin, Some(&new)), AdminAccess::Ready);
        assert_eq!(replace_access_from(&bin, None), AdminAccess::NeedsRule);
        // Two of the three verbs, or the verbs in a comment, are not it.
        let partial = new.replace(" get [0-9]", " got [0-9]");
        assert_eq!(
            replace_access_from(&bin, Some(&partial)),
            AdminAccess::NeedsRule
        );
        let commented = format!(
            "{old}# {b} install [0-9], {b} get [0-9], {b} uninstall [0-9]\n",
            b = bin.display()
        );
        assert_eq!(
            replace_access_from(&bin, Some(&commented)),
            AdminAccess::NeedsRule
        );
        // A script at the path is not the binary, whatever the rule says.
        std::fs::write(&bin, "#!/bin/zsh\n").unwrap();
        assert_eq!(
            replace_access_from(&bin, Some(&new)),
            AdminAccess::NeedsRule
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn superseded_pages(action: Action) -> Superseded {
        Superseded {
            key: "Pages 14.5".into(),
            name: "Pages".into(),
            old_id: Some(409201541),
            old_version: "14.5".into(),
            new_name: "Pages".into(),
            new_id: Some(361309726),
            new_version: "16.0".into(),
            action,
            paid: false,
            path: None,
            bundle_id: None,
            running: false,
            command: "sudo mas uninstall 409201541".into(),
            error: None,
        }
    }

    #[test]
    fn superseded_apps_are_never_part_of_an_upgrade() {
        let _guard = RUNNER_TEST_LOCK.lock().unwrap();
        let saved = REPORT.lock().unwrap().take();
        *REPORT.lock().unwrap() = Some(UpdatesReport {
            sources: vec![UpdateSource {
                id: MAS.into(),
                upgrade_command: "mas upgrade".into(),
                items: vec![UpdateItem {
                    name: "Kindle".into(),
                    upgrade_command: "mas upgrade 302584613".into(),
                    ..Default::default()
                }],
                superseded: vec![superseded_pages(Action::Remove)],
                admin: Some(AdminAccess::Ready),
                replace_admin: Some(AdminAccess::Ready),
                ..Default::default()
            }],
            ..Default::default()
        });
        // The App Store's own "upgrade all": the pending update, nothing else.
        let jobs = jobs_for(MAS, None).unwrap();
        assert_eq!(jobs.len(), 1);
        assert_eq!(jobs[0].command, "mas upgrade 302584613");
        // "Upgrade everything" walks the package managers; the superseded
        // source is not one, and no job of any source uninstalls anything.
        assert!(SOURCES.iter().all(|d| d.id != superseded::SOURCE_ID));
        let all = jobs_for("all", None).unwrap_or_default();
        assert!(all
            .iter()
            .all(|j| j.source != superseded::SOURCE_ID && !j.command.contains("uninstall")));
        // A superseded key is not a package of the App Store source either.
        assert!(jobs_for(MAS, Some("Pages 14.5")).is_err());
        // The count line the bar logs is the updates alone.
        assert_eq!(
            summary(REPORT.lock().unwrap().as_ref().unwrap()),
            "refreshed: mas 1"
        );
        *REPORT.lock().unwrap() = saved;
    }

    #[test]
    fn supersede_refuses_an_unknown_row_and_runs_nothing_without_the_widened_rule() {
        let _guard = RUNNER_TEST_LOCK.lock().unwrap();
        reset_runner();
        let saved = REPORT.lock().unwrap().take();
        assert!(supersede("Pages 14.5").is_err(), "no report");
        *REPORT.lock().unwrap() = Some(UpdatesReport {
            sources: vec![UpdateSource {
                id: MAS.into(),
                superseded: vec![superseded_pages(Action::Remove)],
                admin: Some(AdminAccess::Ready),
                // The rule on this Mac predates the widening.
                replace_admin: Some(AdminAccess::NeedsRule),
                ..Default::default()
            }],
            ..Default::default()
        });
        assert!(supersede("Keynote 14.5").is_err(), "not in the report");
        // Known row, old rule: accepted, and nothing is queued or asked.
        assert_eq!(supersede("Pages 14.5"), Ok(()));
        let runner = RUNNER.lock().unwrap();
        assert!(runner.queue.is_empty() && runner.current.is_none());
        drop(runner);
        assert_eq!(*APPROVAL.lock().unwrap(), None);
        *REPORT.lock().unwrap() = saved;
    }

    #[test]
    fn a_finished_switch_drops_its_row_and_only_its_row() {
        let _guard = RUNNER_TEST_LOCK.lock().unwrap();
        let saved = REPORT.lock().unwrap().take();
        let mut numbers = superseded_pages(Action::Remove);
        numbers.key = "Numbers 14.5".into();
        *REPORT.lock().unwrap() = Some(UpdatesReport {
            sources: vec![UpdateSource {
                id: MAS.into(),
                items: vec![UpdateItem {
                    name: "Pages 14.5".into(),
                    ..Default::default()
                }],
                superseded: vec![superseded_pages(Action::Remove), numbers],
                ..Default::default()
            }],
            ..Default::default()
        });
        set_superseded("Pages 14.5", |e| e.running = true);
        assert!(superseded_entry("Pages 14.5").unwrap().running);
        drop_superseded("Pages 14.5");
        assert_eq!(superseded_entry("Pages 14.5"), None);
        assert!(superseded_entry("Numbers 14.5").is_some());
        // An update that happens to share the text is not touched.
        let report = REPORT.lock().unwrap();
        assert_eq!(report.as_ref().unwrap().sources[0].items.len(), 1);
        drop(report);
        *REPORT.lock().unwrap() = saved;
    }

    #[test]
    fn a_switch_gets_the_long_stall_and_its_sheet_names_what_it_does() {
        assert_eq!(stall_for(superseded::SOURCE_ID), ROOT_UPGRADE_STALL);
        assert_eq!(
            supersede_reason(&superseded_pages(Action::Switch)),
            "replace Pages 14.5 with Pages 16.0"
        );
        assert_eq!(
            supersede_reason(&superseded_pages(Action::Remove)),
            "remove Pages 14.5, which Pages 16.0 replaces"
        );
    }

    #[test]
    fn superseded_rows_ride_the_app_store_row_and_stay_off_the_wire_when_none() {
        let mut row = UpdateSource {
            id: MAS.into(),
            ..Default::default()
        };
        let json = serde_json::to_string(&row).unwrap();
        assert!(!json.contains("superseded") && !json.contains("replaceAdmin"));
        row.superseded = vec![superseded_pages(Action::Remove)];
        row.superseded_error = Some("App Store lookup failed: HTTP 503".into());
        row.replace_admin = Some(AdminAccess::NeedsRule);
        let v = serde_json::to_value(&row).unwrap();
        assert_eq!(v["superseded"][0]["key"], "Pages 14.5");
        assert_eq!(v["superseded"][0]["oldId"], 409201541u64);
        assert_eq!(v["superseded"][0]["newVersion"], "16.0");
        assert_eq!(v["superseded"][0]["action"], "remove");
        assert_eq!(v["superseded"][0]["running"], false);
        assert!(v["superseded"][0].get("error").is_none());
        assert_eq!(v["supersededError"], "App Store lookup failed: HTTP 503");
        assert_eq!(v["replaceAdmin"], "needsRule");
    }

    #[test]
    fn a_renamed_formula_is_read_from_brews_error() {
        let stderr = "==> Downloading Homebrew API data\n\
            Error: cloudflare-wrangler was renamed to wrangler and needs to be migrated by running:\n  \
            brew migrate cloudflare-wrangler\n";
        assert_eq!(
            parse_migrations(stderr),
            vec![Migration {
                from: "cloudflare-wrangler".into(),
                to: "wrangler".into()
            }]
        );
        assert!(parse_migrations("Error: something else broke\n").is_empty());
        assert!(
            parse_migrations(
                "Error: a; rm -rf / was renamed to b and needs to be migrated by running:"
            )
            .is_empty(),
            "a name that is not a formula name is ignored"
        );
        let two = "Error: a was renamed to b and needs to be migrated by running:\n\
            Error: python@3.12 was renamed to python3 and needs to be migrated by running:\n";
        assert_eq!(parse_migrations(two).len(), 2);
    }

    #[test]
    fn migrate_refuses_a_name_brew_did_not_ask_for() {
        assert!(migrate("not-renamed").is_err());
        assert!(migrate("bad name; rm").is_err());
    }

    /// Runner tests share the one static RUNNER; they take this in turn.
    static RUNNER_TEST_LOCK: Mutex<()> = Mutex::new(());

    // ---- root sources: the rule, the command, the split -----------------

    #[test]
    fn rule_names_the_binary_on_a_granting_line_only() {
        let bin = Path::new("/opt/homebrew/bin/mas");
        let rule = "# Lets the updates panel run /opt/homebrew/bin/mas upgrade\n\
                    Cmnd_Alias SCUTTLER_UPDATES = /opt/homebrew/bin/mas upgrade, /opt/homebrew/bin/mas upgrade *\n\
                    mitch ALL=(root) NOPASSWD: SCUTTLER_SLEEP, SCUTTLER_UPDATES\n";
        assert!(rule_names(rule, bin));
        let comment_only = "# /opt/homebrew/bin/mas upgrade would be nice\n";
        assert!(!rule_names(comment_only, bin));
        let sleep_only = "Cmnd_Alias SCUTTLER_SLEEP = /usr/bin/pmset -a disablesleep 1\n";
        assert!(!rule_names(sleep_only, bin));
        assert!(!rule_names(rule, Path::new("/usr/local/bin/mas")));
    }

    #[test]
    fn root_command_rewrites_each_segment_that_is_the_binary() {
        let mas = Path::new("/opt/homebrew/bin/mas");
        assert_eq!(
            root_command("mas upgrade 1502839586", "mas", mas).as_deref(),
            Some("/usr/bin/sudo -n /opt/homebrew/bin/mas upgrade 1502839586")
        );
        assert_eq!(
            root_command("mas upgrade 1 && mas upgrade 2", "mas", mas).as_deref(),
            Some("/usr/bin/sudo -n /opt/homebrew/bin/mas upgrade 1 && /usr/bin/sudo -n /opt/homebrew/bin/mas upgrade 2")
        );
        assert_eq!(
            root_command("mas", "mas", mas).as_deref(),
            Some("/usr/bin/sudo -n /opt/homebrew/bin/mas")
        );
        assert_eq!(
            root_command("mas upgrade", "mas", mas).as_deref(),
            Some("/usr/bin/sudo -n /opt/homebrew/bin/mas upgrade")
        );
        // A segment that is some other command is not touched (nor is `masX`).
        assert_eq!(
            root_command("brew upgrade && mastodon up", "mas", mas).as_deref(),
            Some("brew upgrade && mastodon up")
        );
    }

    #[test]
    fn root_command_refuses_anything_but_upgrade_with_numeric_ids() {
        // The sudoers rule allows `mas upgrade *`: whatever follows `upgrade`
        // runs as root, so only App Store ids get there.
        let mas = Path::new("/usr/local/libexec/scuttler/mas");
        for bad in [
            "mas upgrade --help",
            "mas upgrade -1",
            "mas upgrade 12a",
            "mas upgrade 1; rm -rf ~",
            "mas upgrade '1'",
            "mas install 1",
            "mas update 1",
            "mas upgrade 1 && mas upgrade -x",
        ] {
            assert_eq!(root_command(bad, "mas", mas), None, "{bad}");
        }
    }

    #[test]
    fn mas_ids_are_digits_only() {
        assert!(is_mas_id("409183694"));
        assert!(is_mas_id("1"));
        assert!(!is_mas_id(""));
        assert!(!is_mas_id("-1"));
        assert!(!is_mas_id("--force"));
        assert!(!is_mas_id("12a"));
        assert!(!is_mas_id("\u{ff11}\u{ff12}")); // full-width digits are not ASCII
        assert!(!is_mas_id("1 2"));
    }

    #[test]
    fn split_root_keeps_order_and_sends_mas_the_other_way() {
        let jobs = vec![
            job("brew", None),
            job("mas", Some("Hand Mirror")),
            job("pnpm", None),
        ];
        let (root, rest) = split_root(jobs);
        assert_eq!(root, vec![job("mas", Some("Hand Mirror"))]);
        assert_eq!(rest, vec![job("brew", None), job("pnpm", None)]);
        assert!(is_root("mas"));
        assert!(!is_root("brew"));
    }

    #[test]
    fn approval_reason_names_the_one_package_else_the_source() {
        assert_eq!(
            approval_reason(&[job("mas", Some("Hand Mirror"))]),
            "upgrade Hand Mirror"
        );
        assert_eq!(
            approval_reason(&[job("mas", None)]),
            "upgrade your App Store apps"
        );
        assert_eq!(
            approval_reason(&[job("mas", Some("A")), job("mas", Some("B"))]),
            "upgrade your App Store apps"
        );
    }

    #[test]
    fn stall_is_measured_from_the_last_line() {
        let limit = stall_for("brew");
        assert_eq!(limit, UPGRADE_STALL);
        assert!(!stalled(1_000, 1_000 + limit.as_secs() - 1, limit));
        assert!(stalled(1_000, 1_000 + limit.as_secs(), limit));
    }

    #[test]
    fn an_app_store_download_gets_hours_before_it_counts_as_stalled() {
        let limit = stall_for("mas");
        assert_eq!(limit, ROOT_UPGRADE_STALL);
        // Final Cut Pro, silent for 40 minutes on a slow line, is not stalled.
        assert!(!stalled(1_000, 1_000 + 40 * 60, limit));
    }

    #[test]
    fn brew_names_each_package_as_it_lands() {
        assert_eq!(
            brew_upgraded("\u{1f37a}  /opt/homebrew/Cellar/wrangler/4.51.0: 1,204 files, 98MB"),
            Some("wrangler")
        );
        assert_eq!(
            brew_upgraded(
                "\u{1f37a}  /usr/local/Cellar/gcc/15.2.0_1: 1,600 files, 470MB, built in 3 seconds"
            ),
            Some("gcc")
        );
        assert_eq!(
            brew_upgraded("\u{1f37a}  ghostty was successfully upgraded!"),
            Some("ghostty")
        );
        assert_eq!(brew_upgraded("==> Upgrading wrangler"), None);
        assert_eq!(
            brew_upgraded("==> Pouring wrangler--4.51.0.arm64_tahoe.bottle.tar.gz"),
            None
        );
        assert_eq!(brew_upgraded(""), None);
    }

    #[test]
    fn app_store_upgrades_are_one_job_per_app_and_each_drops_at_once() {
        let _guard = RUNNER_TEST_LOCK.lock().unwrap();
        let saved = REPORT.lock().unwrap().take();
        let app = |name: &str, id: u32| UpdateItem {
            name: name.into(),
            installed: "1".into(),
            available: "2".into(),
            kind: None,
            upgrade_command: format!("mas upgrade {id}"),
            dismissed_until: 0,
        };
        let brew = |name: &str| UpdateItem {
            upgrade_command: format!("brew upgrade {name}"),
            ..app(name, 0)
        };
        *REPORT.lock().unwrap() = Some(UpdatesReport {
            sources: vec![
                UpdateSource {
                    id: "mas".into(),
                    items: vec![app("Kindle", 302584613), app("Numbers", 361304891)],
                    ..Default::default()
                },
                UpdateSource {
                    id: "brew".into(),
                    items: vec![brew("wrangler"), brew("mitchmalone/tap/scuttler")],
                    ..Default::default()
                },
            ],
            ..Default::default()
        });
        assert_eq!(
            jobs_for("mas", None).unwrap(),
            vec![
                job_with("mas", Some("Kindle"), "mas upgrade 302584613"),
                job_with("mas", Some("Numbers"), "mas upgrade 361304891"),
            ]
        );
        drop_item("mas", "Kindle");
        drop_item("brew", "scuttler");
        let report = REPORT.lock().unwrap().take();
        *REPORT.lock().unwrap() = saved;
        let names = |id: &str| -> Vec<String> {
            report
                .as_ref()
                .unwrap()
                .sources
                .iter()
                .find(|s| s.id == id)
                .unwrap()
                .items
                .iter()
                .map(|i| i.name.clone())
                .collect()
        };
        assert_eq!(names("mas"), vec!["Numbers"]);
        assert_eq!(names("brew"), vec!["wrangler"]);
    }

    #[test]
    fn sudo_shim_is_written_executable_once() {
        let dir = std::env::temp_dir().join(format!("scuttler-shim-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        write_sudo_shim(&dir).unwrap();
        let shim = dir.join("sudo");
        assert_eq!(std::fs::read_to_string(&shim).unwrap(), SUDO_SHIM);
        assert!(crate::deps::is_executable(&shim));
        assert!(SUDO_SHIM.contains("exec /usr/bin/sudo -n \"$@\""));
        let before = std::fs::metadata(&shim).unwrap().modified().unwrap();
        write_sudo_shim(&dir).unwrap();
        assert_eq!(
            std::fs::metadata(&shim).unwrap().modified().unwrap(),
            before
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn parses_brew_outdated_json_v2() {
        let out = r#"{"formulae":[{"name":"gcc","installed_versions":["16.1.0"],"current_version":"16.2.0","pinned":false,"pinned_version":null}],"casks":[{"name":"repobar","installed_versions":["0.6.1"],"current_version":"0.8.7","pinned":false,"pinned_version":null}]}"#;
        let items = parse_brew(out).unwrap();
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].name, "gcc");
        assert_eq!(items[0].installed, "16.1.0");
        assert_eq!(items[0].available, "16.2.0");
        assert_eq!(items[0].kind.as_deref(), Some("formula"));
        assert_eq!(items[0].upgrade_command, "brew upgrade gcc");
        assert_eq!(items[1].name, "repobar");
        assert_eq!(items[1].kind.as_deref(), Some("cask"));
        assert_eq!(items[1].upgrade_command, "brew upgrade --cask repobar");
    }

    #[test]
    fn brew_skips_pinned_entries() {
        let out = r#"{"formulae":[{"name":"node","installed_versions":["20.0.0"],"current_version":"22.0.0","pinned":true,"pinned_version":"20.0.0"}],"casks":[]}"#;
        assert_eq!(parse_brew(out).unwrap(), Vec::new());
        assert!(parse_brew("not json").is_err());
    }

    #[test]
    fn parses_mas_lines() {
        // No outdated App Store apps on this Mac when this was written
        // (`mas outdated`, 2026-09-04) — the empty case is the live capture;
        // the populated case follows mas's documented
        // `<id> <Name> (<installed> -> <available>)` format, including a
        // name with spaces.
        assert_eq!(parse_mas("").unwrap(), Vec::new());
        assert_eq!(parse_mas("\n\n").unwrap(), Vec::new());
        let out = parse_mas(
            "409183694 Keynote (13.2 -> 14.0)\n497799835 Bear – Markdown Notes (2.1 -> 2.2)\n",
        )
        .unwrap();
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].name, "Keynote");
        assert_eq!(out[0].installed, "13.2");
        assert_eq!(out[0].available, "14.0");
        assert_eq!(out[0].upgrade_command, "mas upgrade 409183694");
        assert_eq!(out[1].name, "Bear – Markdown Notes");
        assert_eq!(out[1].installed, "2.1");
        assert_eq!(out[1].available, "2.2");
        assert!(parse_mas("not a mas line at all").is_err());
        // The id is the first token and becomes an argument to root's mas:
        // anything but digits is refused, never quoted through.
        assert!(parse_mas("-1 Evil (1.0 -> 2.0)").is_err());
        assert!(parse_mas("--force Evil (1.0 -> 2.0)").is_err());
        assert!(parse_mas("12a Odd (1.0 -> 2.0)").is_err());
    }

    #[test]
    fn parses_pnpm_outdated_json() {
        // Captured on this machine, 2026-09-04: a WARN line before the JSON.
        let clean = "[WARN] Using --global skips the package manager check for this project\n{}";
        assert_eq!(parse_pnpm(clean).unwrap(), Vec::new());
        let with_items = r#"{"typescript":{"current":"5.5.0","latest":"5.6.2"}}"#;
        let items = parse_pnpm(with_items).unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].name, "typescript");
        assert_eq!(items[0].installed, "5.5.0");
        assert_eq!(items[0].available, "5.6.2");
        assert_eq!(
            items[0].upgrade_command,
            "pnpm update -g --latest typescript"
        );
        assert!(parse_pnpm("no brace here").is_err());
    }

    #[test]
    fn parses_mise_outdated_json_and_filters_unchanged() {
        // Captured on this machine, 2026-09-04 (`mise outdated --json`).
        let out = r#"{"npm:@openai/codex":{"name":"npm:@openai/codex","requested":"latest","current":"0.149.1","bump":null,"latest":"0.152.1","source":{"type":"mise.toml","path":"/Users/mitch/.config/mise/config.toml"}}}"#;
        let items = parse_mise(out).unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].name, "npm:@openai/codex");
        assert_eq!(items[0].installed, "0.149.1");
        assert_eq!(items[0].available, "0.152.1");
        assert_eq!(items[0].upgrade_command, "mise upgrade npm:@openai/codex");

        let unchanged = r#"{"node":{"name":"node","current":"24.0.0","latest":"24.0.0"}}"#;
        assert_eq!(parse_mise(unchanged).unwrap(), Vec::new());
    }

    #[test]
    fn disabled_scans_and_stale_generations_do_no_work() {
        for generation in [0, 1, 3] {
            assert!(!active(generation));
            assert!(scan(None, true, generation).sources.is_empty());
            assert_eq!(
                check_source(&SOURCES[0], Path::new("/nonexistent"), generation),
                UpdateSource::default()
            );
        }
    }

    #[test]
    fn check_timeout_includes_inherited_output_pipes() {
        let start = Instant::now();
        assert!(run_check(
            Path::new("/bin/sh"),
            &["-c", "sleep 3 & wait"],
            Duration::from_millis(100)
        )
        .is_err());
        assert!(start.elapsed() < Duration::from_secs(2));
    }

    #[test]
    fn failed_check_does_not_report_empty_success() {
        assert_eq!(
            run_check(
                Path::new("/bin/sh"),
                &["-c", "echo offline >&2; exit 2"],
                Duration::from_secs(2)
            )
            .unwrap_err(),
            "offline"
        );
    }

    #[test]
    fn run_check_reports_timeout() {
        let err =
            run_check(Path::new("/bin/sleep"), &["2"], Duration::from_millis(100)).unwrap_err();
        assert_eq!(err, "timed out after 0s");
    }

    #[test]
    fn run_check_captures_both_streams_regardless_of_exit_code() {
        // `sh -c 'echo out; echo err >&2; exit 1'` — a non-zero exit whose
        // stdout is still meaningful, exactly pnpm's shape.
        let (out, err) = run_check_with_status(
            Path::new("/bin/sh"),
            &["-c", "echo out; echo err >&2; exit 1"],
            true,
            Duration::from_secs(5),
        )
        .unwrap();
        assert_eq!(out.trim(), "out");
        assert_eq!(err.trim(), "err");
    }

    #[test]
    fn run_check_path_reaches_homebrew_and_the_binary_dir() {
        // The bug of 2026-09-10: the LaunchAgent-launched app ran pnpm with
        // the bare macOS PATH, and pnpm's `#!/usr/bin/env node` shebang died
        // with "env: node: No such file or directory". A check's PATH must
        // carry Homebrew, the tool's own dir, and the extra homes.
        let (out, _) = run_check(
            Path::new("/bin/sh"),
            &["-c", "echo $PATH"],
            Duration::from_secs(5),
        )
        .unwrap();
        let path = out.trim();
        assert!(path.split(':').any(|d| d == "/bin"), "{path}");
        assert!(path.split(':').any(|d| d == "/opt/homebrew/bin"), "{path}");
        let home = dirs::home_dir().unwrap();
        let local_bin = home.join(".local/bin");
        assert!(
            path.split(':').any(|d| d == local_bin.to_str().unwrap()),
            "{path}"
        );
    }

    #[test]
    fn run_check_hands_pnpm_its_home_when_one_can_be_found() {
        // Whatever `pnpm_home` resolves to on this machine (env or a
        // conventional dir) must reach the child as PNPM_HOME with its bin
        // dir on PATH — otherwise pnpm reads an empty default store.
        let (out, _) = run_check(
            Path::new("/bin/sh"),
            &["-c", "echo $PNPM_HOME; echo $PATH"],
            Duration::from_secs(5),
        )
        .unwrap();
        let mut lines = out.lines();
        let seen_home = lines.next().unwrap_or_default().trim().to_owned();
        let path = lines.next().unwrap_or_default().trim().to_owned();
        match pnpm_home() {
            Some(expected) => {
                assert_eq!(seen_home, expected.to_str().unwrap());
                let bin = expected.join("bin");
                assert!(
                    path.split(':').any(|d| d == bin.to_str().unwrap()),
                    "{path}"
                );
            }
            None => assert!(seen_home.is_empty()),
        }
    }

    /// Tests share one RUNNER: each one that touches it starts from idle.
    fn reset_runner() {
        let mut r = RUNNER.lock().unwrap();
        r.current = None;
        r.queue.clear();
        r.recent.clear();
        r.batch = UpgradeBatch::default();
    }

    fn job(source: &str, item: Option<&str>) -> UpgradeJob {
        UpgradeJob {
            replacement: None,
            source: source.into(),
            item: item.map(Into::into),
            command: format!("echo {source}"),
        }
    }

    #[test]
    fn tail_keeps_the_last_lines_only_both_streams_merged() {
        let _guard = RUNNER_TEST_LOCK.lock().unwrap();
        reset_runner();
        RUNNER.lock().unwrap().current = Some((UpgradeRun::default(), None));
        let many: String = (0..(TAIL_LINES + 5))
            .map(|i| format!("line {i}\n"))
            .collect();
        tail_lines(Some(std::io::Cursor::new(many.into_bytes())), "mise".into())
            .join()
            .unwrap();
        let tail = RUNNER
            .lock()
            .unwrap()
            .current
            .as_ref()
            .unwrap()
            .0
            .tail
            .clone();
        assert_eq!(tail.len(), TAIL_LINES);
        assert_eq!(tail[0], "line 5");
        assert_eq!(tail.last().unwrap(), &format!("line {}", TAIL_LINES + 4));
        reset_runner();
    }

    #[test]
    fn a_dangling_link_failure_drops_the_rest_of_the_brew_queue() {
        let _guard = RUNNER_TEST_LOCK.lock().unwrap();
        reset_runner();
        let mut r = RUNNER.lock().unwrap();
        r.enqueue(vec![
            job("brew", Some("gcc")),
            job("brew", Some("vips")),
            job("pnpm", None),
            job("brew", Some("wget")),
        ]);
        assert_eq!(r.batch.total, 4);
        assert_eq!(r.drop_queued("brew"), 3);
        assert_eq!(r.batch.total, 1);
        assert_eq!(r.queue.len(), 1);
        assert_eq!(r.queue[0].source, "pnpm");
        drop(r);
        reset_runner();
    }

    #[test]
    fn link_failure_reads_brews_error_only_off_a_failed_brew_run() {
        let line = "Error: /opt/homebrew/Cellar/luajit/2.1.2 is not a directory";
        let failed = |source: &str, exit: i32, cancelled: bool, tail: &str| UpgradeRun {
            source: source.into(),
            finished_at: 2,
            exit_code: Some(exit),
            cancelled,
            tail: vec!["==> Upgrading".into(), tail.into()],
            ..Default::default()
        };
        assert!(link_failure(&failed("brew", 1, false, line)));
        assert!(!link_failure(&failed("brew", 0, false, line)));
        assert!(!link_failure(&failed("brew", 1, true, line)));
        assert!(!link_failure(&failed("pnpm", 1, false, line)));
        assert!(!link_failure(&failed("brew", 1, false, "Error: no bottle")));
    }

    #[test]
    fn run_logs_are_named_by_start_source_and_a_file_safe_item() {
        let run = |item: Option<&str>| UpgradeRun {
            source: "brew".into(),
            item: item.map(str::to_owned),
            started_at: 1795321890,
            ..Default::default()
        };
        assert_eq!(run_log_name(&run(None)), "1795321890-brew.log");
        assert_eq!(
            run_log_name(&run(Some("python@3.13"))),
            "1795321890-brew-python@3.13.log"
        );
        assert_eq!(
            run_log_name(&run(Some("../evil name"))),
            "1795321890-brew-.._evil_name.log"
        );
    }

    #[test]
    fn broken_formulae_ride_the_brew_row_and_stay_off_the_wire_when_none() {
        let mut row = UpdateSource {
            id: "brew".into(),
            ..Default::default()
        };
        assert!(!serde_json::to_string(&row).unwrap().contains("broken"));
        row.broken = vec![crate::brewlinks::BrokenFormula {
            name: "luajit".into(),
            missing: "2.1.2".into(),
            kegs: vec!["2.1.1".into()],
            links: vec!["/opt/homebrew/opt/luajit".into()],
        }];
        let json = serde_json::to_string(&row).unwrap();
        assert!(json.contains(r#""broken":[{"name":"luajit","missing":"2.1.2","kegs":["2.1.1"]"#));
    }

    #[test]
    fn repair_links_refuses_an_unknown_class() {
        assert!(repair_links("everything").is_err());
    }

    #[test]
    fn enqueue_starts_a_batch_when_idle_and_skips_duplicates() {
        let _guard = RUNNER_TEST_LOCK.lock().unwrap();
        reset_runner();
        let mut r = RUNNER.lock().unwrap();
        r.batch = UpgradeBatch {
            done: 3,
            total: 3,
            failed: 1,
            started_at: 1,
        };
        assert_eq!(
            r.enqueue(vec![job("brew", Some("gcc")), job("brew", Some("gcc"))]),
            1
        );
        assert_eq!((r.batch.done, r.batch.total, r.batch.failed), (0, 1, 0));
        assert!(r.batch.started_at > 1);
        // Pretend the first is running: more jobs join the same batch, and a
        // job equal to the running one is not queued again.
        let running = r.queue.pop_front().unwrap();
        r.current = Some((
            UpgradeRun {
                source: running.source,
                item: running.item,
                ..Default::default()
            },
            None,
        ));
        assert!(r.running());
        assert_eq!(
            r.enqueue(vec![job("brew", Some("gcc")), job("mas", None)]),
            1
        );
        assert_eq!((r.batch.done, r.batch.total), (0, 2));
        assert_eq!(r.queue.len(), 1);
        r.finish(Some(1));
        assert_eq!((r.batch.done, r.batch.failed), (1, 1));
        assert_eq!(r.recent.len(), 1);
        assert!(!r.running());
        drop(r);
        reset_runner();
    }

    #[test]
    fn upgrade_rejects_unknown_sources_and_packages() {
        let _guard = RUNNER_TEST_LOCK.lock().unwrap();
        reset_runner();
        assert!(upgrade("definitely-not-a-source", None).is_err());
        assert!(upgrade("brew", Some("not-in-the-report")).is_err());
        assert!(RUNNER.lock().unwrap().current.is_none());
        assert!(RUNNER.lock().unwrap().queue.is_empty());
    }

    #[test]
    fn jobs_for_all_is_one_job_per_present_source() {
        // With no report, a root source has no apps to split into: one job.
        let _guard = RUNNER_TEST_LOCK.lock().unwrap();
        let saved = REPORT.lock().unwrap().take();
        let expected: Vec<&str> = SOURCES
            .iter()
            .filter(|def| locate(def.binary).is_some())
            .map(|def| def.id)
            .collect();
        let jobs = jobs_for("all", None).unwrap();
        assert_eq!(
            jobs.iter().map(|j| j.source.as_str()).collect::<Vec<_>>(),
            expected
        );
        assert!(jobs.iter().all(|j| j.item.is_none()));
        let one = jobs_for("brew", None).unwrap();
        *REPORT.lock().unwrap() = saved;
        assert_eq!(one, vec![job_with("brew", None, "brew upgrade")]);
    }

    fn job_with(source: &str, item: Option<&str>, command: &str) -> UpgradeJob {
        UpgradeJob {
            replacement: None,
            source: source.into(),
            item: item.map(Into::into),
            command: command.into(),
        }
    }

    #[test]
    fn cancel_drops_the_queue_and_shrinks_the_batch() {
        let _guard = RUNNER_TEST_LOCK.lock().unwrap();
        reset_runner();
        {
            let mut r = RUNNER.lock().unwrap();
            r.enqueue(vec![job("brew", None), job("mas", None), job("mise", None)]);
            assert_eq!(r.batch.total, 3);
        }
        cancel_upgrade();
        let r = RUNNER.lock().unwrap();
        assert!(r.queue.is_empty());
        assert_eq!(r.batch.total, 0);
        drop(r);
        reset_runner();
    }

    #[test]
    fn pump_runs_queued_jobs_in_order_and_remembers_them() {
        let _guard = RUNNER_TEST_LOCK.lock().unwrap();
        reset_runner();
        {
            let mut r = RUNNER.lock().unwrap();
            r.enqueue(vec![
                job_with("brew", Some("one"), "echo one"),
                job_with("brew", Some("two"), "echo two; exit 3"),
            ]);
            pump(&mut r);
            assert!(r.running());
            assert_eq!(r.queue.len(), 1);
        }
        let started = Instant::now();
        loop {
            let r = RUNNER.lock().unwrap();
            if r.recent.len() == 2 && !r.running() {
                assert_eq!(r.recent[0].item.as_deref(), Some("one"));
                assert_eq!(r.recent[0].exit_code, Some(0));
                assert_eq!(r.recent[0].tail, vec!["one"]);
                assert_eq!(r.recent[1].item.as_deref(), Some("two"));
                assert_eq!(r.recent[1].exit_code, Some(3));
                assert_eq!((r.batch.done, r.batch.total, r.batch.failed), (2, 2, 1));
                break;
            }
            drop(r);
            assert!(
                started.elapsed() < Duration::from_secs(10),
                "jobs never finished"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
        reset_runner();
    }

    #[test]
    fn sh_word_quotes_only_what_needs_it() {
        assert_eq!(sh_word("gcc"), "gcc");
        assert_eq!(sh_word("beeper/tap/cli"), "beeper/tap/cli");
        assert_eq!(sh_word("npm:@openai/codex"), "npm:@openai/codex");
        assert_eq!(sh_word("409183694"), "409183694");
        assert_eq!(sh_word("odd name"), "'odd name'");
        assert_eq!(sh_word("it's"), "'it'\\''s'");
        assert_eq!(sh_word(""), "''");
    }

    fn outdated(name: &str, available: &str) -> UpdateItem {
        UpdateItem {
            name: name.into(),
            installed: "1".into(),
            available: available.into(),
            upgrade_command: format!("brew upgrade {name}"),
            ..Default::default()
        }
    }

    #[test]
    fn a_dismissal_hides_a_package_until_it_lapses_or_the_version_moves() {
        let mut map = Dismissals::new();
        map.insert(
            dismissal_key("brew", "cli"),
            Dismissal {
                available: "0.6.3".into(),
                until: 2_000,
            },
        );
        let fresh = || UpdatesReport {
            sources: vec![UpdateSource {
                id: "brew".into(),
                upgrade_command: "brew upgrade".into(),
                items: vec![outdated("cli", "0.6.3"), outdated("gcc", "16.2.0")],
                ..Default::default()
            }],
            ..Default::default()
        };

        // Holding: cli moves out of the count; brew's command becomes gcc's own.
        let mut r = fresh();
        apply_dismissals(&mut r, &map, 1_000);
        let brew = &r.sources[0];
        assert_eq!(brew.items.len(), 1);
        assert_eq!(brew.items[0].name, "gcc");
        assert_eq!(brew.dismissed.len(), 1);
        assert_eq!(brew.dismissed[0].name, "cli");
        assert_eq!(brew.dismissed[0].dismissed_until, 2_000);
        assert_eq!(brew.upgrade_command, "brew upgrade gcc");

        // Lapsed: back as it was.
        let mut r = fresh();
        apply_dismissals(&mut r, &map, 2_000);
        assert_eq!(r.sources[0].items.len(), 2);
        assert!(r.sources[0].dismissed.is_empty());
        assert_eq!(r.sources[0].upgrade_command, "brew upgrade");

        // A newer version than the one dismissed: back early.
        let mut r = fresh();
        r.sources[0].items[0].available = "0.6.4".into();
        apply_dismissals(&mut r, &map, 1_000);
        assert_eq!(r.sources[0].items.len(), 2);

        // Everything dismissed: nothing pending, no command to run.
        map.insert(
            dismissal_key("brew", "gcc"),
            Dismissal {
                available: "16.2.0".into(),
                until: 2_000,
            },
        );
        let mut r = fresh();
        apply_dismissals(&mut r, &map, 1_000);
        assert!(r.sources[0].items.is_empty());
        assert_eq!(r.sources[0].dismissed.len(), 2);
        assert_eq!(r.sources[0].upgrade_command, "");
    }

    #[test]
    fn dismissals_round_trip_through_the_state_file_and_drop_lapsed_entries() {
        let dir = std::env::temp_dir().join(format!(
            "scuttler-dismissals-{}-{}",
            std::process::id(),
            now_secs()
        ));
        let path = dir.join("nested").join("updates-dismissed.json");
        assert_eq!(load_dismissals(&path), Dismissals::new());
        let mut map = Dismissals::new();
        map.insert(
            "brew:cli".into(),
            Dismissal {
                available: "0.6.3".into(),
                until: 5_000,
            },
        );
        map.insert(
            "mas:Xcode".into(),
            Dismissal {
                available: "26.1".into(),
                until: 100,
            },
        );
        save_dismissals(&path, &mut map, 1_000).unwrap();
        assert_eq!(map.len(), 1, "the lapsed entry is pruned on save");
        assert_eq!(load_dismissals(&path), map);
        assert!(!path.with_extension("json.tmp").exists());
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(
            load_dismissals(Path::new("/nonexistent/x.json")),
            Dismissals::new()
        );
    }

    #[test]
    fn error_line_is_mises_first_error_else_the_last_line() {
        // pnpm behind a mise shim after a Node upgrade dropped corepack's pnpm
        // (2026-12-10): the last line is a hint, the first is the cause.
        let shim = "mise ERROR pnpm is not provided by the active node@24.24.0 (set by ~/.config/mise/config.toml)\n\
pnpm is provided by: node@24.23.0\n\
Install it for the active version, or switch to a version that provides it.\n\
mise ERROR Version: 2026.12.6 macos-arm64 (2026-12-09)\n\
mise ERROR Run with --verbose or MISE_VERBOSE=1 for more information\n";
        assert_eq!(
            error_line(shim).as_deref(),
            Some(
                "pnpm is not provided by the active node@24.24.0 (set by ~/.config/mise/config.toml)"
            )
        );
        assert_eq!(
            error_line("Warning: something\nError: no such keg\n\n").as_deref(),
            Some("Error: no such keg")
        );
        assert_eq!(
            error_line("mise ERROR \nreal reason\n").as_deref(),
            Some("real reason")
        );
        assert_eq!(error_line("\n"), None);
    }

    #[test]
    fn last_nonempty_line_skips_trailing_blanks() {
        assert_eq!(
            last_nonempty_line("line one\nline two\n\n"),
            Some("line two".into())
        );
        assert_eq!(last_nonempty_line("\n\n"), None);
        assert_eq!(last_nonempty_line(""), None);
    }

    #[test]
    fn locate_finds_a_system_binary_and_not_nonsense() {
        assert!(locate("ls").is_some());
        assert!(locate("definitely-not-a-real-binary-scuttler").is_none());
    }

    #[test]
    fn upgrade_command_looks_up_a_known_source_regardless_of_presence() {
        assert_eq!(upgrade_command("brew"), Some("brew upgrade".to_string()));
        assert_eq!(upgrade_command("mas"), Some("mas upgrade".to_string()));
        assert_eq!(upgrade_command("mise"), Some("mise upgrade".to_string()));
    }

    #[test]
    fn upgrade_command_unknown_source_is_none() {
        assert_eq!(upgrade_command("definitely-not-a-source"), None);
        assert_eq!(upgrade_command(""), None);
    }

    #[test]
    fn upgrade_command_all_joins_present_sources_in_table_order() {
        // Presence is machine-dependent, so mirror the function's own
        // `locate` filter rather than hardcoding a list of installed tools —
        // this still pins the join separator and the table-order guarantee.
        let expected = SOURCES
            .iter()
            .filter(|def| locate(def.binary).is_some())
            .map(|def| def.upgrade_command)
            .collect::<Vec<_>>()
            .join(" && ");
        assert_eq!(upgrade_command("all"), Some(expected));
    }

    fn row(id: &str, checked_at: u64, error: Option<&str>) -> UpdateSource {
        UpdateSource {
            id: id.into(),
            checked_at,
            error: error.map(Into::into),
            ..Default::default()
        }
    }

    #[test]
    fn a_healthy_row_is_due_once_its_interval_passes() {
        let r = row("brew", 1_000, None);
        assert!(!is_due(&r, SLOW, 1_000 + SLOW.as_secs() - 1));
        assert!(is_due(&r, SLOW, 1_000 + SLOW.as_secs()));
    }

    #[test]
    fn an_errored_row_retries_on_the_short_fuse() {
        let r = row("mas", 1_000, Some("timed out after 60s"));
        assert!(!is_due(&r, SLOW, 1_000 + ERROR_RETRY.as_secs() - 1));
        assert!(is_due(&r, SLOW, 1_000 + ERROR_RETRY.as_secs()));
    }

    #[test]
    fn a_clock_behind_checked_at_is_not_due() {
        assert!(!is_due(&row("brew", 5_000, None), CHEAP, 1_000));
    }

    #[test]
    fn every_interval_is_capped_at_thirty_minutes() {
        assert!(SOURCES.iter().all(|def| def.interval <= SLOW));
        assert!(interval(crate::selfupdate::SOURCE_ID) <= SLOW);
        assert_eq!(interval("nonsense"), Duration::ZERO);
    }

    #[test]
    fn report_is_due_when_never_run_or_any_row_is() {
        assert!(report_due(None, 1_000));
        let fresh = UpdatesReport {
            sources: vec![row("brew", 1_000, None), row("mas", 1_000, None)],
            ..Default::default()
        };
        assert!(!report_due(Some(&fresh), 1_001));
        assert!(report_due(Some(&fresh), 1_000 + CHEAP.as_secs()));
    }

    #[test]
    fn changes_only_counts_rows_whose_result_moved() {
        let mut changed = row("pnpm", 2_000, None);
        changed.items.push(UpdateItem::default());
        let prev = UpdatesReport {
            sources: vec![row("brew", 1_000, None), row("pnpm", 1_000, None)],
            ..Default::default()
        };
        let next = UpdatesReport {
            sources: vec![row("brew", 2_000, None), changed],
            ..Default::default()
        };
        assert_eq!(summary(&next), "refreshed: brew 0 · pnpm 1");
        assert!(moved(Some(&prev), &next));
        assert!(!moved(Some(&next), &next));
        assert!(moved(None, &next));
    }
}
