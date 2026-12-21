use std::{
    fs,
    path::{Path, PathBuf},
    sync::mpsc,
    time::Duration,
};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};

use crate::settings_panes;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ItemKind {
    App,
    Settings,
    Scuttler,
    Link,
    Command,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IndexItem {
    /// Stable identity: app bundle path, `settings:<pane-id>`, or `scuttler:<action>`.
    pub id: String,
    pub name: String,
    pub kind: ItemKind,
    /// What launching opens: bundle path or deep link. Informational for internal items.
    pub path: String,
    /// Dimmed hint column in the results list.
    pub hint: String,
    /// Absolute path to a cached PNG icon, when one exists.
    pub icon: Option<String>,
    /// Curated synonyms the fuzzy matcher may match against (the *alias* role).
    pub aliases: Vec<String>,
    /// Derived search-only hints — bundle id tail, `CFBundleName`, executable — that
    /// only count at a word start (the *keyword* role; `@scuttler/core/ranking`).
    /// Absent for anything but apps.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub keywords: Vec<String>,
    /// Links only: open in this browser (`open -a`); None = default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub browser: Option<String>,
}

/// What launching an item does, decided without touching the OS. Both the launcher's
/// Enter (`commands::execute`) and a custom shortcut (`commands::launch_by_name`) go
/// through this, so a hotkey on a row does exactly what Enter on it does.
#[derive(Debug, PartialEq, Eq)]
pub enum Launch<'a> {
    /// `open` the bundle path, deep link or URL; links may name a browser (`open -a`).
    Open {
        target: &'a str,
        browser: Option<&'a str>,
    },
    /// A system command by slug (`system_commands.rs`).
    Command(&'a str),
    /// A built-in `scuttler — …` action by name (`scuttler:<action>`).
    Scuttler(&'a str),
}

impl IndexItem {
    pub fn launch(&self) -> Launch<'_> {
        match self.kind {
            ItemKind::Command => Launch::Command(self.id.trim_start_matches("cmd:")),
            ItemKind::Scuttler => Launch::Scuttler(self.id.trim_start_matches("scuttler:")),
            ItemKind::Link => Launch::Open {
                target: &self.path,
                browser: self.browser.as_deref(),
            },
            ItemKind::App | ItemKind::Settings => Launch::Open {
                target: &self.path,
                browser: None,
            },
        }
    }
}

/// The custom-shortcut lookup: exact case-insensitive name match first, then prefix.
pub fn find_by_name<'a>(index: &'a [IndexItem], name: &str) -> Option<&'a IndexItem> {
    let needle = name.to_lowercase();
    index
        .iter()
        .find(|i| i.name.to_lowercase() == needle)
        .or_else(|| {
            index
                .iter()
                .find(|i| i.name.to_lowercase().starts_with(&needle))
        })
}

const APP_DIRS: &[&str] = &[
    "/Applications",
    "/Applications/Utilities",
    "/System/Applications",
    "/System/Applications/Utilities",
];

pub fn scan(links: &[crate::config::Link], include_bookmarks: bool) -> Vec<IndexItem> {
    let mut items: Vec<IndexItem> = Vec::with_capacity(300);

    let mut dirs: Vec<PathBuf> = APP_DIRS.iter().map(PathBuf::from).collect();
    if let Some(home) = dirs::home_dir() {
        dirs.push(home.join("Applications"));
    }
    for dir in dirs {
        scan_dir(&dir, 0, &mut items);
    }

    // De-dup by path (e.g. /Applications/Utilities is scanned via both its parent and itself).
    items.sort_by(|a, b| a.id.cmp(&b.id));
    items.dedup_by(|a, b| a.id == b.id);

    for (name, pane_id) in settings_panes::SETTINGS_PANES {
        items.push(IndexItem {
            id: format!("settings:{pane_id}"),
            name: (*name).to_string(),
            kind: ItemKind::Settings,
            path: settings_panes::deep_link(pane_id),
            hint: "settings".into(),
            icon: None,
            aliases: vec!["settings".into(), "preferences".into()],
            keywords: Vec::new(),
            browser: None,
        });
    }

    // System commands: sleep displays and friends (see system_commands.rs).
    for cmd in crate::system_commands::SYSTEM_COMMANDS {
        items.push(IndexItem {
            id: format!("cmd:{}", cmd.slug),
            name: cmd.name.to_string(),
            kind: ItemKind::Command,
            path: String::new(),
            hint: "command".into(),
            icon: None,
            aliases: cmd.aliases.split(' ').map(String::from).collect(),
            keywords: Vec::new(),
            browser: None,
        });
    }

    // Custom links from config: first-class results that open in the browser.
    for link in links {
        items.push(IndexItem {
            id: format!("link:{}", link.url),
            name: link.name.clone(),
            kind: ItemKind::Link,
            path: link.url.clone(),
            hint: "link".into(),
            icon: None,
            aliases: Vec::new(),
            keywords: Vec::new(),
            browser: link.browser.clone(),
        });
    }

    // Browser bookmarks, strictly opt-in (default off — see DECISIONS 2026-08-09).
    if include_bookmarks {
        for bookmark in crate::bookmarks::collect() {
            items.push(IndexItem {
                id: format!("bookmark:{}", bookmark.url),
                name: bookmark.name,
                kind: ItemKind::Link,
                path: bookmark.url,
                hint: "bookmark".into(),
                icon: None,
                aliases: Vec::new(),
                keywords: Vec::new(),
                browser: None,
            });
        }
        // Bookmarks may repeat across browsers/profiles; ids collide → dedupe again.
        items.sort_by(|a, b| a.id.cmp(&b.id));
        items.dedup_by(|a, b| a.id == b.id);
    }

    // scuttler self-indexes (PRD §4.5): the prompt is the preferences UI.
    for (action, name, alias) in [
        (
            "settings",
            "scuttler — Settings",
            "settings preferences options",
        ),
        ("reindex", "scuttler — Reindex apps", "reindex"),
        (
            "colorpicker",
            "Color Picker",
            "colorpicker color picker eyedropper hex sample",
        ),
        (
            "config",
            "scuttler — Open config",
            "config settings preferences",
        ),
        (
            "theme",
            "scuttler — Theme switcher",
            "theme themes appearance switcher colors colours",
        ),
        (
            "wallpaper",
            "scuttler — Next wallpaper",
            "wallpaper background desktop picture next",
        ),
        ("quit", "scuttler — Quit", "quit exit"),
    ] {
        items.push(IndexItem {
            id: format!("scuttler:{action}"),
            name: name.into(),
            kind: ItemKind::Scuttler,
            path: String::new(),
            hint: "scuttler".into(),
            icon: None,
            aliases: alias.split(' ').map(String::from).collect(),
            keywords: Vec::new(),
            browser: None,
        });
    }

    items
}

/// Words that name a technology rather than the app — as a keyword they'd make
/// `elec` find every Electron app. Kept short; the corpus pins the rest.
const GENERIC_KEYWORDS: &[&str] = &[
    "electron",
    "node",
    "java",
    "python",
    "helper",
    "launcher",
    "app",
    "desktop",
    "macos",
    "mac",
    "native",
    "extension",
    "main",
    "utility",
    "client",
    "bootstrapper",
    "macsys",
    "shortcuts",
];

/// The keyword role for an app (`@scuttler/core/ranking`, DECISIONS 2026-09-16):
/// the bundle id's tail (`VSCode`), `CFBundleName` (`Code`) and the executable
/// (`Resolve`), each kept only when it says something the display name doesn't —
/// not equal to it, not contained in it, not a generic word, not a number, not a
/// duplicate. Same rule as `packages/core/src/corpus.json`'s generator.
pub fn keywords_for(
    name: &str,
    bundle_id: &str,
    bundle_name: &str,
    executable: &str,
) -> Vec<String> {
    let lname = name.to_lowercase();
    let mut seen: Vec<String> = vec![lname.clone()];
    let mut out = Vec::new();
    let tail = bundle_id.rsplit('.').next().unwrap_or("");
    for candidate in [tail, bundle_name, executable] {
        let k = candidate.trim();
        let lk = k.to_lowercase();
        if k.chars().count() < 3 || k.chars().all(|c| c.is_ascii_digit()) {
            continue;
        }
        if GENERIC_KEYWORDS.contains(&lk.as_str()) || lname.contains(&lk) {
            continue;
        }
        if seen.contains(&lk) {
            continue;
        }
        seen.push(lk);
        out.push(k.to_string());
    }
    out
}

/// The three plist strings the keyword role is derived from; empty on any failure —
/// a bundle without a readable plist still indexes by its file name.
fn bundle_strings(app: &Path) -> (String, String, String) {
    let Ok(value) = plist::Value::from_file(app.join("Contents/Info.plist")) else {
        return Default::default();
    };
    let Some(dict) = value.as_dictionary() else {
        return Default::default();
    };
    let get = |key: &str| {
        dict.get(key)
            .and_then(|v| v.as_string())
            .unwrap_or("")
            .to_string()
    };
    (
        get("CFBundleIdentifier"),
        get("CFBundleName"),
        get("CFBundleExecutable"),
    )
}

fn scan_dir(dir: &Path, depth: u8, items: &mut Vec<IndexItem>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Some(file_name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if file_name.starts_with('.') {
            continue;
        }
        if file_name.ends_with(".app") {
            let name = file_name.trim_end_matches(".app").to_string();
            let (bundle_id, bundle_name, executable) = bundle_strings(&path);
            let keywords = keywords_for(&name, &bundle_id, &bundle_name, &executable);
            items.push(IndexItem {
                id: path.to_string_lossy().into_owned(),
                name,
                kind: ItemKind::App,
                path: path.to_string_lossy().into_owned(),
                hint: "app".into(),
                icon: None,
                aliases: Vec::new(),
                keywords,
                browser: None,
            });
        } else if depth < 1 && path.is_dir() {
            // One level of vendor folders (Adobe …, Utilities) is enough.
            scan_dir(&path, depth + 1, items);
        }
    }
}

/// Rescan, publish to state, notify the frontend, then top up missing icons.
pub fn refresh(app: &AppHandle) {
    let state = app.state::<crate::AppState>();
    let (links, include_bookmarks) = {
        let cfg = state.config.read().unwrap();
        (cfg.links.clone(), cfg.index_bookmarks)
    };
    let mut items = scan(&links, include_bookmarks);
    crate::icons::annotate_cached(&mut items, &state.icon_dir);
    *state.index.write().unwrap() = items;
    let _ = app.emit("index-updated", ());
    crate::icons::extract_missing(app.clone());
}

/// Initial scan plus an FSEvents watch on the app directories.
pub fn start(app: AppHandle) {
    std::thread::spawn(move || {
        refresh(&app);

        use notify::{RecursiveMode, Watcher};
        let (tx, rx) = mpsc::channel();
        let mut watcher = match notify::recommended_watcher(tx) {
            Ok(w) => w,
            Err(e) => {
                eprintln!("[scuttler] app watcher failed: {e}");
                return;
            }
        };
        let mut dirs: Vec<PathBuf> = APP_DIRS.iter().map(PathBuf::from).collect();
        if let Some(home) = dirs::home_dir() {
            dirs.push(home.join("Applications"));
        }
        for dir in dirs {
            if dir.exists() {
                // NonRecursive: we only care about .app bundles appearing/disappearing.
                let _ = watcher.watch(&dir, RecursiveMode::NonRecursive);
            }
        }
        loop {
            if rx.recv().is_err() {
                return;
            }
            // Installs write many events; settle before rescanning.
            while rx.recv_timeout(Duration::from_millis(500)).is_ok() {}
            refresh(&app);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keywords_say_only_what_the_name_does_not() {
        assert_eq!(
            keywords_for("Visual Studio Code", "com.microsoft.VSCode", "Code", "Code"),
            vec!["VSCode"] // `Code` is inside the name already
        );
        assert_eq!(
            keywords_for("Calendar", "com.apple.iCal", "Calendar", "Calendar"),
            vec!["iCal"]
        );
        // Equal to or inside the name: nothing new.
        assert!(keywords_for(
            "Google Chrome",
            "com.google.Chrome",
            "Chrome",
            "Google Chrome"
        )
        .is_empty());
        assert!(keywords_for("Ghostty", "com.mitchellh.ghostty", "Ghostty", "ghostty").is_empty());
        // Generic, numeric, short and duplicate candidates are dropped.
        assert!(keywords_for("Figma", "com.figma.Desktop", "Figma", "Figma").is_empty());
        assert!(keywords_for(
            "Screens 5",
            "com.edovia.screens.5",
            "Screens 5",
            "Screens 5"
        )
        .is_empty());
        assert_eq!(
            keywords_for("iTerm", "com.googlecode.iterm2", "iTerm2", "iTerm2"),
            vec!["iterm2"]
        );
        // An unreadable plist indexes by file name alone.
        assert!(keywords_for("Thing", "", "", "").is_empty());
    }

    #[test]
    fn scan_is_inside_the_index_budget_with_keywords() {
        // Product budget (AGENTS.md): ~300 apps in < 500 ms on a dev Mac. This wall
        // clock also runs under `cargo test` on a loaded GitHub Actions macOS runner.
        // A healthy scan there took 772 ms for 94 apps on 2026-11-06 and failed
        // `ms < 500`. 5 s still rejects a scan that does real work per file, with
        // room for that runner to get slower.
        let t = std::time::Instant::now();
        let items = scan(&[], false);
        let apps = items.iter().filter(|i| i.kind == ItemKind::App).count();
        let ms = t.elapsed().as_millis();
        eprintln!("[scuttler perf] index scan: {apps} apps in {ms} ms");
        assert!(
            ms < 5_000,
            "scan took {ms} ms for {apps} apps (budget 5000 ms)"
        );
        assert!(items
            .iter()
            .any(|i| i.kind == ItemKind::App && !i.keywords.is_empty()));
    }

    #[test]
    fn scan_finds_apps_and_settings_and_self() {
        let items = scan(&[], false);
        // Any Mac has Safari and Finder-adjacent system apps.
        assert!(items.iter().any(|i| i.kind == ItemKind::App));
        assert!(items
            .iter()
            .any(|i| i.name == "Bluetooth" && i.kind == ItemKind::Settings));
        assert!(items.iter().any(|i| i.id == "scuttler:quit"));
    }

    #[test]
    fn scan_has_no_duplicate_ids() {
        let items = scan(&[], false);
        let mut ids: Vec<_> = items.iter().map(|i| &i.id).collect();
        let before = ids.len();
        ids.sort();
        ids.dedup();
        assert_eq!(before, ids.len());
    }

    fn item(id: &str, name: &str, kind: ItemKind, path: &str, browser: Option<&str>) -> IndexItem {
        IndexItem {
            id: id.into(),
            name: name.into(),
            kind,
            path: path.into(),
            hint: String::new(),
            icon: None,
            aliases: Vec::new(),
            keywords: Vec::new(),
            browser: browser.map(String::from),
        }
    }

    #[test]
    fn a_builtin_row_launches_its_action_not_its_empty_path() {
        let row = item(
            "scuttler:settings",
            "scuttler — Settings",
            ItemKind::Scuttler,
            "",
            None,
        );
        assert_eq!(row.launch(), Launch::Scuttler("settings"));
        let cmd = item(
            "cmd:sleep-displays",
            "Sleep Displays",
            ItemKind::Command,
            "",
            None,
        );
        assert_eq!(cmd.launch(), Launch::Command("sleep-displays"));
    }

    #[test]
    fn a_link_launches_in_its_browser() {
        let link = item(
            "link:https://x.test",
            "X",
            ItemKind::Link,
            "https://x.test",
            Some("Firefox"),
        );
        assert_eq!(
            link.launch(),
            Launch::Open {
                target: "https://x.test",
                browser: Some("Firefox"),
            }
        );
        let app = item(
            "/Applications/Foo.app",
            "Foo",
            ItemKind::App,
            "/Applications/Foo.app",
            None,
        );
        assert_eq!(
            app.launch(),
            Launch::Open {
                target: "/Applications/Foo.app",
                browser: None,
            }
        );
    }

    #[test]
    fn find_by_name_prefers_exact_then_prefix_case_insensitive() {
        let index = vec![
            item(
                "scuttler:settings",
                "scuttler — Settings",
                ItemKind::Scuttler,
                "",
                None,
            ),
            item("a", "Safari Technology Preview", ItemKind::App, "/a", None),
            item("b", "Safari", ItemKind::App, "/b", None),
        ];
        assert_eq!(
            find_by_name(&index, "safari").map(|i| i.id.as_str()),
            Some("b")
        );
        assert_eq!(
            find_by_name(&index, "Safari Tech").map(|i| i.id.as_str()),
            Some("a")
        );
        assert_eq!(
            find_by_name(&index, "SCUTTLER — SETTINGS").map(|i| i.id.as_str()),
            Some("scuttler:settings")
        );
        assert!(find_by_name(&index, "nope").is_none());
    }
}
