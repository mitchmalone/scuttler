//! The scratchpad's files: each pad is `~/.config/scuttler/scratchpad/<name>.md`, plain
//! markdown the user can open, grep or sync with anything else (DECISIONS 2026-12-15).
//! Nothing here runs until the panel is opened: no watcher, no cache, no index
//! (invariant 12). Names are checked on every call, whatever the webview already did
//! (`@scuttler/core/scratchpad`), because a name becomes a path.

use std::fs;
use std::io::Write;
use std::os::macos::fs::FileTimesExt;
use std::os::unix::fs::OpenOptionsExt;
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

/// Mirrors PadList in scratchpad-files.ts. Unreadable files still own names.
#[derive(Debug, Default, Serialize)]
pub struct PadList {
    pub pads: Vec<Pad>,
    pub reserved: Vec<String>,
}

/// Every `*.md` directly in `dir`, oldest first, so a tab keeps its place as others
/// are written. A missing folder is no pads; a file that is too large, unreadable or
/// not UTF-8 is left out and left alone.
pub fn list(dir: &Path) -> CmdResult<PadList> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(PadList::default()),
        Err(e) => return Err(e.into()),
    };
    let mut pads = Vec::new();
    let mut reserved = Vec::new();
    for entry in entries {
        let entry = entry?;
        let file = entry.path();
        if file.extension().and_then(|e| e.to_str()) != Some("md") {
            continue;
        }
        let Some(name) = file.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        if checked(name).is_err() {
            continue;
        }
        let Some(meta) = entry
            .metadata()
            .ok()
            .filter(|m| m.is_file() && m.len() <= CONTENT_MAX)
        else {
            reserved.push(name.to_owned());
            continue;
        };
        let Ok(content) = fs::read_to_string(&file) else {
            reserved.push(name.to_owned());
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
    Ok(PadList { pads, reserved })
}

/// A stale editor must never replace a file it did not read.
fn unchanged(file: &Path, expected: &str) -> CmdResult<fs::Metadata> {
    let meta = fs::symlink_metadata(file)?;
    if !meta.is_file()
        || meta.len() > CONTENT_MAX
        || meta.len() != expected.len() as u64
        || fs::read(file)? != expected.as_bytes()
    {
        return Err(CmdError::Internal("pad changed on disk".into()));
    }
    Ok(meta)
}

/// Atomic no-clobber rename, including on case-insensitive volumes.
fn move_exclusive(from: &Path, to: &Path) -> CmdResult<()> {
    use std::ffi::{c_char, CString};
    use std::os::unix::ffi::OsStrExt;
    unsafe extern "C" {
        fn renamex_np(from: *const c_char, to: *const c_char, flags: u32) -> i32;
    }
    const RENAME_EXCL: u32 = 0x00000004;
    let cpath = |p: &Path| {
        CString::new(p.as_os_str().as_bytes())
            .map_err(|_| CmdError::Internal("invalid pad path".into()))
    };
    let (old, new) = (cpath(from)?, cpath(to)?);
    // SAFETY: both paths are NUL-terminated and alive for the call (sys/stdio.h).
    if unsafe { renamex_np(old.as_ptr(), new.as_ptr(), RENAME_EXCL) } != 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    Ok(())
}

/// Publish a complete sibling file. Only a previously read pad can be replaced.
/// Preserve its birth time so rewriting a pad keeps its tab in place.
pub fn write(dir: &Path, name: &str, content: &str, expected: Option<&str>) -> CmdResult<()> {
    let target = path(dir, name)?;
    if content.len() as u64 > CONTENT_MAX {
        return Err(CmdError::Internal("pad is larger than 1 MB".into()));
    }
    fs::create_dir_all(dir)?;
    let temp = dir.join(format!(".{name}.{}.tmp", std::process::id()));
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&temp)?;
    let result = (|| {
        file.write_all(content.as_bytes())?;
        file.sync_all()?;
        if let Some(previous) = expected {
            let meta = unchanged(&target, previous)?;
            file.set_times(fs::FileTimes::new().set_created(meta.created()?))?;
            fs::rename(&temp, &target)?;
            Ok(())
        } else {
            move_exclusive(&temp, &target)
        }
    })();
    if result.is_err() {
        let _ = fs::remove_file(temp);
    }
    result
}

pub fn rename(dir: &Path, from: &str, to: &str, expected: &str) -> CmdResult<()> {
    let (old, new) = (path(dir, from)?, path(dir, to)?);
    unchanged(&old, expected)?;
    move_exclusive(&old, &new)
}

pub fn delete(dir: &Path, name: &str, expected: &str) -> CmdResult<()> {
    let file = path(dir, name)?;
    if file.try_exists()? {
        unchanged(&file, expected)?;
        fs::remove_file(file)?;
    }
    Ok(())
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
    fn skipped_names_are_reserved_and_create_cannot_overwrite_them() {
        let t = temp("reserve");
        let big = vec![b'x'; CONTENT_MAX as usize + 1];
        let file = t.join("untitled.md");
        fs::write(&file, &big).unwrap();
        let snapshot = list(&t).unwrap();
        assert!(snapshot.pads.is_empty());
        assert_eq!(snapshot.reserved, ["untitled"]);
        assert!(write(&t, "untitled", "new", None).is_err());
        assert_eq!(fs::read(file).unwrap(), big);
    }

    #[test]
    fn changed_files_are_never_replaced_renamed_or_deleted() {
        let t = temp("external");
        let file = t.join("note.md");
        fs::write(&file, "changed").unwrap();
        assert!(write(&t, "note", "new", Some("old")).is_err());
        assert!(rename(&t, "note", "other", "old").is_err());
        assert!(delete(&t, "note", "old").is_err());
        assert_eq!(fs::read_to_string(file).unwrap(), "changed");
        assert_eq!(fs::read_dir(t).unwrap().count(), 1);
    }

    #[test]
    fn symlinks_do_not_count_as_pads_even_with_matching_content() {
        let t = temp("link");
        fs::write(t.join("text"), "old").unwrap();
        std::os::unix::fs::symlink(t.join("text"), t.join("note.md")).unwrap();
        assert!(write(&t, "note", "new", Some("old")).is_err());
        assert!(write(&t, "note", "new", None).is_err());
        assert_eq!(fs::read_to_string(t.join("text")).unwrap(), "old");
    }

    #[test]
    fn a_missing_folder_is_no_pads() {
        let t = temp("missing");
        assert_eq!(list(&t.join("nope")).unwrap().pads, Vec::new());
    }

    #[test]
    fn write_creates_the_folder_and_list_reads_it_back() {
        let t = temp("create");
        let dir = t.join("scratchpad");
        write(&dir, "release 0.9.1", "# hi\n", None).unwrap();
        let pads = list(&dir).unwrap().pads;
        assert_eq!(pads.len(), 1);
        assert_eq!(pads[0].name, "release 0.9.1");
        assert_eq!(pads[0].content, "# hi\n");
        assert!(pads[0].modified > 0);
        assert!(dir.join("release 0.9.1.md").is_file());
    }

    #[test]
    fn write_replaces_the_text_and_leaves_no_temp_file() {
        let t = temp("replace");
        write(&t, "a", "one", None).unwrap();
        let file = t.join("a.md");
        let before = fs::metadata(&file).unwrap().created().unwrap();
        let old = fs::File::open(&file).unwrap();
        write(&t, "a", "two", Some("one")).unwrap();
        assert_eq!(fs::metadata(&file).unwrap().created().unwrap(), before);
        assert_eq!(std::io::read_to_string(old).unwrap(), "one");
        assert_eq!(list(&t).unwrap().pads[0].content, "two");
        assert_eq!(fs::read_dir(&t).unwrap().count(), 1);
    }

    #[test]
    fn names_that_are_not_one_plain_component_are_refused() {
        let t = temp("names");
        for bad in [
            "", "..", ".hidden", "a/b", "a\\b", "a:b", " a", "a ", "a\nb",
        ] {
            assert!(write(&t, bad, "x", None).is_err(), "{bad:?}");
            assert!(delete(&t, bad, "x").is_err(), "{bad:?}");
            assert!(rename(&t, "a", bad, "one").is_err(), "{bad:?}");
        }
        assert!(write(&t, &"x".repeat(NAME_MAX + 1), "x", None).is_err());
        assert!(write(&t, &"x".repeat(NAME_MAX), "x", None).is_ok());
    }

    #[test]
    fn list_skips_what_is_not_a_pad() {
        let t = temp("skip");
        write(&t, "keep", "x", None).unwrap();
        fs::write(t.join("notes.txt"), "x").unwrap();
        fs::write(t.join(".hidden.md"), "x").unwrap();
        fs::write(t.join("binary.md"), [0xff, 0xfe]).unwrap();
        fs::create_dir(t.join("folder.md")).unwrap();
        let names: Vec<_> = list(&t).unwrap().pads.into_iter().map(|p| p.name).collect();
        assert_eq!(names, ["keep"]);
        assert!(t.join("binary.md").exists());
    }

    #[test]
    fn case_only_rename_preserves_the_text() {
        let t = temp("case");
        write(&t, "title", "one", None).unwrap();
        rename(&t, "title", "Title", "one").unwrap();
        assert_eq!(list(&t).unwrap().pads[0].name, "Title");
    }

    #[test]
    fn rename_moves_the_file_and_never_overwrites() {
        let t = temp("rename");
        write(&t, "a", "one", None).unwrap();
        write(&t, "b", "two", None).unwrap();
        assert!(rename(&t, "a", "b", "one").is_err());
        rename(&t, "a", "c", "one").unwrap();
        let mut names: Vec<_> = list(&t).unwrap().pads.into_iter().map(|p| p.name).collect();
        names.sort();
        assert_eq!(names, ["b", "c"]);
    }

    #[test]
    fn delete_removes_the_pad_and_is_quiet_when_it_is_gone() {
        let t = temp("delete");
        write(&t, "a", "one", None).unwrap();
        delete(&t, "a", "one").unwrap();
        delete(&t, "a", "one").unwrap();
        assert_eq!(list(&t).unwrap().pads, Vec::new());
    }

    #[test]
    fn an_oversized_pad_is_neither_written_nor_listed() {
        let t = temp("big");
        let big = "x".repeat(CONTENT_MAX as usize + 1);
        assert!(write(&t, "big", &big, None).is_err());
        fs::write(t.join("big.md"), &big).unwrap();
        assert_eq!(list(&t).unwrap().pads, Vec::new());
    }
}
