use std::collections::HashMap;
use std::process::Command;

use tauri::{AppHandle, State};

use crate::{
    config::Config,
    error::{CmdError, CmdResult},
    frecency,
    indexer::{IndexItem, Launch},
    panel, terminal, AppState,
};

#[tauri::command]
pub fn get_index(state: State<'_, AppState>) -> Vec<IndexItem> {
    state.index.read().unwrap().clone()
}

#[tauri::command]
pub fn get_frecency(state: State<'_, AppState>) -> CmdResult<HashMap<String, f64>> {
    let db = state.db.lock().unwrap();
    frecency::scores(&db, frecency::now_secs())
}

#[tauri::command]
pub fn read_config(state: State<'_, AppState>) -> Config {
    state.config.read().unwrap().clone()
}

#[tauri::command]
pub fn hide_panel(app: AppHandle) {
    panel::hide(&app);
}

/// One poll of everything the bar renders (v0.5 spike; DECISIONS 2026-08-15).
/// async: spawns subprocesses — MUST stay off the main thread or every spawn
/// janks the whole app (found 2026-08-16: sync polling made clicks take
/// seconds and backed up the aerospace server).
#[tauri::command]
pub async fn bar_snapshot() -> crate::bar::BarSnapshot {
    crate::bar::snapshot()
}

/// Open/close a bar hover dropdown (window resize, main thread). `height` is
/// the extra logical height the open card needs; the bar clamps it.
#[tauri::command]
pub fn bar_set_dropdown(open: bool, height: Option<f64>, window: tauri::Window, app: AppHandle) {
    crate::bar::set_dropdown(&app, window.label(), open, height);
}

/// The battery hover card's detail (DECISIONS 2026-08-16). async: spawns
/// `ioreg` and `pmset`, and only ever on hover — the 1 Hz snapshot must not
/// carry data nobody is looking at.
#[tauri::command]
pub async fn bar_battery_detail() -> crate::battery::BatteryDetail {
    crate::battery::detail()
}

/// Agents panel: the monitored sessions (DECISIONS 2026-08-16). Sync — reads
/// an in-memory store, no subprocess.
#[tauri::command]
pub fn agents_status() -> Vec<crate::agents::AgentSession> {
    crate::agents::list()
}

/// awake: arm a keep-awake session (DECISIONS 2026-08-16). Sync — in-process
/// IOKit calls, no subprocess. `spec` is the TS session descriptor, stored
/// verbatim; `untilEpochMs`/`batteryFloor` are the mechanical rails Rust
/// enforces itself.
#[tauri::command]
pub fn awake_arm(
    display: bool,
    disks: bool,
    away: Option<bool>,
    until_epoch_ms: Option<i64>,
    battery_floor: Option<u8>,
    spec: Option<String>,
) -> crate::error::CmdResult<()> {
    crate::power::arm(
        display,
        disks,
        away.unwrap_or(false),
        until_epoch_ms,
        battery_floor,
        spec,
    )
}

/// awake: release everything held.
#[tauri::command]
pub fn awake_release() {
    crate::power::release()
}

/// awake: session state plus the "also keeping this Mac awake" list. async:
/// spawns `pmset` — panel/card open only, never the bar tick.
#[tauri::command]
pub async fn awake_status() -> crate::power::AwakeStatus {
    crate::power::status()
}

/// awake: one sample for trigger evaluation (DECISIONS 2026-08-16). The
/// caller says which expensive readings its armed condition needs — Rust
/// never interprets the session spec. async: may hop to the main thread for
/// the app list and pay a cached `netstat`.
#[tauri::command]
pub async fn awake_readings(
    app: tauri::AppHandle,
    apps: bool,
    display: bool,
    net: bool,
) -> AwakeReadings {
    let (battery_pct, on_ac, _) = crate::battery::cached();
    AwakeReadings {
        state: crate::power::state(),
        reading: AwakeReading {
            now_ms: std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_millis() as i64)
                .unwrap_or(0),
            on_ac,
            battery_pct,
            ssid: crate::bar_modules::wifi().ssid,
            agent_states: crate::agents::list().into_iter().map(|a| a.state).collect(),
            running_apps: apps.then(|| crate::sysread::running_apps(&app)).flatten(),
            external_display: display.then(crate::sysread::external_display),
            load1: crate::sysread::load1(),
            cores: crate::sysread::cores(),
            net_bytes: if net {
                crate::sysread::net_bytes()
            } else {
                None
            },
        },
    }
}

/// Mirrors `AwakeReading` in @scuttler/core.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AwakeReading {
    now_ms: i64,
    on_ac: bool,
    battery_pct: Option<u8>,
    ssid: Option<String>,
    agent_states: Vec<String>,
    running_apps: Option<Vec<String>>,
    external_display: Option<bool>,
    load1: Option<f64>,
    cores: u32,
    net_bytes: Option<u64>,
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AwakeReadings {
    state: crate::power::AwakeState,
    reading: AwakeReading,
}

/// Jump to an agent session's tmux pane and bring the terminal frontmost;
/// visiting marks a `done` session read. async: spawns tmux and `open`.
#[tauri::command]
pub async fn agent_jump(session: String, state: State<'_, AppState>) -> CmdResult<()> {
    let terminal = state.config.read().unwrap().terminal;
    crate::logbook::breadcrumb("agents", &format!("jump {session} ({terminal:?})"));
    let result = crate::agents::jump_session(&session, terminal);
    if let Err(e) = &result {
        crate::logbook::breadcrumb("agents", &format!("jump {session} failed: {e}"));
    }
    result
}

/// Forget an agent session by hand — the escape hatch for a cell the liveness
/// checks can't prove dead (DECISIONS 2026-08-18). async: `list()` may spawn.
#[tauri::command]
pub async fn agent_forget(session: String) -> CmdResult<()> {
    crate::agents::forget_session(&session)
}

/// Wifi panel (P0). All async — they spawn subprocesses.
#[tauri::command]
pub async fn wifi_status() -> crate::wifi::WifiStatus {
    crate::wifi::status()
}

#[tauri::command]
pub async fn wifi_known_networks() -> Vec<String> {
    crate::wifi::known_networks()
}

#[tauri::command]
pub async fn wifi_connect(ssid: String, password: Option<String>) -> CmdResult<()> {
    crate::wifi::connect(&ssid, password.as_deref())
}

#[tauri::command]
pub async fn wifi_set_power(on: bool) -> CmdResult<()> {
    crate::wifi::set_power(on)
}

/// Slow (system_profiler takes seconds) — async keeps it off the main thread.
#[tauri::command]
pub async fn wifi_scan() -> CmdResult<Vec<crate::wifi::ScanNetwork>> {
    crate::wifi::scan()
}

/// Audio panel. async — osascript subprocesses and HAL calls stay off main.
#[tauri::command]
pub async fn audio_status() -> crate::audio::AudioStatus {
    crate::audio::status()
}

#[tauri::command]
pub async fn audio_set_volume(input: bool, pct: u8) -> CmdResult<()> {
    crate::audio::set_volume(input, pct)
}

#[tauri::command]
pub async fn audio_set_muted(muted: bool) -> CmdResult<()> {
    crate::audio::set_muted(muted)
}

#[tauri::command]
pub async fn audio_set_default(id: u32, input: bool) -> CmdResult<()> {
    crate::audio::set_default_device(id, input)
}

/// Desktop layer (v0.4, DECISIONS 2026-08-17). async: `defaults`/`aerospace`/`brew`
/// subprocesses and `--version` probes stay off main. TypeScript decides, Rust does.
#[tauri::command]
pub async fn desktop_status() -> crate::desktop::DesktopStatus {
    crate::desktop::status()
}

#[tauri::command]
pub async fn desktop_apply(
    req: crate::desktop::DesktopApply,
) -> CmdResult<crate::desktop::ApplyResult> {
    crate::desktop::apply(req)
}

/// Theme policy inputs: active Focus, system appearance, configured modes (appearance.rs).
#[tauri::command]
pub async fn appearance_inputs() -> crate::appearance::AppearanceInputs {
    crate::appearance::inputs()
}

/// Set the desktop picture on every display (wallpaper.rs). `None` re-applies the
/// theme's current background, if it ships any. Returns the path now showing.
/// Which image and when is TypeScript's (lib/wallpaper.ts, DECISIONS 2026-11-23).
#[tauri::command]
pub async fn wallpaper_set(path: Option<String>) -> CmdResult<Option<String>> {
    let res = match path {
        Some(p) => crate::wallpaper::set(&p).map(|_| Some(p)),
        None => crate::wallpaper::reapply_theme_background(),
    };
    res.map_err(CmdError::Internal)
}

/// Settings → Wallpaper / Focus mode wallpaper "choose…": the system file dialog,
/// images only. `None` when cancelled.
#[tauri::command]
pub async fn wallpaper_pick() -> CmdResult<Option<String>> {
    crate::wallpaper::pick_image()
}

/// Theme rung: install rendered files under the state dir and fan out reloads (theme.rs).
#[tauri::command]
pub async fn theme_apply(req: crate::theme::ThemeApply) -> CmdResult<crate::theme::ThemeResult> {
    crate::theme::apply(req)
}

/// The name in `<state>/current/theme.name`, if a theme was ever rendered.
#[tauri::command]
pub async fn theme_current() -> Option<String> {
    crate::theme::current_name(&crate::config::state_dir())
}

/// User themes (`~/.config/scuttler/themes/<name>/colors.toml`, user_themes.rs).
#[tauri::command]
pub async fn theme_user_list() -> Vec<crate::user_themes::UserTheme> {
    crate::user_themes::list(&crate::config::config_dir())
}

/// `theme install <git-url>`: clone into the themes dir with Omarchy's naming rules.
#[tauri::command]
pub async fn theme_install(url: String) -> CmdResult<crate::user_themes::UserTheme> {
    crate::user_themes::install(&crate::config::config_dir(), &url)
}

/// `git pull` every installed theme; the names that changed.
#[tauri::command]
pub async fn theme_update() -> Vec<String> {
    crate::user_themes::update(&crate::config::config_dir())
}

#[tauri::command]
pub async fn theme_remove(name: String) -> CmdResult<()> {
    crate::user_themes::remove(&crate::config::config_dir(), &name)
}

/// Settings → Machine: one allowlisted verb of the bundled setup CLI (setup.rs).
#[tauri::command]
pub async fn setup_run(
    app: tauri::AppHandle,
    verb: crate::setup::SetupVerb,
) -> CmdResult<crate::setup::SetupOutput> {
    crate::setup::run(&app, verb)
}

#[tauri::command]
pub async fn desktop_adopt() -> CmdResult<String> {
    crate::desktop::adopt()
}

/// Unmanaged toml helpers: pick a file to symlink to, or save ours somewhere.
#[tauri::command]
pub async fn desktop_toml(action: crate::desktop::TomlAction) -> CmdResult<Option<String>> {
    crate::desktop::toml_action(action)
}

/// Settings → Agents: where the Claude hook adapter stands per account (hooks.rs).
#[tauri::command]
pub fn hooks_status() -> crate::hooks::HooksStatus {
    crate::hooks::status()
}

/// Install the adapter to its stable path and register it in every Claude
/// config dir's settings.json (idempotent; one-time `.bak-scuttler`).
#[tauri::command]
pub async fn hooks_install() -> CmdResult<crate::hooks::HooksStatus> {
    crate::hooks::install()
}

#[tauri::command]
pub async fn desktop_install(app: AppHandle, dep: crate::deps::Dep) -> CmdResult<()> {
    crate::deps::install(app, dep)
}

#[tauri::command]
pub async fn desktop_corner_radius(radius: Option<f64>) -> CmdResult<()> {
    crate::desktop::set_corner_radius(radius)
}

/// `aerospace ⏎` panel: the tray menu as rows.
#[tauri::command]
pub async fn aerospace_workspaces() -> Vec<crate::desktop::AerospaceWorkspace> {
    crate::desktop::workspaces()
}

#[tauri::command]
pub async fn aerospace_action(action: crate::desktop::AerospaceAction) -> CmdResult<()> {
    crate::desktop::aerospace_action(action)
}

/// Bar workspace cell click → focus that aerospace workspace. async: see above.
#[tauri::command]
pub async fn bar_switch_workspace(ws: String) -> CmdResult<()> {
    crate::bar::switch_workspace(&ws)
}

/// `width` and `pinned` are a wide tenant's (the scratchpad's): fields here instead of
/// a second command (invariant 3). Left out, the panel is the prompt's width and hides
/// on a click elsewhere, as it always has.
#[tauri::command]
pub fn resize_panel(
    app: AppHandle,
    height: f64,
    width: Option<f64>,
    pinned: Option<bool>,
) -> CmdResult<()> {
    panel::resize(&app, height, width, pinned.unwrap_or(false))
}

// ---- Scratchpad (scratchpad.rs, DECISIONS 2026-12-15) ----------------------

/// Every pad with its text, oldest first. Read when the panel opens, never before.
#[tauri::command]
pub async fn scratchpad_list() -> CmdResult<crate::scratchpad::PadList> {
    crate::scratchpad::list(&crate::scratchpad::dir())
}

#[tauri::command]
pub async fn scratchpad_write(
    name: String,
    content: String,
    expected: Option<String>,
) -> CmdResult<()> {
    crate::scratchpad::write(
        &crate::scratchpad::dir(),
        &name,
        &content,
        expected.as_deref(),
    )
}

#[tauri::command]
pub async fn scratchpad_rename(from: String, to: String, expected: String) -> CmdResult<()> {
    crate::scratchpad::rename(&crate::scratchpad::dir(), &from, &to, &expected)
}

#[tauri::command]
pub async fn scratchpad_delete(name: String, expected: String) -> CmdResult<()> {
    crate::scratchpad::delete(&crate::scratchpad::dir(), &name, &expected)
}

#[tauri::command]
pub fn reindex(app: AppHandle) {
    crate::indexer::refresh(&app);
}

/// Enter on a result: dismiss immediately, record the launch, open the thing.
#[tauri::command]
pub fn execute(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    query: String,
) -> CmdResult<()> {
    let item = {
        let index = state.index.read().unwrap();
        index
            .iter()
            .find(|i| i.id == id)
            .cloned()
            .ok_or(CmdError::NotFound(id.clone()))?
    };

    // Dismiss first: the <50ms Enter budget is about perceived latency.
    panel::hide(&app);

    if item.id != "scuttler:quit" {
        let db = state.db.lock().unwrap();
        frecency::record(&db, &item.id, &query, frecency::now_secs())?;
    }

    perform(&app, &state, &item)
}

/// Do what an item's launch says. Shared by Enter and custom shortcuts, so a hotkey
/// bound to a built-in `scuttler — …` row or a link with a browser behaves exactly as
/// Enter on that row does.
fn perform(app: &AppHandle, state: &AppState, item: &IndexItem) -> CmdResult<()> {
    match item.launch() {
        Launch::Open {
            target,
            browser: Some(browser),
        } => {
            Command::new("open")
                .arg("-a")
                .arg(browser)
                .arg(target)
                .spawn()?;
        }
        Launch::Open {
            target,
            browser: None,
        } => {
            // `open` handles both bundle paths and x-apple.systempreferences: deep links,
            // with standard NSWorkspace activation (already-running apps come to front).
            Command::new("open").arg(target).spawn()?;
        }
        Launch::Command(slug) => {
            // "Toggle Dark Mode" while the theme policy owns light/dark: flip the
            // policy, not the OS (DECISIONS 2026-09-11, policy). Rust reads one string;
            // the flip itself is TypeScript's (use-appearance-policy).
            let policy_owns_mode = slug == "toggle-dark-mode"
                && state
                    .config
                    .read()
                    .unwrap()
                    .appearance
                    .policy
                    .get("mode")
                    .and_then(|m| m.as_str())
                    .is_some_and(|m| m != "system");
            if policy_owns_mode {
                use tauri::Emitter;
                app.emit("appearance-toggle", ())
                    .map_err(|e| CmdError::Internal(e.to_string()))?;
            } else {
                crate::system_commands::run(slug)?;
            }
        }
        Launch::Scuttler(action) => match action {
            "quit" => app.exit(0),
            "settings" => crate::settings_window::open(app)?,
            "reindex" => crate::indexer::refresh(app),
            "colorpicker" => crate::colorpicker::pick(app),
            // A launchable row (so a custom shortcut can bind it): summon into `theme ⏎`.
            "theme" => open_panel(app.clone(), "theme".into())?,
            "wallpaper" => {
                crate::theme::wallpaper_next_current()?;
            }
            "config" => {
                Command::new("open")
                    .arg(crate::config::config_path())
                    .spawn()?;
            }
            other => return Err(CmdError::NotFound(format!("scuttler:{other}"))),
        },
    }
    Ok(())
}

/// Bang mode Enter: dismiss, hand the command to the terminal verbatim.
#[tauri::command]
pub fn run_bang(app: AppHandle, state: State<'_, AppState>, command: String) -> CmdResult<()> {
    let config = state.config.read().unwrap().clone();
    panel::hide(&app);
    terminal::run(config.terminal, &command, config.bang_new_window)
}

/// Launch an indexed item by display name — the custom-shortcut path. Exact
/// case-insensitive match first, then prefix.
pub fn launch_by_name(app: &AppHandle, name: &str) -> CmdResult<()> {
    use tauri::Manager;
    let state = app.state::<AppState>();
    let item = {
        let index = state.index.read().unwrap();
        crate::indexer::find_by_name(&index, name)
            .cloned()
            .ok_or_else(|| CmdError::NotFound(name.to_string()))?
    };
    perform(app, &state, &item)
}

/// The only URLs `open_url` and quicklinks hand to `open`: web pages, never
/// `file://`, an app path or another scheme's handler.
fn is_http_url(url: &str) -> bool {
    url.starts_with("http://") || url.starts_with("https://")
}

#[tauri::command]
pub fn get_scripts(state: State<'_, AppState>) -> Vec<crate::scripts::ScriptInfo> {
    state.scripts.read().unwrap().clone()
}

#[tauri::command]
pub fn run_script(
    app: AppHandle,
    trigger: String,
    args: String,
) -> CmdResult<Vec<crate::scripts::ScriptItem>> {
    crate::scripts::query(&app, &trigger, &args)
}

/// Enter on a script result row: dismiss, perform the item's declared action.
#[tauri::command]
pub fn script_action(app: AppHandle, action: crate::scripts::ScriptAction) -> CmdResult<()> {
    use crate::scripts::ScriptAction;
    panel::hide(&app);
    match action {
        ScriptAction::Copy(text) => crate::clipboard::set_string(&text),
        // An http(s) URL, or a file or folder that opening does not run: the value is
        // a script's, a widget's or a plugin's, never ours (open_target.rs).
        ScriptAction::Open(target) => {
            use crate::open_target::OpenTarget;
            let home = dirs::home_dir();
            match crate::open_target::resolve(&target, home.as_deref()) {
                Ok(OpenTarget::Url(url)) => {
                    Command::new("open").arg(url).spawn()?;
                }
                Ok(OpenTarget::Path(path)) => {
                    Command::new("open").arg(path).spawn()?;
                }
                Err(refused) => {
                    let line = format!("Not opened: {refused}");
                    crate::logbook::breadcrumb("open", &line);
                    panel::flash(&app, &line);
                    return Err(CmdError::Internal(line));
                }
            }
        }
        ScriptAction::Settings(page) => crate::settings_window::open_tab(&app, Some(&page))?,
        // Unknown ids are ignored; the scheduler picks the tick up within a second.
        ScriptAction::Refresh(id) => crate::widgets::poke(&id),
        ScriptAction::None => {}
    }
    Ok(())
}

#[tauri::command]
pub fn get_clips(
    state: State<'_, AppState>,
    current_only: Option<bool>,
) -> CmdResult<Vec<crate::clipboard::Clip>> {
    if current_only == Some(true) {
        return Ok(crate::clipboard::read_if_recordable()
            .map(|content| crate::clipboard::Clip {
                id: 0,
                content,
                ts: crate::frecency::now_secs(),
            })
            .into_iter()
            .collect());
    }
    let db = state.db.lock().unwrap();
    crate::clipboard::history(&db)
}

/// Enter on a clip: dismiss and put it back on the pasteboard (you ⌘V yourself — the
/// no-Accessibility deal).
#[tauri::command]
pub fn copy_clip(app: AppHandle, state: State<'_, AppState>, content: String) -> CmdResult<()> {
    panel::hide(&app);
    crate::clipboard::set_string(&content);
    if !state.config.read().unwrap().clipboard_history {
        return Ok(());
    }
    // Bump it to the top of history immediately rather than waiting for the poller.
    let db = state.db.lock().unwrap();
    crate::clipboard::record(&db, &content, crate::frecency::now_secs())
}

#[tauri::command]
pub fn clear_clips(state: State<'_, AppState>) -> CmdResult<()> {
    let db = state.db.lock().unwrap();
    crate::clipboard::clear(&db)
}

/// Loupe: pixels around (`x`, `y`) on the loupe window, `size` points square, as raw
/// `[w][h][RGBA…]` bytes (binary IPC — no JSON for 80 KB of pixels per frame).
#[tauri::command]
pub fn loupe_capture(x: f64, y: f64, size: f64) -> CmdResult<tauri::ipc::Response> {
    crate::loupe::capture(x, y, size).map(tauri::ipc::Response::new)
}

/// Loupe: the pick (`hex` = `#RRGGBB`) or a cancel (`None`); hides the loupe either way.
#[tauri::command]
pub fn loupe_done(app: AppHandle, hex: Option<String>) -> CmdResult<()> {
    crate::loupe::hide(&app);
    if let Some(hex) = hex {
        let ok = hex.len() == 7
            && hex.starts_with('#')
            && hex[1..].chars().all(|c| c.is_ascii_hexdigit());
        if !ok {
            return Err(CmdError::Internal(format!("bad color: {hex}")));
        }
        crate::colorpicker::finish(&app, &hex.to_ascii_uppercase());
    }
    Ok(())
}

/// Copy-row Enter (inline math, emoji, `lorem`…): copy, and dismiss unless the
/// frontend wants to flash a confirmation first (`keep_open` — it hides itself).
#[tauri::command]
pub fn copy_text(app: AppHandle, text: String, keep_open: Option<bool>) -> CmdResult<()> {
    if !keep_open.unwrap_or(false) {
        panel::hide(&app);
    }
    crate::clipboard::set_string(&text);
    Ok(())
}

/// Save a new quicklink to config.json (the watcher picks it up and reindexes), then fetch
/// its favicon — the single user-initiated network touchpoint (DECISIONS 2026-08-09).
#[tauri::command]
pub fn add_quicklink(
    app: AppHandle,
    state: State<'_, AppState>,
    name: String,
    url: String,
    browser: Option<String>,
) -> CmdResult<()> {
    if name.trim().is_empty() {
        return Err(CmdError::Internal("quicklink needs a name".into()));
    }
    if !is_http_url(&url) {
        return Err(CmdError::Internal(format!("refusing non-http url: {url}")));
    }
    panel::hide(&app);

    let path = crate::config::config_path();
    let raw = std::fs::read_to_string(&path)?;
    let link = crate::config::Link {
        name: name.trim().to_string(),
        url: url.clone(),
        trigger: None,
        browser: browser.filter(|b| !b.trim().is_empty()),
    };
    // A parse error refuses: never write defaults over a hand-edited file.
    let cfg = crate::config::with_link(&raw, link).map_err(|e| {
        CmdError::Internal(format!(
            "{} is not valid JSON, quicklink not added: {e}",
            path.display()
        ))
    })?;
    crate::config::save(&cfg)?;

    // Favicon in the background; when it lands, re-annotate so the row gets its icon.
    let icon_dir = state.icon_dir.clone();
    let handle = app.clone();
    std::thread::spawn(move || {
        if crate::favicon::fetch(&url, &icon_dir).is_some() {
            crate::indexer::refresh(&handle);
        }
    });
    Ok(())
}

/// Settings window save: validate by type, write pretty JSON; the watcher hot-applies.
/// Granted to the settings window only (capabilities/settings.json).
#[tauri::command]
pub fn write_config(config: Config) -> CmdResult<()> {
    crate::config::save(&config)
}

/// What a panel write did. Mirrors `PanelWrite` in src/lib/config-write.ts.
#[derive(Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PanelWrite {
    /// The config now on disk: the file plus the keys the panel may set.
    pub config: Config,
    /// Set when this write turned the agents monitor on, which registers the Claude
    /// hook (Settings → Agents does the same with `hooks_install`).
    pub hooks: Option<crate::hooks::HooksStatus>,
    /// Why that registration failed; the config was written all the same.
    pub hooks_error: Option<String>,
}

/// The launcher panel's config writer (DECISIONS 2026-11-30): the theme panel, the
/// light/dark policy and first-launch setup. It takes a whole config but keeps only
/// the keys those screens own (`config::panel_merge`); anything else needs the
/// settings window's `write_config`.
#[tauri::command]
pub async fn panel_write_config(config: Config) -> CmdResult<PanelWrite> {
    let path = crate::config::config_path();
    let raw = std::fs::read_to_string(&path)?;
    let monitored = |c: &Config| c.agents.monitor;
    let was = serde_json::from_str::<Config>(&raw)
        .map(|c| monitored(&c))
        .unwrap_or(false);
    // A parse error refuses: never write defaults over a hand-edited file.
    let next = crate::config::panel_merge(&raw, &config).map_err(|e| {
        CmdError::Internal(format!(
            "{} is not valid JSON, nothing written: {e}",
            path.display()
        ))
    })?;
    crate::config::save(&next)?;
    let (hooks, hooks_error) = if monitored(&next) && !was {
        match crate::hooks::install() {
            Ok(status) => (Some(status), None),
            Err(e) => (None, Some(e.to_string())),
        }
    } else {
        (None, None)
    };
    Ok(PanelWrite {
        config: next,
        hooks,
        hooks_error,
    })
}

/// Open scuttler's editable surfaces from settings: the config file (default editor),
/// the scripts folder (Finder), or System Settings → Battery (the battery hover card's
/// click target — macOS owns power mode, we only report it). Validated enum — never an
/// arbitrary path across IPC.
#[tauri::command]
pub fn open_path(target: String) -> CmdResult<()> {
    let mut open = std::process::Command::new("open");
    match open_target(&target)? {
        OpenTarget::TextFile(path) => open.arg("-t").arg(path),
        OpenTarget::Dir(dir) => {
            std::fs::create_dir_all(&dir)?;
            open.arg(dir)
        }
        OpenTarget::File(path) => open.arg(path),
        OpenTarget::Link(link) => open.arg(link),
    };
    open.spawn()?;
    Ok(())
}

/// What an `open_path` target names. A closed table: the IPC argument picks a
/// row, it never becomes a path itself.
#[derive(Debug, PartialEq, Eq)]
enum OpenTarget {
    /// Opened with its default app.
    File(std::path::PathBuf),
    /// Opened in the default text editor (`open -t`).
    TextFile(std::path::PathBuf),
    /// Created when missing, then shown in Finder.
    Dir(std::path::PathBuf),
    /// A System Settings deep link.
    Link(String),
}

fn open_target(target: &str) -> CmdResult<OpenTarget> {
    Ok(match target {
        "config" => OpenTarget::File(crate::config::config_path()),
        // The unmanaged aerospace.toml (Settings → Desktop "edit"): in a text editor.
        "aerospace-toml" => OpenTarget::TextFile(crate::desktop::aerospace_toml_path()),
        "scripts" => OpenTarget::Dir(crate::scripts::scripts_dir()),
        "widgets" => OpenTarget::Dir(crate::widgets::widgets_dir()),
        "plugins" => OpenTarget::Dir(crate::plugins::plugins_dir()),
        // The same curated pane table the launcher indexes — one source of truth
        // for deep links, even for a one-off caller like the bar.
        "battery-settings" | "wifi-settings" => {
            let pane = if target == "battery-settings" {
                "Battery"
            } else {
                "Wi-Fi"
            };
            crate::settings_panes::SETTINGS_PANES
                .iter()
                .find(|(name, _)| *name == pane)
                .map(|(_, id)| OpenTarget::Link(crate::settings_panes::deep_link(id)))
                .ok_or_else(|| CmdError::Internal(format!("no {pane} settings pane")))?
        }
        // Focus mode wallpaper asks the user to grant this (invariant 1, DECISIONS
        // 2026-11-23); the pane is where they do it.
        "full-disk-access" => OpenTarget::Link(
            "x-apple.systempreferences:com.apple.preference.security?Privacy_AllFiles".into(),
        ),
        other => return Err(CmdError::Internal(format!("unknown open target: {other}"))),
    })
}

/// Open (or focus) the settings window.
#[tauri::command]
pub fn open_settings(app: AppHandle, tab: Option<String>) -> CmdResult<()> {
    crate::settings_window::open_tab(&app, tab.as_deref())
}

/// Summon the launcher straight into a panel (`usage`, `wifi`, …) — the bar's
/// click-through (DECISIONS 2026-08-27). `panel-shown` resets the prompt first;
/// `open-panel` then selects the tenant, exactly as typing its trigger would.
#[tauri::command]
pub fn open_panel(app: AppHandle, id: String) -> CmdResult<()> {
    use tauri::Emitter;
    crate::logbook::breadcrumb("panel", &format!("open_panel {id}"));
    crate::panel::show(&app);
    app.emit("open-panel", id)
        .map_err(|e| CmdError::Internal(e.to_string()))
}

// ---- Widgets (docs/WIDGETS.md, DECISIONS 2026-08-19) -----------------------

/// Settings → Menubar → Custom widgets → add: a picked file's bytes or a URL.
/// Async: a URL install is a network round-trip. Returns the widget id.
#[tauri::command]
pub async fn widget_install(source: crate::widgets::WidgetSource) -> CmdResult<String> {
    tauri::async_runtime::spawn_blocking(move || crate::widgets::install(source))
        .await
        .map_err(|e| CmdError::Internal(e.to_string()))?
        .map_err(CmdError::Internal)
}

/// Settings → Menubar → Custom widgets → remove: deletes the widget's file.
#[tauri::command]
pub fn widget_remove(id: String) -> CmdResult<()> {
    crate::widgets::remove(&id).map_err(CmdError::Internal)
}

/// Settings → Menubar → Custom widgets → tick: run a widget now (the same
/// as touching `triggers/widget.<id>`).
#[tauri::command]
pub fn widget_tick(id: String) {
    crate::widgets::poke(&id)
}

/// Settings → Widgets → configure → a secret setting: store (or clear with
/// null/empty) one Keychain value. The key must be one the widget's manifest
/// declares `secret` — plain settings go through `config.widgets`. With
/// `service`, the key belongs to that configured service (its type declares
/// it) and is stored under `widget/<id>/<service>/<KEY>` (DECISIONS 2026-11-27).
/// Plugins use it the same way: their services share `config.widgetServices`
/// (DECISIONS 2026-11-30).
#[tauri::command]
pub fn widget_secret_set(
    id: String,
    key: String,
    value: Option<String>,
    service: Option<String>,
    state: State<'_, AppState>,
) -> CmdResult<()> {
    if !crate::widgets::valid_id(&id) || !crate::widgets::valid_setting_key(&key) {
        return Err(CmdError::Internal(format!("bad widget secret {id}/{key}")));
    }
    let store_id = match service {
        Some(sid) => {
            let svc = configured_service(&state, &id, &sid)?;
            if !crate::widgets::service_declares_secret(&id, &svc, &key) {
                return Err(CmdError::Internal(format!(
                    "{id} service {sid} declares no secret {key}"
                )));
            }
            crate::widgets::service_secret_id(&id, &sid)
        }
        None => {
            if !crate::widgets::declares_secret(&id, &key)
                && !crate::plugins::declares_secret(&id, &key)
            {
                return Err(CmdError::Internal(format!("{id} declares no secret {key}")));
            }
            id.clone()
        }
    };
    crate::widget_secrets::set(&store_id, &key, value.as_deref().unwrap_or(""))
        .map_err(CmdError::Internal)?;
    crate::widgets::poke(&id);
    crate::plugins::poke(&id);
    Ok(())
}

/// The service `sid` of widget `id` as config holds it; an unknown one is an
/// error, so a secret is never written for a service that doesn't exist.
fn configured_service(
    state: &State<'_, AppState>,
    id: &str,
    sid: &str,
) -> CmdResult<crate::widgets::WidgetService> {
    if !crate::widgets::valid_id(sid) {
        return Err(CmdError::Internal(format!("bad service id {sid:?}")));
    }
    state
        .config
        .read()
        .map_err(|_| CmdError::Internal("config lock poisoned".into()))?
        .widget_services
        .get(id)
        .and_then(|list| list.iter().find(|s| s.id == sid).cloned())
        .ok_or_else(|| CmdError::Internal(format!("{id} has no service {sid}")))
}

/// Which of a widget's secret settings are set — never the values. With
/// `service`, that configured service's secrets instead.
#[tauri::command]
pub fn widget_secret_keys(
    id: String,
    service: Option<String>,
    state: State<'_, AppState>,
) -> CmdResult<Vec<String>> {
    if let Some(sid) = service {
        let svc = configured_service(&state, &id, &sid)?;
        return Ok(crate::widgets::service_secret_keys_present(&id, &svc));
    }
    if crate::plugins::has(&id) {
        return Ok(crate::plugins::secret_keys_present(&id));
    }
    Ok(crate::widgets::secret_keys_present(&id))
}

/// Start the widget's own sign-in (`<widget> auth`); progress arrives as
/// `widget-auth` events.
#[tauri::command]
pub fn widget_auth(app: AppHandle, id: String) -> CmdResult<()> {
    crate::widgets::auth(app, id).map_err(CmdError::Internal)
}

#[tauri::command]
pub fn widget_auth_cancel(id: String) {
    crate::widgets::auth_cancel(&id)
}

/// ⌥⏎ on an app: dismiss and reveal the bundle in Finder.
#[tauri::command]
pub fn reveal_item(app: AppHandle, path: String) -> CmdResult<()> {
    panel::hide(&app);
    Command::new("open").arg("-R").arg(&path).spawn()?;
    Ok(())
}

/// ⌥⏎ on a clip: delete it from history. Deliberately does NOT dismiss — list grooming.
#[tauri::command]
pub fn delete_clip(state: State<'_, AppState>, id: i64) -> CmdResult<()> {
    let db = state.db.lock().unwrap();
    crate::clipboard::delete(&db, id)
}

/// URL/quicklink/search Enter: dismiss and hand the URL to the default browser. Only real
/// URLs — this is not a general `open` proxy.
#[tauri::command]
pub fn open_url(app: AppHandle, url: String) -> CmdResult<()> {
    if !is_http_url(&url) {
        return Err(CmdError::Internal(format!("refusing non-http url: {url}")));
    }
    panel::hide(&app);
    Command::new("open").arg(&url).spawn()?;
    Ok(())
}

// ---- Screenshots panel (plans/done/screenshots-panel.md) ------------------

/// Every image in the screenshot folder, newest first. TS pages and filters.
#[tauri::command]
pub fn list_screenshots() -> CmdResult<Vec<crate::screenshots::Screenshot>> {
    Ok(crate::screenshots::list(&crate::screenshots::dir())?)
}

/// Thumbnail path for one screenshot (generated on first ask, cached by
/// path+mtime). Async so a slow decode never blocks the IPC thread; the
/// generator serialises itself.
#[tauri::command]
pub async fn screenshot_thumb(state: State<'_, AppState>, path: String) -> CmdResult<String> {
    let dir = state.thumb_dir.clone();
    let out = tauri::async_runtime::spawn_blocking(move || crate::screenshots::thumb(&dir, &path))
        .await
        .map_err(|e| CmdError::Internal(e.to_string()))??;
    Ok(out.to_string_lossy().into_owned())
}

/// Enter (copy: hide + file on the pasteboard, ⌘V is yours) or ⌘⇧Enter (open).
/// Reveal reuses `reveal_item`.
#[tauri::command]
pub fn screenshot_action(
    app: AppHandle,
    path: String,
    action: crate::screenshots::ScreenshotAction,
) -> CmdResult<()> {
    panel::hide(&app);
    match action {
        crate::screenshots::ScreenshotAction::Copy => crate::screenshots::copy_to_pasteboard(&path),
        crate::screenshots::ScreenshotAction::Open => crate::screenshots::open(&path),
    }
}

// ---- Plugins (docs/PLUGINS.md, DECISIONS 2026-08-27) -----------------------

/// Every plugin as the launcher and settings see it (in-memory read).
#[tauri::command]
pub fn plugins_list() -> Vec<crate::plugins::PluginState> {
    crate::plugins::snapshot()
}

/// One plugin's current state — the launcher's panel host polls this while a
/// plugin panel is open (the bar gets the same via the 1 Hz push).
#[tauri::command]
pub fn plugin_state(id: String) -> Option<crate::plugins::PluginState> {
    crate::plugins::get(&id)
}

/// The built `cell.js` / `panel.js` source for the webview loader
/// (src/plugins/loader.ts). Built by Rust with `bun build` on install/change.
#[tauri::command]
pub fn plugin_module(id: String, file: String) -> CmdResult<String> {
    crate::plugins::module_source(&id, &file).map_err(CmdError::Internal)
}

/// `host.send(message)` from a plugin's cell or panel: one JSON line on the
/// service's stdin, or a native provider's own handler (e.g. `updates`'
/// upgrade action, which needs the configured terminal).
#[tauri::command]
pub fn plugin_send(
    state: State<'_, AppState>,
    id: String,
    message: serde_json::Value,
) -> CmdResult<()> {
    let config = state.config.read().unwrap().clone();
    crate::plugins::send(&id, &message, &config).map_err(CmdError::Internal)
}

/// Settings → Plugins → install: `git clone` into the plugins dir. Async: a
/// network round-trip, user-initiated. Returns the plugin id.
#[tauri::command]
pub async fn plugin_install(url: String) -> CmdResult<String> {
    tauri::async_runtime::spawn_blocking(move || crate::plugins::install(&url))
        .await
        .map_err(|e| CmdError::Internal(e.to_string()))?
        .map_err(CmdError::Internal)
}

/// Settings → Plugins → remove: deletes a user plugin's directory.
#[tauri::command]
pub fn plugin_remove(id: String) -> CmdResult<()> {
    crate::plugins::remove(&id).map_err(CmdError::Internal)
}

/// Restart a plugin: service respawned, tick run now, UI rebuilt.
#[tauri::command]
pub fn plugin_restart(app: AppHandle, id: String) -> CmdResult<()> {
    crate::plugins::restart(&app, &id).map_err(CmdError::Internal)
}

/// The user's move on a declared permission that is not granted: make macOS
/// ask, or open the System Settings pane. Returns a line for the settings row.
#[tauri::command]
pub fn plugin_permission_fix(id: String, name: String) -> CmdResult<String> {
    crate::plugins::permission_fix(&id, &name).map_err(CmdError::Internal)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::indexer::ItemKind;

    fn item(name: &str) -> IndexItem {
        IndexItem {
            id: format!("/Applications/{name}.app"),
            name: name.into(),
            kind: ItemKind::App,
            path: format!("/Applications/{name}.app"),
            hint: String::new(),
            icon: None,
            aliases: Vec::new(),
            keywords: Vec::new(),
            browser: None,
        }
    }

    #[test]
    fn find_by_name_prefers_exact_over_prefix() {
        use crate::indexer::find_by_name;
        let index = vec![item("Codex"), item("Code"), item("Calendar")];
        assert_eq!(
            find_by_name(&index, "code").map(|i| i.name.as_str()),
            Some("Code")
        );
        assert_eq!(
            find_by_name(&index, "CODE").map(|i| i.name.as_str()),
            Some("Code")
        );
        // No exact match: the first prefix hit, in index order.
        assert_eq!(
            find_by_name(&index, "cal").map(|i| i.name.as_str()),
            Some("Calendar")
        );
        assert_eq!(
            find_by_name(&index, "cod").map(|i| i.name.as_str()),
            Some("Codex")
        );
        assert!(find_by_name(&index, "zed").is_none());
    }

    #[test]
    fn only_web_urls_reach_open() {
        assert!(is_http_url("https://scuttler.app"));
        assert!(is_http_url("http://localhost:3000"));
        for bad in [
            "file:///etc/passwd",
            "/Applications/Terminal.app",
            "javascript:alert(1)",
            "x-apple.systempreferences:com.apple.preference.security",
            "ftp://x",
            "-a Terminal",
            " https://leading-space",
            "",
        ] {
            assert!(!is_http_url(bad), "{bad}");
        }
    }

    #[test]
    fn open_target_is_a_closed_table() {
        assert!(matches!(open_target("config"), Ok(OpenTarget::File(_))));
        assert!(matches!(
            open_target("aerospace-toml"),
            Ok(OpenTarget::TextFile(_))
        ));
        for dir in ["scripts", "widgets", "plugins"] {
            assert!(matches!(open_target(dir), Ok(OpenTarget::Dir(_))), "{dir}");
        }
        for link in ["battery-settings", "wifi-settings", "full-disk-access"] {
            match open_target(link) {
                Ok(OpenTarget::Link(l)) => {
                    assert!(l.starts_with("x-apple.systempreferences:"), "{l}")
                }
                other => panic!("{link}: {other:?}"),
            }
        }
        // Anything else is refused, paths and URLs included: the argument is a
        // key, never a destination.
        for bad in [
            "",
            "/Applications/Terminal.app",
            "../config",
            "~/.ssh",
            "https://example.com",
            "Config",
        ] {
            assert!(open_target(bad).is_err(), "{bad}");
        }
    }
}
