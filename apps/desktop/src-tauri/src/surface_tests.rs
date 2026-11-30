//! The webview's reach, held to what `docs/DECISIONS.md` (2026-11-30) records: the
//! Content-Security-Policy every window is served with, and which window may call
//! which command. These read the real files, so loosening one fails here before it
//! ships.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;

fn conf() -> Value {
    serde_json::from_str(include_str!("../tauri.conf.json")).expect("tauri.conf.json parses")
}

fn csp() -> serde_json::Map<String, Value> {
    conf()["app"]["security"]["csp"]
        .as_object()
        .expect("csp is a directive map, never null")
        .clone()
}

fn sources(directive: &str) -> Vec<String> {
    csp()
        .get(directive)
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("csp has no {directive}"))
        .split_whitespace()
        .map(str::to_owned)
        .collect()
}

#[test]
fn csp_denies_by_default() {
    assert_eq!(sources("default-src"), ["'none'"]);
}

#[test]
fn csp_scripts_are_the_bundle_and_plugin_blobs_only() {
    // 'self' is the Vite bundle; blob: is how a plugin's built cell.js / panel.js is
    // imported (src/plugins/loader.ts). Nothing inline, nothing evaluated, no host.
    assert_eq!(sources("script-src"), ["'self'", "blob:"]);
}

#[test]
fn csp_never_allows_inline_eval_or_a_network_host() {
    for (directive, value) in csp() {
        let value = value.as_str().expect("each directive is one string");
        for source in value.split_whitespace() {
            assert!(
                !source.starts_with("'unsafe-"),
                "{directive} allows {source}"
            );
            assert!(
                !source.contains('*') && !source.starts_with("http") && !source.starts_with("ws"),
                "{directive} reaches the network through {source}"
            );
        }
    }
}

#[test]
fn csp_connects_to_ipc_and_the_bundle_only() {
    assert_eq!(sources("connect-src"), ["'self'", "ipc:"]);
}

#[test]
fn csp_images_are_the_bundle_the_asset_protocol_and_data_uris() {
    assert_eq!(sources("img-src"), ["'self'", "asset:", "data:"]);
}

#[test]
fn csp_styles_are_the_bundle_only() {
    assert_eq!(sources("style-src"), ["'self'"]);
}

#[test]
fn asset_protocol_serves_icons_and_thumbnails_only() {
    let scope = &conf()["app"]["security"]["assetProtocol"]["scope"];
    assert_eq!(
        scope,
        &serde_json::json!(["$APPDATA/icons/**", "$APPDATA/thumbs/**"])
    );
}

// ---- the capability split ---------------------------------------------------
//
// Any file under `permissions/` gives the app an ACL manifest, and from then on
// Tauri refuses every app command a window's capability does not name. One
// permission per window kind, one capability granting it.

/// (kind, window label, permission file, capability file).
const WINDOWS: [(&str, &str, &str, &str); 4] = [
    (
        "panel",
        "main",
        include_str!("../permissions/panel.json"),
        include_str!("../capabilities/panel.json"),
    ),
    (
        "bar",
        "bar-*",
        include_str!("../permissions/bar.json"),
        include_str!("../capabilities/bar.json"),
    ),
    (
        "settings",
        "settings",
        include_str!("../permissions/settings.json"),
        include_str!("../capabilities/settings.json"),
    ),
    (
        "loupe",
        "loupe",
        include_str!("../permissions/loupe.json"),
        include_str!("../capabilities/loupe.json"),
    ),
];

/// Commands that change what the user consented to, or install, remove or store
/// something on a click: the settings window's alone (DECISIONS 2026-11-30).
const SETTINGS_ONLY: [&str; 21] = [
    "write_config",
    "setup_run",
    "hooks_install",
    "plugin_install",
    "plugin_remove",
    "plugin_permission_fix",
    "widget_install",
    "widget_remove",
    "widget_tick",
    "widget_secret_set",
    "widget_secret_keys",
    "widget_auth",
    "widget_auth_cancel",
    "theme_install",
    "theme_update",
    "theme_remove",
    "desktop_install",
    "desktop_adopt",
    "desktop_toml",
    "desktop_corner_radius",
    "wallpaper_pick",
];

/// Registered, called by no window, so granted to none.
const UNGRANTED: [&str; 1] = ["reindex"];

/// Every command in `generate_handler!`, read from lib.rs itself.
fn registered() -> BTreeSet<String> {
    let lib = include_str!("lib.rs");
    let start = lib
        .find("generate_handler![")
        .expect("lib.rs registers commands");
    let list = &lib[start..];
    let list = &list[..list.find("])").expect("the handler list closes")];
    list.lines()
        .skip(1)
        .filter_map(|line| line.trim().trim_end_matches(',').rsplit("::").next())
        .filter(|name| !name.is_empty())
        .map(str::to_owned)
        .collect()
}

/// Window kind → the commands its permission allows.
fn granted() -> BTreeMap<&'static str, BTreeSet<String>> {
    WINDOWS
        .iter()
        .map(|(kind, _, permission, _)| {
            let file: Value = serde_json::from_str(permission).expect("permission file parses");
            let entry = &file["permission"][0];
            assert_eq!(entry["identifier"], format!("window-{kind}"));
            assert_eq!(entry["commands"]["deny"], serde_json::json!([]));
            let allow = entry["commands"]["allow"]
                .as_array()
                .expect("allow is a list")
                .iter()
                .map(|c| c.as_str().expect("a command name").to_owned())
                .collect();
            (*kind, allow)
        })
        .collect()
}

#[test]
fn each_capability_grants_its_own_window_its_own_permission() {
    for (kind, window, _, capability) in WINDOWS {
        let cap: Value = serde_json::from_str(capability).expect("capability file parses");
        assert_eq!(cap["windows"], serde_json::json!([window]), "{kind}");
        assert_eq!(
            cap["permissions"],
            serde_json::json!(["core:default", format!("window-{kind}")]),
            "{kind}"
        );
        assert!(
            cap.get("remote").is_none(),
            "{kind} reaches a remote origin"
        );
    }
}

#[test]
fn every_registered_command_is_granted_somewhere_and_nothing_else_is() {
    let granted: BTreeSet<String> = granted().into_values().flatten().collect();
    let mut expected = registered();
    assert_eq!(expected.len(), 85, "the count DECISIONS records");
    for name in UNGRANTED {
        assert!(expected.remove(name), "{name} is no longer registered");
    }
    assert_eq!(granted, expected);
}

#[test]
fn consent_changing_commands_belong_to_the_settings_window_alone() {
    let granted = granted();
    for name in SETTINGS_ONLY {
        assert!(granted["settings"].contains(name), "settings lost {name}");
        for kind in ["panel", "bar", "loupe"] {
            assert!(!granted[kind].contains(name), "{kind} can call {name}");
        }
    }
}

#[test]
fn windows_that_load_plugin_code_hold_the_scoped_writer_at_most() {
    let granted = granted();
    assert!(granted["panel"].contains("panel_write_config"));
    assert!(!granted["bar"].contains("panel_write_config"));
    assert!(!granted["settings"].contains("panel_write_config"));
    assert_eq!(
        granted["loupe"],
        BTreeSet::from(["loupe_capture".to_owned(), "loupe_done".to_owned()])
    );
}
