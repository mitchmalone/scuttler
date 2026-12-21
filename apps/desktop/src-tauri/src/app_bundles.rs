//! Two things the updates panel's superseded rows ask of an app bundle
//! (DECISIONS 2026-12-03): is it running, and move it to the Trash. AppKit
//! and Foundation only module (the AGENTS rule); both calls are objc2's safe
//! bindings, documented thread-safe, so the callers' worker threads use them
//! directly.
//!
//! Nothing here quits or kills an app: a running app is reported, and the
//! row asks the user to quit it (invariant 13: no alert either). The Trash is
//! `NSFileManager.trashItem`, the move Finder makes, so the bundle can be put
//! back; nothing is ever unlinked.

use objc2_app_kit::{NSRunningApplication, NSWorkspace};
use objc2_foundation::{NSFileManager, NSString, NSURL};

/// A bundle path as both LaunchServices and Spotlight would spell it: no
/// firmlink prefix, no trailing slash.
fn plain(path: &str) -> &str {
    let path = path.strip_prefix("/System/Volumes/Data").unwrap_or(path);
    path.strip_suffix('/').unwrap_or(path)
}

/// Whether the app at `path` is running now. With a bundle id only that id's
/// instances are looked at; either way the instance must be the bundle at
/// `path`, so the App Store's Xcode running does not make Xcode-beta "running".
/// An instance that reports no bundle URL counts: better to ask the user to
/// quit than to remove an app from under itself.
pub fn is_running(bundle_id: Option<&str>, path: &str) -> bool {
    let apps = match bundle_id {
        Some(id) => {
            NSRunningApplication::runningApplicationsWithBundleIdentifier(&NSString::from_str(id))
        }
        None => NSWorkspace::sharedWorkspace().runningApplications(),
    };
    apps.iter().any(|app| match app.bundleURL() {
        Some(url) => url
            .path()
            .is_some_and(|p| plain(&p.to_string()) == plain(path)),
        None => bundle_id.is_some(),
    })
}

/// Move the bundle at `path` to the user's Trash. Err carries the system's
/// own words (no permission, no such file).
pub fn trash(path: &str) -> Result<(), String> {
    let url = NSURL::fileURLWithPath(&NSString::from_str(path));
    NSFileManager::defaultManager()
        .trashItemAtURL_resultingItemURL_error(&url, None)
        .map_err(|e| e.localizedDescription().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_compare_without_the_firmlink_prefix_or_a_trailing_slash() {
        assert_eq!(
            plain("/System/Volumes/Data/Applications/Pages.app/"),
            "/Applications/Pages.app"
        );
        assert_eq!(plain("/Applications/Pages.app"), "/Applications/Pages.app");
    }

    #[test]
    fn an_app_that_is_not_there_is_not_running() {
        assert!(!is_running(None, "/Applications/No Such App.app"));
        assert!(!is_running(
            Some("app.scuttler.test.no-such-bundle"),
            "/Applications/No Such App.app"
        ));
    }

    #[test]
    fn trashing_a_missing_path_is_an_error_with_words() {
        let err = trash("/private/tmp/scuttler-no-such-bundle.app").unwrap_err();
        assert!(!err.is_empty());
    }

    /// At the Mac: `cargo test --lib app_bundles -- --ignored`. Puts a file
    /// in the Trash for real, so it is not part of the gate.
    #[test]
    #[ignore]
    fn a_file_goes_to_the_trash_not_away() {
        let path = std::env::temp_dir().join(format!("scuttler-trash-{}", std::process::id()));
        std::fs::write(&path, "trash me").unwrap();
        trash(path.to_str().unwrap()).unwrap();
        assert!(!path.exists());
    }
}
