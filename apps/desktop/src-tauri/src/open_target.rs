//! What an `open` action may hand to `/usr/bin/open` (DECISIONS 2026-11-30).
//!
//! The action's value comes from a script's output, a widget's JSON (often built
//! from a network response) or a plugin's `host.open`, and `open` will run whatever
//! LaunchServices makes of it: a custom URL scheme starts its handler, an app
//! launches, a `.command` runs in Terminal. So the value is one of two things: an
//! http(s) URL for the browser, or an existing file or folder that opening does not
//! execute. Pure but for the filesystem reads; `commands::script_action` does the
//! spawn.

use std::path::{Path, PathBuf};

/// A value that passed: exactly what goes to `open` as its one argument.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OpenTarget {
    /// An http(s) URL, as given.
    Url(String),
    /// An existing file or folder, symlinks resolved.
    Path(PathBuf),
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum OpenRefused {
    #[error("{0} is neither an http(s) URL nor an absolute path")]
    NotUrlOrPath(String),
    #[error("{0} does not exist")]
    Missing(String),
    #[error("{0} is a program, and opening it would run it")]
    Executable(String),
}

/// Folders that are a program (or load one) when opened.
const BUNDLE_EXTENSIONS: [&str; 12] = [
    "app",
    "action",
    "bundle",
    "kext",
    "osax",
    "plugin",
    "prefpane",
    "qlgenerator",
    "saver",
    "service",
    "wdgt",
    "workflow",
];

/// Files that run, install or redirect when opened, whatever their mode bits:
/// Terminal runs `.command`/`.tool` and a `.terminal` profile's startup command,
/// Installer takes packages, Java takes jars, and the location files are another
/// URL of any scheme.
const LAUNCHER_EXTENSIONS: [&str; 12] = [
    "command", "tool", "terminal", "pkg", "mpkg", "jar", "jnlp", "inetloc", "fileloc", "webloc",
    "url", "shortcut",
];

/// Decide what `raw` may open. `home` expands a leading `~`.
pub fn resolve(raw: &str, home: Option<&Path>) -> Result<OpenTarget, OpenRefused> {
    let value = raw.trim();
    if is_web_url(value) {
        return Ok(OpenTarget::Url(value.to_string()));
    }
    let path = match (value.strip_prefix('~'), home) {
        (Some(""), Some(home)) => home.to_path_buf(),
        (Some(rest), Some(home)) if rest.starts_with('/') => {
            home.join(rest.trim_start_matches('/'))
        }
        _ => PathBuf::from(value),
    };
    // Absolute only: a relative value, an option (`-a`), or any other scheme
    // (`file:`, `ssh:`, `x-apple.systempreferences:`) never starts with a slash.
    if !path.is_absolute() {
        return Err(OpenRefused::NotUrlOrPath(value.to_string()));
    }
    // Judge the file a symlink lands on, and open that same file.
    let real = path
        .canonicalize()
        .map_err(|_| OpenRefused::Missing(value.to_string()))?;
    let meta = real
        .metadata()
        .map_err(|_| OpenRefused::Missing(value.to_string()))?;
    let runs = if meta.is_dir() {
        has_extension(&real, &BUNDLE_EXTENSIONS) || real.join("Contents/MacOS").is_dir()
    } else {
        use std::os::unix::fs::PermissionsExt;
        meta.permissions().mode() & 0o111 != 0 || has_extension(&real, &LAUNCHER_EXTENSIONS)
    };
    if runs {
        return Err(OpenRefused::Executable(value.to_string()));
    }
    Ok(OpenTarget::Path(real))
}

/// `http://host…` or `https://host…`: parsed, so `http:` alone or a scheme that
/// merely starts with the letters does not pass.
fn is_web_url(value: &str) -> bool {
    url::Url::parse(value)
        .is_ok_and(|u| matches!(u.scheme(), "http" | "https") && u.host_str().is_some())
}

fn has_extension(path: &Path, list: &[&str]) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| list.contains(&e.to_ascii_lowercase().as_str()))
}

#[cfg(test)]
mod tests {
    use std::{fs, os::unix::fs::PermissionsExt};

    use super::*;

    /// A fresh directory per test, resolved so expectations match `canonicalize`.
    fn scratch(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("scuttler-open-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir.canonicalize().unwrap()
    }

    fn file(dir: &Path, name: &str, mode: u32) -> PathBuf {
        let path = dir.join(name);
        fs::write(&path, "x").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(mode)).unwrap();
        path
    }

    fn refused(raw: &str) -> OpenRefused {
        resolve(raw, None).unwrap_err()
    }

    #[test]
    fn web_urls_pass_as_given() {
        for url in [
            "https://www.scuttler.app/",
            "http://localhost:8080/x?y=1#z",
            "HTTPS://Example.com/Path",
            "  https://example.com  ",
        ] {
            assert_eq!(
                resolve(url, None),
                Ok(OpenTarget::Url(url.trim().to_string()))
            );
        }
    }

    #[test]
    fn every_other_scheme_is_refused() {
        for raw in [
            "file:///Applications/Calculator.app",
            "x-apple.systempreferences:com.apple.preference.security",
            "ssh://host",
            "javascript:alert(1)",
            "obsidian://open?vault=x",
            "mailto:a@b.test",
            "http:",
            "https://",
            "httpx://example.com",
        ] {
            assert_eq!(refused(raw), OpenRefused::NotUrlOrPath(raw.into()), "{raw}");
        }
    }

    #[test]
    fn relative_paths_options_and_nothing_are_refused() {
        for raw in [
            "",
            "   ",
            "notes.txt",
            "./run.sh",
            "-a",
            "-a Calculator",
            "~user/x",
        ] {
            assert_eq!(
                refused(raw),
                OpenRefused::NotUrlOrPath(raw.trim().into()),
                "{raw:?}"
            );
        }
    }

    #[test]
    fn a_plain_file_and_a_folder_pass() {
        let dir = scratch("plain");
        let doc = file(&dir, "notes.txt", 0o644);
        assert_eq!(
            resolve(doc.to_str().unwrap(), None),
            Ok(OpenTarget::Path(doc))
        );
        assert_eq!(
            resolve(dir.to_str().unwrap(), None),
            Ok(OpenTarget::Path(dir))
        );
    }

    #[test]
    fn tilde_is_the_home_folder() {
        let home = scratch("home");
        let doc = file(&home, "notes.txt", 0o644);
        assert_eq!(
            resolve("~/notes.txt", Some(&home)),
            Ok(OpenTarget::Path(doc))
        );
        assert_eq!(resolve("~", Some(&home)), Ok(OpenTarget::Path(home)));
    }

    #[test]
    fn a_missing_path_is_refused() {
        let dir = scratch("missing");
        let gone = dir.join("gone.txt");
        assert_eq!(
            refused(gone.to_str().unwrap()),
            OpenRefused::Missing(gone.display().to_string())
        );
    }

    #[test]
    fn an_executable_file_is_refused() {
        let dir = scratch("exec");
        for (name, mode) in [("tool", 0o755), ("run.sh", 0o700), ("other", 0o645)] {
            let path = file(&dir, name, mode);
            assert_eq!(
                refused(path.to_str().unwrap()),
                OpenRefused::Executable(path.display().to_string()),
                "{name}"
            );
        }
    }

    #[test]
    fn launcher_files_are_refused_without_the_mode_bit() {
        let dir = scratch("launchers");
        for name in [
            "x.command",
            "x.TERMINAL",
            "x.pkg",
            "x.jar",
            "x.webloc",
            "x.inetloc",
            "x.tool",
        ] {
            let path = file(&dir, name, 0o644);
            assert_eq!(
                refused(path.to_str().unwrap()),
                OpenRefused::Executable(path.display().to_string()),
                "{name}"
            );
        }
    }

    #[test]
    fn app_bundles_are_refused() {
        let dir = scratch("bundles");
        let app = dir.join("Thing.app");
        fs::create_dir_all(&app).unwrap();
        let odd = dir.join("Odd.thing");
        fs::create_dir_all(odd.join("Contents/MacOS")).unwrap();
        for path in [app, odd, dir.join("Pane.prefPane")] {
            fs::create_dir_all(&path).unwrap();
            assert_eq!(
                refused(path.to_str().unwrap()),
                OpenRefused::Executable(path.display().to_string())
            );
        }
    }

    #[test]
    fn a_symlink_is_judged_by_what_it_points_at() {
        let dir = scratch("links");
        let tool = file(&dir, "tool", 0o755);
        let doc = file(&dir, "notes.txt", 0o644);
        let to_tool = dir.join("innocent.txt");
        let to_doc = dir.join("alias.txt");
        std::os::unix::fs::symlink(&tool, &to_tool).unwrap();
        std::os::unix::fs::symlink(&doc, &to_doc).unwrap();
        assert_eq!(
            refused(to_tool.to_str().unwrap()),
            OpenRefused::Executable(to_tool.display().to_string())
        );
        assert_eq!(
            resolve(to_doc.to_str().unwrap(), None),
            Ok(OpenTarget::Path(doc))
        );
    }
}
