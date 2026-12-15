//! The scratchpad's files: each pad is `~/.config/scuttler/scratchpad/<name>.md`, plain
//! markdown the user can open, grep or sync with anything else (DECISIONS 2026-12-15).
//! Nothing here runs until the panel is opened: no watcher, no cache, no index
//! (invariant 12). Names are checked on every call, whatever the webview already did
//! (`@scuttler/core/scratchpad`), because a name becomes a path.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::Serialize;

use crate::error::{CmdError, CmdResult};

/// Longest pad name, in characters. `@scuttler/core/scratchpad` holds the same number.
const NAME_MAX: usize = 48;
/// Largest pad the panel will read or write: a scratchpad, not an archive.
const CONTENT_MAX: u64 = 1024 * 1024;

/// One pad. Mirrors `Pad` in `@scuttler/core/scratchpad`; times are unix seconds.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Pad {
    pub name: String,
    pub content: String,
    pub created: u64,
    pub modified: u64,
}

pub fn dir() -> PathBuf {
    crate::config::config_dir().join("scratchpad")
}

/// A name that is one path component and nothing else: no separator, no leading dot
/// (so never `..` or a hidden file), no control character, bounded.
fn checked(name: &str) -> CmdResult<&str> {
    let ok = !name.is_empty()
        && name.chars().count() <= NAME_MAX
        && name == name.trim()
        && !name.starts_with('.')
        && !name
            .chars()
            .any(|c| c == '/' || c == '\\' || c == ':' || c.is_control());
    if ok {
        Ok(name)
    } else {
        Err(CmdError::Internal(format!("not a pad name: {name:?}")))
    }
}

fn path(dir: &Path, name: &str) -> CmdResult<PathBuf> {
    Ok(dir.join(format!("{}.md", checked(name)?)))
}

fn secs(time: std::io::Result<SystemTime>) -> u64 {
    time.ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_secs())
}

/// Every `*.md` directly in `dir`, oldest first, so a tab keeps its place as others
/// are written. A missing folder is no pads; a file that is too large, unreadable or
/// not UTF-8 is left out and left alone.
pub fn list(dir: &Path) -> CmdResult<Vec<Pad>> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e.into()),
    };
    let mut pads = Vec::new();
    for entry in entries.flatten() {
        let file = entry.path();
        if file.extension().and_then(|e| e.to_str()) != Some("md") {
            continue;
        }
        let Some(name) = file.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        let Ok(meta) = entry.metadata() else { continue };
        if checked(name).is_err() || !meta.is_file() || meta.len() > CONTENT_MAX {
            continue;
        }
        let Ok(content) = fs::read_to_string(&file) else {
            continue;
        };
        pads.push(Pad {
            name: name.to_string(),
            content,
            created: secs(meta.created()),
            modified: secs(meta.modified()),
        });
    }
    pads.sort_by(|a, b| a.created.cmp(&b.created).then_with(|| a.name.cmp(&b.name)));
    Ok(pads)
}

/// Write a pad whole, creating the folder on first use. The bytes land in a sibling
/// temp file that is renamed over the pad, so a crash mid-write leaves the old text.
/// An existing pad is rewritten in place instead: a rename would give it a new
/// creation time and move its tab.
pub fn write(dir: &Path, name: &str, content: &str) -> CmdResult<()> {
    let target = path(dir, name)?;
    if content.len() as u64 > CONTENT_MAX {
        return Err(CmdError::Internal("pad is larger than 1 MB".into()));
    }
    fs::create_dir_all(dir)?;
    if target.exists() {
        return Ok(fs::write(&target, content)?);
    }
    let temp = dir.join(format!(".{name}.md.tmp"));
    fs::write(&temp, content)?;
    Ok(fs::rename(&temp, &target)?)
}

/// Rename a pad, keeping its creation time and so its tab's place. Never overwrites.
pub fn rename(dir: &Path, from: &str, to: &str) -> CmdResult<()> {
    let (old, new) = (path(dir, from)?, path(dir, to)?);
    // A case-only rename is the same file on the default (case-insensitive) volume.
    if new.exists() && !from.eq_ignore_ascii_case(to) {
        return Err(CmdError::Internal(format!("a pad named {to:?} exists")));
    }
    Ok(fs::rename(old, new)?)
}

/// Delete a pad for good. The panel asks twice first; a missing file is already gone.
pub fn delete(dir: &Path, name: &str) -> CmdResult<()> {
    match fs::remove_file(path(dir, name)?) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A fresh folder per test: tests run in parallel inside one process.
    fn temp(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("scuttler-pad-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_missing_folder_is_no_pads() {
        let t = temp("missing");
        assert_eq!(list(&t.join("nope")).unwrap(), Vec::new());
    }

    #[test]
    fn write_creates_the_folder_and_list_reads_it_back() {
        let t = temp("create");
        let dir = t.join("scratchpad");
        write(&dir, "release 0.9.1", "# hi\n").unwrap();
        let pads = list(&dir).unwrap();
        assert_eq!(pads.len(), 1);
        assert_eq!(pads[0].name, "release 0.9.1");
        assert_eq!(pads[0].content, "# hi\n");
        assert!(pads[0].modified > 0);
        assert!(dir.join("release 0.9.1.md").is_file());
    }

    #[test]
    fn write_replaces_the_text_and_leaves_no_temp_file() {
        let t = temp("replace");
        write(&t, "a", "one").unwrap();
        write(&t, "a", "two").unwrap();
        assert_eq!(list(&t).unwrap()[0].content, "two");
        assert_eq!(fs::read_dir(&t).unwrap().count(), 1);
    }

    #[test]
    fn names_that_are_not_one_plain_component_are_refused() {
        let t = temp("names");
        for bad in [
            "", "..", ".hidden", "a/b", "a\\b", "a:b", " a", "a ", "a\nb",
        ] {
            assert!(write(&t, bad, "x").is_err(), "{bad:?}");
            assert!(delete(&t, bad).is_err(), "{bad:?}");
            assert!(rename(&t, "a", bad).is_err(), "{bad:?}");
        }
        assert!(write(&t, &"x".repeat(NAME_MAX + 1), "x").is_err());
        assert!(write(&t, &"x".repeat(NAME_MAX), "x").is_ok());
    }

    #[test]
    fn list_skips_what_is_not_a_pad() {
        let t = temp("skip");
        write(&t, "keep", "x").unwrap();
        fs::write(t.join("notes.txt"), "x").unwrap();
        fs::write(t.join(".hidden.md"), "x").unwrap();
        fs::write(t.join("binary.md"), [0xff, 0xfe]).unwrap();
        fs::create_dir(t.join("folder.md")).unwrap();
        let names: Vec<_> = list(&t).unwrap().into_iter().map(|p| p.name).collect();
        assert_eq!(names, ["keep"]);
        assert!(t.join("binary.md").exists());
    }

    #[test]
    fn rename_moves_the_file_and_never_overwrites() {
        let t = temp("rename");
        write(&t, "a", "one").unwrap();
        write(&t, "b", "two").unwrap();
        assert!(rename(&t, "a", "b").is_err());
        rename(&t, "a", "c").unwrap();
        let mut names: Vec<_> = list(&t).unwrap().into_iter().map(|p| p.name).collect();
        names.sort();
        assert_eq!(names, ["b", "c"]);
    }

    #[test]
    fn delete_removes_the_pad_and_is_quiet_when_it_is_gone() {
        let t = temp("delete");
        write(&t, "a", "one").unwrap();
        delete(&t, "a").unwrap();
        delete(&t, "a").unwrap();
        assert_eq!(list(&t).unwrap(), Vec::new());
    }

    #[test]
    fn an_oversized_pad_is_neither_written_nor_listed() {
        let t = temp("big");
        let big = "x".repeat(CONTENT_MAX as usize + 1);
        assert!(write(&t, "big", &big).is_err());
        fs::write(t.join("big.md"), &big).unwrap();
        assert_eq!(list(&t).unwrap(), Vec::new());
    }
}
