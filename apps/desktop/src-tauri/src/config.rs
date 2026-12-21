use std::{fs, path::PathBuf, sync::mpsc, time::Duration};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};

use crate::error::{CmdError, CmdResult};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[allow(clippy::enum_variant_names)] // `TerminalApp` names Terminal.app; a rename to dodge the lint would confuse more
pub enum Terminal {
    #[serde(rename = "Ghostty")]
    Ghostty,
    #[serde(rename = "iTerm2")]
    ITerm2,
    #[serde(rename = "Terminal")]
    TerminalApp,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Link {
    pub name: String,
    pub url: String,
    /// Optional trigger word; with a `{query}` placeholder in `url` this becomes a
    /// Raycast-style quicklink (`yt cute otters ⏎`). Resolved frontend-side.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trigger: Option<String>,
    /// Open in a specific browser (app name for `open -a`); None = default browser.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub browser: Option<String>,
}

/// The bar: on by default since 2026-10-19 (install gets the bar and the launcher;
/// DECISIONS 2026-10-19). `enabled` hot-applies via the config watcher (no restart).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct BarConfig {
    pub enabled: bool,
    /// Hide the bar on a display while the frontmost app covers it edge to
    /// edge: a borderless-fullscreen game, a video (cover.rs, DECISIONS
    /// 2026-11-13). Hot-applies.
    pub hide_over_fullscreen: bool,
    /// Explicit alignment zones (2026-08-16, replacing the clock-anchored flat
    /// list): every module lives in left, center, or right, ordered within its
    /// zone. The clock is an ordinary module.
    pub layout: BarZones,
    /// Optional separate arrangement for notched displays — left and right
    /// only (the camera housing owns the center). None → derived from
    /// `layout` with center modules folded into the head of the right zone.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notched_layout: Option<BarZones>,
    /// Legacy flat lists (pre-zones), read once for migration, never written.
    #[serde(skip_serializing)]
    modules: Option<Vec<BarModule>>,
    #[serde(skip_serializing)]
    notched_modules: Option<Vec<BarModule>>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct BarZones {
    pub left: Vec<BarModule>,
    pub center: Vec<BarModule>,
    pub right: Vec<BarModule>,
}

impl BarConfig {
    /// Fold pre-zone configs (`modules` split at the clock anchor,
    /// `notchedModules`) into zones. Runs at load; the next write persists the
    /// migrated shape and drops the legacy keys.
    pub fn migrate_legacy(&mut self) {
        if let Some(flat) = self.modules.take() {
            // A missing `layout` key deserializes to the default zones
            // (struct-level serde default) — that's the "not customized yet"
            // sentinel the legacy list may overwrite.
            if self.layout == BarConfig::default().layout {
                self.layout = zones_from_flat(&flat);
            }
        }
        if let Some(flat) = self.notched_modules.take() {
            if self.notched_layout.is_none() {
                let z = zones_from_flat(&flat);
                self.notched_layout = Some(BarZones {
                    left: z.left,
                    center: Vec::new(),
                    right: [z.center, z.right].concat(),
                });
            }
        }
    }
}

/// Legacy order → zones: modules before `clock` sit left, `clock` centers,
/// the rest sit right (exactly the old renderer's split).
fn zones_from_flat(flat: &[BarModule]) -> BarZones {
    let clock_at = flat.iter().position(|m| m.id == "clock");
    match clock_at {
        Some(i) => BarZones {
            left: flat[..i].to_vec(),
            center: vec![flat[i].clone()],
            right: flat[i + 1..].to_vec(),
        },
        None => BarZones {
            left: flat.to_vec(),
            ..Default::default()
        },
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BarModule {
    pub id: String,
    pub enabled: bool,
}

// The full widget-id list lives TS-side (lib/config.ts BAR_MODULE_IDS) —
// only the renderer and settings normalize against it; Rust just stores zones.

impl Default for BarConfig {
    fn default() -> Self {
        let module = |id: &str| BarModule {
            id: id.into(),
            enabled: true,
        };
        // Mirrors `DEFAULT_BAR_LAYOUT` in apps/desktop/src/lib/config.ts, the one
        // source of the default arrangement (DECISIONS 2026-11-01). A fresh
        // config.json must render exactly what the TS default says, so the two
        // lists are pinned equal by `default_bar_layout_matches_the_ts_default`
        // here and `DEFAULT_BAR_LAYOUT ids` in lib/config.test.ts.
        Self {
            enabled: true,
            hide_over_fullscreen: true,
            layout: BarZones {
                left: ["workspaces", "agents", "frontApp"].map(module).to_vec(),
                center: vec![module("clock")],
                right: ["wifi", "awake", "plugin:usage", "battery"]
                    .map(module)
                    .to_vec(),
            },
            notched_layout: None,
            modules: None,
            notched_modules: None,
        }
    }
}

/// Plugins (docs/PLUGINS.md): which are switched off. Settings are shared with
/// widgets (`Config.widgets`, keyed by id) — one store for one contract.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct PluginsConfig {
    pub disabled: Vec<String>,
}

/// Agent integrations: local session monitoring and the usage monitor. All
/// off by default — a fresh install watches nothing and fetches nothing.
///
/// Credential access is a consent *capability*, not a source picker
/// (DECISIONS 2026-08-16): the user grants "may read the CLI's stored
/// credentials" per provider and the code owns source selection and fallback
/// order (usage.rs). An "own sign-in" capability can join later as another
/// boolean without reshaping config.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct AgentsConfig {
    /// Local agent session monitoring: socket listener, bar cells, `agents ⏎`.
    pub monitor: bool,
    /// Show idle (green) sessions in the bar; active states always show.
    pub show_idle: bool,
    /// Sessions silent this long are pruned from monitoring.
    pub prune_hours: u32,
    /// The `usage ⏎` token monitor (local journal aggregation).
    pub usage: bool,
    /// Agent mode: `?` converses with the user's own agent CLI (ask.rs).
    pub ask_mode: bool,
    /// Which CLI answers `?`: "claude" or "codex".
    pub ask_provider: String,
    /// May read Claude Code's stored credentials (keychain, then the
    /// credentials file) to fetch account limits. The keychain read goes via
    /// /usr/bin/security, so macOS shows its own consent prompt on first use.
    pub claude_creds: bool,
    /// May read the Codex CLI's `~/.codex/auth.json` to fetch account limits.
    pub codex_creds: bool,
    /// Overrides for discovered Claude accounts (`~/.claude`, `~/.claude-*`):
    /// rename or hide one. Discovery itself needs no config (usage.rs).
    pub claude_accounts: Vec<ClaudeAccountConfig>,
}

/// One `agents.claudeAccounts` entry, keyed by config dir (`~/` allowed).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ClaudeAccountConfig {
    pub dir: String,
    pub label: Option<String>,
    pub enabled: bool,
}

impl Default for ClaudeAccountConfig {
    fn default() -> Self {
        Self {
            dir: String::new(),
            label: None,
            enabled: true,
        }
    }
}

impl Default for AgentsConfig {
    fn default() -> Self {
        Self {
            monitor: false,
            show_idle: true,
            prune_hours: 12,
            usage: false,
            ask_mode: false,
            ask_provider: "claude".into(),
            claude_creds: false,
            codex_creds: false,
            claude_accounts: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Config {
    /// Which generation of defaults this file was written against (`migrate_defaults`).
    /// A file without the key predates 2026-10-19; a missing key on any other path
    /// (a Settings write) takes the current value.
    pub defaults_version: u32,
    /// The first-launch setup is still owed. Only a freshly created file says true
    /// (`load_or_create_at`); a missing key — every upgrader, a broken hand-edit's
    /// fallback — is false, so only a new install is walked through it. The webview
    /// clears it when setup applies or is put off; `setup ⏎` runs it again regardless.
    pub setup_pending: bool,
    /// Global summon hotkey, e.g. "Alt+Space".
    pub hotkey: String,
    /// Bang-mode target terminal.
    pub terminal: Terminal,
    /// Bang mode: open a new terminal window (true) or reuse the current session (false).
    pub bang_new_window: bool,
    /// Prompt sigil in launch mode.
    pub sigil: String,
    /// Prompt sigil in bang mode.
    pub bang_sigil: String,
    /// Register scuttler as a login item (a launcher that isn't running is furniture).
    pub launch_at_login: bool,
    /// Custom links: indexed like apps, Enter opens the URL in the default browser.
    pub links: Vec<Link>,
    /// Extra global hotkeys → item name to launch (e.g. "Cmd+Shift+S": "Safari").
    pub shortcuts: std::collections::HashMap<String, String>,
    /// Alfred-style dead-end fallback: opened when a query matches nothing. `{query}`
    /// placeholder, URL-encoded by the frontend.
    pub search_fallback: String,
    /// Opt-in: index browser bookmarks (Chrome-family + Safari) as results. Default off.
    pub index_bookmarks: bool,
    /// Record future copies in local history. Pausing preserves existing entries.
    pub clipboard_history: bool,
    /// Active theme: a built-in name (scuttler, dracula, terminal) or a key of `themes`.
    /// Resolution and the token model live frontend-side (src/lib/themes.ts).
    pub theme: String,
    /// User-defined themes: name → token overrides. Opaque to Rust; just persisted.
    pub themes: std::collections::HashMap<String, serde_json::Value>,
    /// The menubar-replacement bar (v0.5).
    pub bar: BarConfig,
    /// Agent monitoring + usage monitor (all off by default).
    pub agents: AgentsConfig,
    /// The desktop layer (v0.4): tiling via AeroSpace, JankyBorders, corner radius.
    /// Opaque to Rust — the shape and defaults live in `@scuttler/core/desktop`;
    /// desktop.rs only receives rendered bytes and argv.
    pub desktop: serde_json::Value,
    /// The machine rung (DECISIONS 2026-09-11): the bundled setup CLI on PATH and
    /// migrations at launch. Off by default — install gets the bar and launcher.
    pub machine: MachineConfig,
    /// The theme rung (DECISIONS 2026-09-11): render the active theme beyond the app's
    /// own windows — Ghostty, tmux, prompt, delta, Claude Code — and optionally flip
    /// macOS light/dark with it. Off by default; the app windows always theme.
    pub appearance: AppearanceConfig,
    /// `colorpicker` uses the scuttler loupe (2×, needs Screen Recording — the toggle
    /// is the only thing that ever asks) instead of Apple's permission-free sampler.
    /// Default off (invariant 1).
    pub color_loupe: bool,
    /// Loupe magnification (one screen point → N loupe points). Default 8 (Mitch,
    /// 2026-08-17, after seeing the real thing); the settings offer 2–8.
    pub color_loupe_zoom: u32,
    /// Loupe diameter in points (default 264, Mitch 2026-08-17).
    pub color_loupe_size: u32,
    /// Plain (non-secret) widget settings: widget id → KEY → value, as declared by
    /// each widget's manifest `settings` (docs/WIDGETS.md). Secrets never land here —
    /// they're in the Keychain (widget_secrets.rs). Delivered to the widget as env.
    pub widgets: std::collections::HashMap<String, std::collections::HashMap<String, String>>,
    /// Services the user added to widgets that declare them (manifest
    /// `services`): widget id → instances, in order. Secrets are Keychain-only
    /// (`widget/<widget>/<service>/<KEY>`); delivered as `SCUTTLER_SERVICES`.
    pub widget_services: std::collections::HashMap<String, Vec<crate::widgets::WidgetService>>,
    /// Plugins: disabled ids (docs/PLUGINS.md).
    pub plugins: PluginsConfig,
    /// The desktop picture (Settings → Wallpaper): a light and a dark image swapped
    /// with the theme. Off by default; off sets nothing (invariant 12).
    pub wallpaper: WallpaperConfig,
    /// Focus mode wallpaper: one image per macOS Focus, overriding the default
    /// while that Focus is on. Off by default; on is consent to read the Focus
    /// database, which needs Full Disk Access (invariant 1, DECISIONS 2026-11-23).
    pub focus_wallpaper: FocusWallpaperConfig,
    /// scuttler's own updates (selfupdate.rs, DECISIONS 2026-09-16).
    pub updates: UpdatesConfig,
    /// The scratchpad (`scratchpad ⏎`, DECISIONS 2026-12-15).
    pub scratchpad: ScratchpadConfig,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct ScratchpadConfig {
    /// A global hotkey that opens the scratchpad directly, e.g. "Alt+Space". None by
    /// default: until one is recorded nothing is registered, and `scratchpad ⏎` in the
    /// launcher is the way in.
    pub hotkey: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct UpdatesConfig {
    /// Ask GitHub Releases for the newest scuttler every 6 h and offer it in
    /// `updates ⏎`. The request carries nothing about the user (invariant 2); off
    /// means no request is ever made. Default on.
    pub check_self: bool,
}

impl Default for UpdatesConfig {
    fn default() -> Self {
        Self { check_self: true }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct MachineConfig {
    pub enabled: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct WallpaperConfig {
    pub enabled: bool,
    /// Image for the light half; `None` = the theme's own backgrounds.
    pub light: Option<String>,
    /// Image for the dark half; `None` = the theme's own backgrounds.
    pub dark: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct FocusWallpaperConfig {
    pub enabled: bool,
    /// Focus mode identifier (`com.apple.focus.work`) → image path.
    pub modes: std::collections::BTreeMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct AppearanceConfig {
    /// Render the theme into `~/.local/state/scuttler/current/theme/` and reload.
    pub everywhere: bool,
    /// Also set macOS light/dark from the theme's mode.
    pub macos: bool,
    /// Hot editors: VS Code/Cursor, Zed, Neovim, Helix, btop (theme_editors.rs). Off by
    /// default — it edits files outside our config.
    pub editors: bool,
    /// Reload a running Ghostty's config over AppleScript at theme set (one Automation
    /// consent, first time). Off by default — the OSC retint needs no consent.
    pub ghostty: bool,
    /// The policy — mode (system | light | dark) and the light/dark pair. Opaque to
    /// Rust: `@scuttler/core/appearance` owns the shape (and drops the keys 0.9
    /// retired, `schedule` and `focus`).
    #[serde(flatten)]
    pub policy: serde_json::Map<String, serde_json::Value>,
}

impl Default for AppearanceConfig {
    fn default() -> Self {
        Self {
            everywhere: false,
            macos: true,
            editors: false,
            ghostty: false,
            policy: serde_json::Map::new(),
        }
    }
}

impl Default for Config {
    fn default() -> Self {
        Self {
            defaults_version: DEFAULTS_VERSION,
            setup_pending: false,
            hotkey: "Alt+Space".into(),
            terminal: Terminal::Ghostty,
            bang_new_window: true,
            sigil: "❯".into(),
            bang_sigil: "$".into(),
            launch_at_login: true,
            links: Vec::new(),
            shortcuts: std::collections::HashMap::new(),
            search_fallback: "https://www.google.com/search?q={query}".into(),
            index_bookmarks: false,
            clipboard_history: true,
            theme: "scuttler".into(),
            themes: std::collections::HashMap::new(),
            bar: BarConfig::default(),
            agents: AgentsConfig::default(),
            desktop: serde_json::Value::Object(Default::default()),
            machine: MachineConfig::default(),
            updates: UpdatesConfig::default(),
            scratchpad: ScratchpadConfig::default(),
            appearance: AppearanceConfig::default(),
            color_loupe: false,
            color_loupe_zoom: 8,
            color_loupe_size: 264,
            widgets: std::collections::HashMap::new(),
            widget_services: std::collections::HashMap::new(),
            plugins: PluginsConfig::default(),
            wallpaper: WallpaperConfig::default(),
            focus_wallpaper: FocusWallpaperConfig::default(),
        }
    }
}

/// The current defaults generation. 2 (2026-10-19): the bar defaults on, Desktop tiling
/// off. Generation 1 is every file written before the key existed.
pub const DEFAULTS_VERSION: u32 = 2;

/// One-time, on load: a file from an older defaults generation gets the old effective
/// value written in for every key whose default flipped and that the user never set, so
/// an upgrade changes nothing (DECISIONS 2026-10-19). Returns whether `raw` changed.
/// Anything that isn't the expected shape is left alone.
pub fn migrate_defaults(raw: &mut serde_json::Value) -> bool {
    use serde_json::{json, Map, Value};
    let Some(root) = raw.as_object_mut() else {
        return false;
    };
    let version = root
        .get("defaultsVersion")
        .and_then(Value::as_u64)
        .unwrap_or(1);
    if version >= u64::from(DEFAULTS_VERSION) {
        return false;
    }
    // 1 → 2: bar was off, tiling was on.
    if let Some(bar) = root
        .entry("bar")
        .or_insert_with(|| Value::Object(Map::new()))
        .as_object_mut()
    {
        bar.entry("enabled").or_insert(json!(false));
    }
    if let Some(desktop) = root
        .entry("desktop")
        .or_insert_with(|| Value::Object(Map::new()))
        .as_object_mut()
    {
        if let Some(tiling) = desktop
            .entry("tiling")
            .or_insert_with(|| Value::Object(Map::new()))
            .as_object_mut()
        {
            tiling.entry("enabled").or_insert(json!(true));
        }
    }
    root.insert("defaultsVersion".into(), json!(DEFAULTS_VERSION));
    true
}

/// One-time, on load, once the jobs widget is installed: the github-actions and
/// vercel widgets it replaces hand over (DECISIONS 2026-11-27). Their bar slot
/// becomes one `widget:jobs` slot where the first of them sat, and each becomes
/// a jobs service: GitHub Actions keeps its pinned repos. Runs only while jobs
/// has no services, so it never touches a list the user made. Their old
/// `widgets` keys stay (adopt, never overwrite). Returns whether `raw` changed.
pub fn migrate_jobs_widget(raw: &mut serde_json::Value, jobs_installed: bool) -> bool {
    use serde_json::{json, Map, Value};
    const OLD: [&str; 2] = ["widget:github-actions", "widget:vercel"];
    if !jobs_installed {
        return false;
    }
    let Some(root) = raw.as_object_mut() else {
        return false;
    };
    if root
        .get("widgetServices")
        .and_then(|w| w.get("jobs"))
        .is_some()
    {
        return false;
    }
    let has_widget = |root: &Map<String, Value>, id: &str| {
        root.get("widgets")
            .and_then(Value::as_object)
            .is_some_and(|w| w.contains_key(id))
    };
    let mut in_layout = [false, false];
    for key in ["layout", "notchedLayout"] {
        let Some(zones) = root
            .get_mut("bar")
            .and_then(|b| b.get_mut(key))
            .and_then(Value::as_object_mut)
        else {
            continue;
        };
        let mut placed_here = false;
        for zone in zones.values_mut() {
            let Some(mods) = zone.as_array_mut() else {
                continue;
            };
            let mut out = Vec::with_capacity(mods.len());
            for m in mods.drain(..) {
                let id = m.get("id").and_then(Value::as_str).unwrap_or("");
                match OLD.iter().position(|o| *o == id) {
                    Some(i) => {
                        in_layout[i] = true;
                        let on = m.get("enabled").and_then(Value::as_bool).unwrap_or(true);
                        if !placed_here {
                            placed_here = true;
                            out.push(json!({ "id": "widget:jobs", "enabled": on }));
                        }
                    }
                    None => out.push(m),
                }
            }
            *mods = out;
        }
    }
    let github = in_layout[0] || has_widget(root, "github-actions");
    let vercel = in_layout[1] || has_widget(root, "vercel");
    if !github && !vercel {
        return false;
    }
    let repos = root
        .get("widgets")
        .and_then(|w| w.get("github-actions"))
        .and_then(|g| g.get("GITHUB_REPOS"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let mut services = Vec::new();
    if github {
        let values = if repos.is_empty() {
            json!({})
        } else {
            json!({ "GITHUB_REPOS": repos })
        };
        services.push(json!({
            "id": "github", "type": "github", "label": "GitHub Actions", "values": values
        }));
    }
    if vercel {
        services.push(json!({
            "id": "vercel", "type": "vercel", "label": "Vercel", "values": {}
        }));
    }
    let all = root.entry("widgetServices").or_insert_with(|| json!({}));
    if let Some(map) = all.as_object_mut() {
        map.insert("jobs".into(), Value::Array(services));
    }
    true
}

/// One-time, on load, once the arr widget is installed: each app whose URL is
/// in `widgets.arr` becomes a service named after it (id = type, so its API
/// key is found under the old Keychain item and copied forward, widgets.rs
/// `service_secret`). Runs only while arr has no services; the old keys stay.
/// Returns whether `raw` changed.
pub fn migrate_arr_services(raw: &mut serde_json::Value, arr_installed: bool) -> bool {
    use serde_json::{json, Value};
    const APPS: [(&str, &str); 4] = [
        ("radarr", "Radarr"),
        ("sonarr", "Sonarr"),
        ("prowlarr", "Prowlarr"),
        ("bazarr", "Bazarr"),
    ];
    if !arr_installed {
        return false;
    }
    let Some(root) = raw.as_object_mut() else {
        return false;
    };
    if root
        .get("widgetServices")
        .and_then(|w| w.get("arr"))
        .is_some()
    {
        return false;
    }
    let Some(flat) = root
        .get("widgets")
        .and_then(|w| w.get("arr"))
        .and_then(Value::as_object)
        .cloned()
    else {
        return false;
    };
    let services: Vec<Value> = APPS
        .iter()
        .filter_map(|(id, name)| {
            let key = format!("{}_URL", id.to_ascii_uppercase());
            let url = flat
                .get(&key)
                .and_then(Value::as_str)
                .filter(|u| !u.trim().is_empty())?;
            Some(json!({ "id": id, "type": id, "label": name, "values": { key: url } }))
        })
        .collect();
    if services.is_empty() {
        return false;
    }
    if let Some(map) = root
        .entry("widgetServices")
        .or_insert_with(|| json!({}))
        .as_object_mut()
    {
        map.insert("arr".into(), Value::Array(services));
    }
    true
}

pub fn config_dir() -> PathBuf {
    // ~/.config/scuttler — XDG-style, deliberate: a terminal-nerd path, not ~/Library.
    // Briefly ~/.launcharr on 2026-08-10, reversed same day (see DECISIONS); migrate_home
    // brings any dir at the old spot back. ~/.config/launcharr → ~/.config/scuttler is
    // rename.rs (2026-09-11) and runs first.
    dirs::home_dir()
        .unwrap_or_else(|| PathBuf::from("/tmp"))
        .join(".config")
        .join("scuttler")
}

/// `~/.local/state/scuttler` (XDG_STATE_HOME honoured): the manifest, the agents
/// socket, and the rendered current theme live here — shared with the setup CLI.
pub fn state_dir() -> PathBuf {
    std::env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| {
            dirs::home_dir()
                .unwrap_or_else(|| PathBuf::from("/tmp"))
                .join(".local/state")
        })
        .join("scuttler")
}

pub fn config_path() -> PathBuf {
    config_dir().join("config.json")
}

fn legacy_config_dir() -> PathBuf {
    dirs::home_dir()
        .unwrap_or_else(|| PathBuf::from("/tmp"))
        .join(".launcharr")
}

/// One-shot home migration: rename `old` to `new` when `new` doesn't exist yet. Atomic on
/// the same volume; a no-op on fresh installs and already-migrated homes. Returns whether
/// a move happened.
pub fn migrate_home(old: &std::path::Path, new: &std::path::Path) -> std::io::Result<bool> {
    if new.exists() || !old.exists() {
        return Ok(false);
    }
    fs::rename(old, new)?;
    Ok(true)
}

/// The one config writer: pretty JSON to a temp file beside `config.json`, then rename
/// over it, so a crash or a concurrent reader never sees a half-written file.
pub fn save(config: &Config) -> CmdResult<()> {
    save_at(&config_path(), config)
}

fn save_at(path: &std::path::Path, config: &Config) -> CmdResult<()> {
    let json = serde_json::to_string_pretty(config)
        .map_err(|e| CmdError::Internal(format!("config serialise failed: {e}")))?;
    write_json_at(path, json)
}

fn write_json_at(path: &std::path::Path, json: String) -> CmdResult<()> {
    let dir = path
        .parent()
        .ok_or_else(|| CmdError::Internal(format!("{} has no parent dir", path.display())))?;
    fs::create_dir_all(dir)?;
    let tmp = path.with_extension(format!("json.tmp-{}", std::process::id()));
    let written = fs::write(&tmp, json).and_then(|()| fs::rename(&tmp, path));
    if written.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    Ok(written?)
}

/// Parse `raw` strictly and append `link`. A malformed file is an error, never defaults:
/// the caller must not write anything back over a user's hand-edit.
pub fn with_link(raw: &str, link: Link) -> Result<Config, serde_json::Error> {
    let mut cfg: Config = serde_json::from_str(raw)?;
    cfg.links.push(link);
    Ok(cfg)
}

/// What the launcher panel may write (`panel_write_config`, DECISIONS 2026-11-30):
/// `raw` is the file on disk, `proposed` the config the panel wants. Only the keys the
/// panel's own screens set are taken from `proposed`: the theme and its appearance
/// policy (the theme panel, the light/dark policy), and first-launch setup's answers
/// (hotkey, bar, agents monitor and limits, the theme rung, tiling, and clearing
/// `setupPending`). Every other key stays as the file has it, so the whole-config
/// writer is the settings window's alone. A malformed file is an error, never defaults.
pub fn panel_merge(raw: &str, proposed: &Config) -> Result<Config, serde_json::Error> {
    let mut next: Config = serde_json::from_str(raw)?;
    next.theme = proposed.theme.clone();
    next.appearance.policy = proposed.appearance.policy.clone();
    next.appearance.everywhere = proposed.appearance.everywhere;
    next.appearance.editors = proposed.appearance.editors;
    next.hotkey = proposed.hotkey.clone();
    next.bar.enabled = proposed.bar.enabled;
    next.agents.monitor = proposed.agents.monitor;
    next.agents.usage = proposed.agents.usage;
    next.agents.claude_creds = proposed.agents.claude_creds;
    // Setup can be finished or put off from the panel, never re-armed.
    next.setup_pending = next.setup_pending && proposed.setup_pending;
    // `desktop` is opaque here (core owns its shape): move the one switch, leave the rest.
    let tiling = |c: &Config| {
        c.desktop
            .pointer("/tiling/enabled")
            .and_then(serde_json::Value::as_bool)
    };
    if let Some(enabled) = tiling(proposed).filter(|e| Some(*e) != tiling(&next)) {
        set_tiling_enabled(&mut next.desktop, enabled);
    }
    Ok(next)
}

/// `desktop.tiling.enabled = enabled`, creating either object when the file has none.
fn set_tiling_enabled(desktop: &mut serde_json::Value, enabled: bool) {
    use serde_json::{Map, Value};
    if !desktop.is_object() {
        *desktop = Value::Object(Map::new());
    }
    let Some(root) = desktop.as_object_mut() else {
        return;
    };
    let tiling = root
        .entry("tiling")
        .or_insert_with(|| Value::Object(Map::new()));
    if !tiling.is_object() {
        *tiling = Value::Object(Map::new());
    }
    if let Some(tiling) = tiling.as_object_mut() {
        tiling.insert("enabled".into(), Value::Bool(enabled));
    }
}

/// Load the config, writing the default file on first run so it's discoverable/editable.
/// The bool is true when this call created the file — i.e. this is a first run.
pub fn load_or_create() -> CmdResult<(Config, bool)> {
    if let Err(e) = migrate_home(&legacy_config_dir(), &config_dir()) {
        // Don't brick startup over a failed move; the old path simply stays put and a
        // fresh default is created at the new one.
        eprintln!("scuttler: home migration failed: {e}");
    }
    load_or_create_at(&config_path())
}

fn load_or_create_at(path: &std::path::Path) -> CmdResult<(Config, bool)> {
    if !path.exists() {
        let default = Config {
            setup_pending: true,
            ..Config::default()
        };
        save_at(path, &default)?;
        return Ok((default, true));
    }
    let raw = fs::read_to_string(path)?;
    // A broken hand-edit must not brick the launcher: fall back to defaults —
    // but say so, or a typo silently reverts every setting (found 2026-08-15).
    // Nothing is written back on that path.
    let parsed = serde_json::from_str::<serde_json::Value>(&raw).and_then(|mut value| {
        let jobs_installed = crate::widgets::installed("jobs");
        let arr_installed = crate::widgets::installed("arr");
        let migrated = migrate_defaults(&mut value)
            | migrate_jobs_widget(&mut value, jobs_installed)
            | migrate_arr_services(&mut value, arr_installed);
        let cfg = Config::deserialize(&value)?;
        Ok((cfg, migrated.then_some(value)))
    });
    let mut parsed = match parsed {
        Ok((cfg, migrated)) => {
            if let Some(value) = migrated {
                // Write the user's own file back with the pinned keys added, not the
                // full serialised Config: an upgrade shouldn't reformat a hand-edit.
                if let Ok(json) = serde_json::to_string_pretty(&value) {
                    if let Err(e) = write_json_at(path, json) {
                        eprintln!("[scuttler] defaults migration not saved: {e}");
                    }
                }
            }
            cfg
        }
        Err(e) => {
            eprintln!("[scuttler] config.json unreadable, using defaults: {e}");
            Config::default()
        }
    };
    parsed.bar.migrate_legacy();
    Ok((parsed, false))
}

/// Watch ~/.config/scuttler for edits; reload, re-register the hotkey, notify the frontend.
pub fn watch(app: AppHandle) {
    std::thread::spawn(move || {
        use notify::{RecursiveMode, Watcher};
        let (tx, rx) = mpsc::channel();
        let mut watcher = match notify::recommended_watcher(tx) {
            Ok(w) => w,
            Err(e) => {
                eprintln!("[scuttler] config watcher failed: {e}");
                return;
            }
        };
        if let Err(e) = watcher.watch(&config_dir(), RecursiveMode::NonRecursive) {
            eprintln!("[scuttler] config watch failed: {e}");
            return;
        }
        loop {
            if rx.recv().is_err() {
                return;
            }
            // Debounce editor save bursts.
            while rx.recv_timeout(Duration::from_millis(300)).is_ok() {}
            match load_or_create() {
                Ok((new_config, _)) => {
                    let old = {
                        let state = app.state::<crate::AppState>();
                        let mut cfg = state.config.write().unwrap();
                        let old = cfg.clone();
                        *cfg = new_config.clone();
                        old
                    };
                    if old.hotkey != new_config.hotkey
                        || old.shortcuts != new_config.shortcuts
                        || old.scratchpad != new_config.scratchpad
                    {
                        crate::shortcut::sync(&app, &new_config);
                    }
                    if old.launch_at_login != new_config.launch_at_login {
                        crate::apply_launch_at_login(&app, new_config.launch_at_login);
                    }
                    if old.links != new_config.links
                        || old.index_bookmarks != new_config.index_bookmarks
                    {
                        crate::indexer::refresh(&app);
                    }
                    crate::clipboard::configure(&app, new_config.clipboard_history);
                    crate::agents::configure(&new_config.agents);
                    crate::appearance::configure(new_config.focus_wallpaper.enabled);
                    crate::usage::configure(&new_config.agents);
                    crate::selfupdate::configure(&new_config.updates);
                    crate::updates::configure(
                        !new_config.plugins.disabled.iter().any(|id| id == "updates"),
                    );
                    crate::plugins::configure(&app, &new_config.plugins.disabled);
                    if old.bar.enabled != new_config.bar.enabled {
                        crate::bar::set_enabled(&app, new_config.bar.enabled);
                    }
                    if old.bar.hide_over_fullscreen != new_config.bar.hide_over_fullscreen {
                        crate::bar::set_hide_over_fullscreen(
                            &app,
                            new_config.bar.hide_over_fullscreen,
                        );
                    }
                    let _ = app.emit("config-changed", &new_config);
                }
                Err(e) => eprintln!("[scuttler] config reload failed: {e}"),
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_config_round_trips() {
        let json = serde_json::to_string(&Config::default()).unwrap();
        let back: Config = serde_json::from_str(&json).unwrap();
        assert_eq!(back.hotkey, "Alt+Space");
        assert_eq!(back.terminal, Terminal::Ghostty);
        assert!(back.bang_new_window);
    }

    /// A config as the panel would send it: `raw` with `edit` applied to its JSON.
    fn proposed(raw: &str, edit: impl FnOnce(&mut serde_json::Value)) -> Config {
        let cfg: Config = serde_json::from_str(raw).unwrap();
        let mut value = serde_json::to_value(cfg).unwrap();
        edit(&mut value);
        serde_json::from_value(value).unwrap()
    }

    fn json(cfg: &Config) -> serde_json::Value {
        serde_json::to_value(cfg).unwrap()
    }

    #[test]
    fn panel_merge_takes_the_theme_and_its_policy() {
        let raw = r#"{"theme":"scuttler","appearance":{"mode":"system","light":"a","dark":"b"}}"#;
        let want = proposed(raw, |v| {
            v["theme"] = "dracula".into();
            v["appearance"]["dark"] = "dracula".into();
        });
        let out = panel_merge(raw, &want).unwrap();
        assert_eq!(out.theme, "dracula");
        assert_eq!(json(&out)["appearance"]["dark"], "dracula");
        assert_eq!(json(&out)["appearance"]["light"], "a");
    }

    #[test]
    fn panel_merge_takes_setup_answers() {
        let raw = r#"{"setupPending":true,"desktop":{"tiling":{"enabled":false,"gaps":4}}}"#;
        let want = proposed(raw, |v| {
            v["setupPending"] = false.into();
            v["hotkey"] = "Cmd+Space".into();
            v["bar"]["enabled"] = true.into();
            v["agents"]["monitor"] = true.into();
            v["agents"]["usage"] = true.into();
            v["agents"]["claudeCreds"] = true.into();
            v["appearance"]["everywhere"] = true.into();
            v["appearance"]["editors"] = true.into();
            v["desktop"]["tiling"]["enabled"] = true.into();
        });
        let out = panel_merge(raw, &want).unwrap();
        assert!(!out.setup_pending);
        assert_eq!(out.hotkey, "Cmd+Space");
        assert!(out.bar.enabled && out.agents.monitor && out.agents.usage);
        assert!(out.agents.claude_creds && out.appearance.everywhere && out.appearance.editors);
        assert_eq!(
            out.desktop,
            serde_json::json!({"tiling":{"enabled":true,"gaps":4}})
        );
    }

    #[test]
    fn panel_merge_ignores_every_consent_key_the_panel_has_no_screen_for() {
        let raw = r#"{"plugins":{"disabled":["x"]},"desktop":{"borders":{"enabled":false}}}"#;
        let before = json(&serde_json::from_str::<Config>(raw).unwrap());
        let want = proposed(raw, |v| {
            v["colorLoupe"] = true.into();
            v["machine"]["enabled"] = true.into();
            v["focusWallpaper"]["enabled"] = true.into();
            v["wallpaper"]["enabled"] = true.into();
            v["appearance"]["ghostty"] = true.into();
            v["appearance"]["macos"] = false.into();
            v["agents"]["codexCreds"] = true.into();
            v["agents"]["askMode"] = true.into();
            v["updates"]["checkSelf"] = false.into();
            v["indexBookmarks"] = true.into();
            v["launchAtLogin"] = false.into();
            v["terminal"] = "iTerm2".into();
            v["plugins"]["disabled"] = serde_json::json!([]);
            v["widgets"] = serde_json::json!({"w":{"K":"v"}});
            v["links"] = serde_json::json!([{"name":"n","url":"https://n.test"}]);
            v["shortcuts"] = serde_json::json!({"Cmd+K":"Safari"});
            v["desktop"]["borders"]["enabled"] = true.into();
        });
        assert_eq!(json(&panel_merge(raw, &want).unwrap()), before);
    }

    #[test]
    fn panel_merge_never_rearms_setup() {
        let want = proposed("{}", |v| v["setupPending"] = true.into());
        assert!(!panel_merge("{}", &want).unwrap().setup_pending);
    }

    #[test]
    fn panel_merge_creates_the_tiling_switch_when_the_file_has_no_desktop() {
        let want = proposed("{}", |v| {
            v["desktop"] = serde_json::json!({"tiling":{"enabled":true,"managed":true}});
        });
        let out = panel_merge("{}", &want).unwrap();
        assert_eq!(out.desktop, serde_json::json!({"tiling":{"enabled":true}}));
    }

    #[test]
    fn panel_merge_refuses_a_malformed_file() {
        assert!(panel_merge("{ not json", &Config::default()).is_err());
    }

    fn link(name: &str) -> Link {
        Link {
            name: name.into(),
            url: format!("https://{name}.test"),
            trigger: None,
            browser: None,
        }
    }

    #[test]
    fn with_link_appends_and_keeps_existing() {
        let raw = r#"{"hotkey":"Cmd+Space","links":[{"name":"a","url":"https://a.test"}]}"#;
        let cfg = with_link(raw, link("b")).unwrap();
        assert_eq!(cfg.hotkey, "Cmd+Space");
        let names: Vec<_> = cfg.links.iter().map(|l| l.name.as_str()).collect();
        assert_eq!(names, ["a", "b"]);
    }

    #[test]
    fn with_link_refuses_malformed_json() {
        assert!(with_link(r#"{"hotkey": "Cmd+Space",,}"#, link("b")).is_err());
        assert!(with_link("", link("b")).is_err());
    }

    #[test]
    fn clipboard_recording_can_be_paused_without_changing_old_configs() {
        assert!(
            serde_json::from_str::<Config>("{}")
                .unwrap()
                .clipboard_history
        );
        assert!(
            !serde_json::from_str::<Config>(r#"{"clipboardHistory":false}"#)
                .unwrap()
                .clipboard_history
        );
    }

    #[test]
    fn save_writes_valid_json_and_leaves_no_temp() {
        let dir = std::env::temp_dir().join(format!("scuttler-save-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let path = dir.join("nested").join("config.json");
        let mut cfg = Config {
            hotkey: "Cmd+Space".into(),
            ..Config::default()
        };
        save_at(&path, &cfg).unwrap();
        cfg.links.push(link("a"));
        save_at(&path, &cfg).unwrap(); // overwrite goes through rename too
        let back: Config = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(back.hotkey, "Cmd+Space");
        assert_eq!(back.links.len(), 1);
        let entries: Vec<_> = fs::read_dir(path.parent().unwrap()).unwrap().collect();
        assert_eq!(entries.len(), 1, "only config.json remains");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn partial_config_fills_defaults() {
        let cfg: Config = serde_json::from_str(r#"{"hotkey":"Cmd+Space"}"#).unwrap();
        assert_eq!(cfg.hotkey, "Cmd+Space");
        assert_eq!(cfg.sigil, "❯");
        assert_eq!(cfg.terminal, Terminal::Ghostty);
    }

    #[test]
    fn theme_fields_default_and_parse() {
        let cfg: Config = serde_json::from_str("{}").unwrap();
        assert_eq!(cfg.theme, "scuttler");
        assert!(cfg.themes.is_empty());
        let cfg: Config =
            serde_json::from_str(r##"{"theme":"dracula","themes":{"mine":{"accent":"#f00"}}}"##)
                .unwrap();
        assert_eq!(cfg.theme, "dracula");
        assert!(cfg.themes.contains_key("mine"));
    }

    #[test]
    fn default_bar_layout_matches_the_ts_default() {
        // The same three lists as DEFAULT_BAR_LAYOUT (lib/config.ts); change both.
        fn ids(zone: &[BarModule]) -> Vec<&str> {
            zone.iter().map(|m| m.id.as_str()).collect()
        }
        let layout = BarConfig::default().layout;
        assert_eq!(ids(&layout.left), ["workspaces", "agents", "frontApp"]);
        assert_eq!(ids(&layout.center), ["clock"]);
        assert_eq!(
            ids(&layout.right),
            ["wifi", "awake", "plugin:usage", "battery"]
        );
        assert!(layout
            .left
            .iter()
            .chain(&layout.center)
            .chain(&layout.right)
            .all(|m| m.enabled));
    }

    #[test]
    fn legacy_bar_modules_migrate_to_zones_split_at_clock() {
        let mut cfg: Config = serde_json::from_str(
            r#"{"bar":{"enabled":true,
                "modules":[
                    {"id":"agents","enabled":true},
                    {"id":"clock","enabled":true},
                    {"id":"battery","enabled":false}],
                "notchedModules":[
                    {"id":"clock","enabled":true},
                    {"id":"battery","enabled":true}]}}"#,
        )
        .unwrap();
        cfg.bar.migrate_legacy();
        assert_eq!(cfg.bar.layout.left[0].id, "agents");
        assert_eq!(cfg.bar.layout.center[0].id, "clock");
        assert_eq!(cfg.bar.layout.right[0].id, "battery");
        assert!(!cfg.bar.layout.right[0].enabled);
        // Migrated config no longer serializes legacy keys.
        let out = serde_json::to_string(&cfg).unwrap();
        assert!(!out.contains("\"modules\""));
        // Notched folds center into the head of right — no center zone.
        let notched = cfg.bar.notched_layout.unwrap();
        assert!(notched.left.is_empty() && notched.center.is_empty());
        assert_eq!(notched.right[0].id, "clock");
        assert_eq!(notched.right[1].id, "battery");
    }

    fn temp_config(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("scuttler-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir.join("config.json")
    }

    fn file_json(path: &std::path::Path) -> serde_json::Value {
        serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap()
    }

    #[test]
    fn fresh_install_gets_the_bar_and_no_tiling() {
        let path = temp_config("fresh");
        let (cfg, first_run) = load_or_create_at(&path).unwrap();
        assert!(first_run);
        assert!(cfg.bar.enabled);
        let file = file_json(&path);
        assert_eq!(file["defaultsVersion"], DEFAULTS_VERSION);
        assert_eq!(file["bar"]["enabled"], true);
        // Tiling isn't pinned: the TS default (off) applies, so no aerospace.toml.
        assert!(file["desktop"].get("tiling").is_none());
        // A second launch is not an upgrade: nothing gets pinned.
        let (again, first_run) = load_or_create_at(&path).unwrap();
        assert!(!first_run && again.bar.enabled);
        assert!(file_json(&path)["desktop"].get("tiling").is_none());
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn upgrade_pins_the_old_effective_defaults_once() {
        let path = temp_config("upgrade");
        // A pre-2026-10-19 file that never set either key.
        fs::write(
            &path,
            r#"{"hotkey":"Cmd+Space","desktop":{"borders":{"enabled":true}}}"#,
        )
        .unwrap();
        let (cfg, first_run) = load_or_create_at(&path).unwrap();
        assert!(!first_run);
        assert!(!cfg.bar.enabled, "bar stays off for an upgrader");
        assert_eq!(cfg.hotkey, "Cmd+Space");
        let file = file_json(&path);
        assert_eq!(file["bar"]["enabled"], false);
        assert_eq!(file["desktop"]["tiling"]["enabled"], true);
        assert_eq!(file["desktop"]["borders"]["enabled"], true);
        assert_eq!(file["defaultsVersion"], DEFAULTS_VERSION);
        // Only the pinned keys are added; the hand-edit isn't expanded to every field.
        assert!(file.get("sigil").is_none());
        // One-time: an upgrader who then turns the bar on keeps it on.
        let mut on = file.clone();
        on["bar"]["enabled"] = true.into();
        fs::write(&path, serde_json::to_string(&on).unwrap()).unwrap();
        let (cfg, _) = load_or_create_at(&path).unwrap();
        assert!(cfg.bar.enabled);
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn jobs_takes_over_the_github_and_vercel_slots_once() {
        let mut raw = serde_json::json!({
            "bar": { "layout": {
                "left": [],
                "center": [],
                "right": [
                    { "id": "wifi", "enabled": true },
                    { "id": "widget:github-actions", "enabled": true },
                    { "id": "widget:trmnl", "enabled": true },
                    { "id": "widget:vercel", "enabled": false }
                ]
            }},
            "widgets": { "github-actions": { "GITHUB_REPOS": "a/b, c/d" } }
        });
        assert!(
            !migrate_jobs_widget(&mut raw.clone(), false),
            "not before jobs is installed"
        );
        assert!(migrate_jobs_widget(&mut raw, true));
        let right: Vec<&str> = raw["bar"]["layout"]["right"]
            .as_array()
            .unwrap()
            .iter()
            .map(|m| m["id"].as_str().unwrap())
            .collect();
        assert_eq!(right, ["wifi", "widget:jobs", "widget:trmnl"]);
        let jobs = &raw["widgetServices"]["jobs"];
        assert_eq!(jobs[0]["type"], "github");
        assert_eq!(jobs[0]["values"]["GITHUB_REPOS"], "a/b, c/d");
        assert_eq!(jobs[1]["type"], "vercel");
        assert_eq!(raw["widgets"]["github-actions"]["GITHUB_REPOS"], "a/b, c/d");
        let cfg = Config::deserialize(&raw).unwrap();
        assert_eq!(cfg.widget_services["jobs"].len(), 2);
        assert!(
            !migrate_jobs_widget(&mut raw, true),
            "second pass is a no-op"
        );
    }

    #[test]
    fn jobs_migration_leaves_a_config_without_the_old_widgets_alone() {
        let mut raw = serde_json::json!({ "bar": { "layout": { "right": [] } } });
        assert!(!migrate_jobs_widget(&mut raw, true));
        assert!(raw.get("widgetServices").is_none());
    }

    #[test]
    fn arr_apps_become_services_once() {
        let mut raw = serde_json::json!({
            "widgets": { "arr": {
                "RADARR_URL": "http://beebee:7878",
                "SONARR_URL": "",
                "BAZARR_URL": "http://beebee:6767",
                "PIPELINE_STATUS_URL": "http://p"
            }}
        });
        assert!(!migrate_arr_services(&mut raw.clone(), false));
        assert!(migrate_arr_services(&mut raw, true));
        let arr = raw["widgetServices"]["arr"].as_array().unwrap();
        let ids: Vec<&str> = arr.iter().map(|s| s["id"].as_str().unwrap()).collect();
        assert_eq!(ids, ["radarr", "bazarr"]);
        assert_eq!(arr[0]["values"]["RADARR_URL"], "http://beebee:7878");
        assert_eq!(raw["widgets"]["arr"]["PIPELINE_STATUS_URL"], "http://p");
        assert!(
            !migrate_arr_services(&mut raw, true),
            "second pass is a no-op"
        );
    }

    #[test]
    fn upgrade_keeps_explicit_values() {
        let mut raw = serde_json::json!({
            "bar": {"enabled": true},
            "desktop": {"tiling": {"enabled": false, "managed": false}}
        });
        assert!(migrate_defaults(&mut raw));
        assert_eq!(raw["bar"]["enabled"], true);
        assert_eq!(raw["desktop"]["tiling"]["enabled"], false);
        assert!(!migrate_defaults(&mut raw), "second pass is a no-op");
    }

    #[test]
    fn unreadable_config_is_not_migrated_or_written() {
        let path = temp_config("broken");
        fs::write(&path, r#"{"hotkey": "Cmd+Space",,}"#).unwrap();
        let (cfg, _) = load_or_create_at(&path).unwrap();
        assert_eq!(cfg.hotkey, "Alt+Space");
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            r#"{"hotkey": "Cmd+Space",,}"#
        );
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn only_a_fresh_install_is_offered_setup() {
        let path = temp_config("setup-fresh");
        let (cfg, _) = load_or_create_at(&path).unwrap();
        assert!(cfg.setup_pending);
        assert_eq!(file_json(&path)["setupPending"], true);
        fs::remove_dir_all(path.parent().unwrap()).unwrap();

        let path = temp_config("setup-upgrade");
        fs::write(&path, r#"{"hotkey":"Cmd+Space"}"#).unwrap();
        let (cfg, _) = load_or_create_at(&path).unwrap();
        assert!(!cfg.setup_pending, "an upgrader never sees setup");
        fs::remove_dir_all(path.parent().unwrap()).unwrap();

        let path = temp_config("setup-broken");
        fs::write(&path, "{,}").unwrap();
        let (cfg, _) = load_or_create_at(&path).unwrap();
        assert!(!cfg.setup_pending, "a broken hand-edit is not a first run");
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn a_settings_write_without_the_key_is_current() {
        // write_config deserialises whatever the webview sends; a missing key must not
        // look like an old file and re-pin tiling on the next load.
        let cfg: Config = serde_json::from_str(r#"{"bar":{"enabled":true}}"#).unwrap();
        assert_eq!(cfg.defaults_version, DEFAULTS_VERSION);
    }

    #[test]
    fn migrate_home_moves_once_and_only_when_target_absent() {
        let base = std::env::temp_dir().join(format!("scuttler-mig-{}", std::process::id()));
        let old = base.join("old");
        let new = base.join("new");
        fs::create_dir_all(old.join("scripts")).unwrap();
        fs::write(old.join("config.json"), "{}").unwrap();

        assert!(migrate_home(&old, &new).unwrap());
        assert!(new.join("config.json").exists());
        assert!(new.join("scripts").is_dir());
        assert!(!old.exists());

        // Idempotent: nothing left to move, and an existing target is never clobbered.
        assert!(!migrate_home(&old, &new).unwrap());
        fs::create_dir_all(&old).unwrap();
        assert!(!migrate_home(&old, &new).unwrap());
        assert!(old.exists());

        fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn terminal_serializes_as_product_names() {
        assert_eq!(
            serde_json::to_string(&Terminal::Ghostty).unwrap(),
            r#""Ghostty""#
        );
        assert_eq!(
            serde_json::to_string(&Terminal::ITerm2).unwrap(),
            r#""iTerm2""#
        );
        assert_eq!(
            serde_json::to_string(&Terminal::TerminalApp).unwrap(),
            r#""Terminal""#
        );
    }
}
