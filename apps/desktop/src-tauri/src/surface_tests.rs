//! The webview's reach, held to what `docs/DECISIONS.md` (2026-11-30) records: the
//! Content-Security-Policy every window is served with. These read the real files,
//! so loosening one fails here before it ships.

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
