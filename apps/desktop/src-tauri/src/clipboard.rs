use std::time::Duration;

use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};

use crate::error::CmdResult;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Clip {
    pub id: i64,
    pub content: String,
    pub ts: i64,
}

const MAX_CLIPS: i64 = 200;
/// Poll interval: changeCount comparison only when idle — reads happen on change.
const POLL: Duration = Duration::from_millis(800);

pub fn init_table(conn: &Connection) -> CmdResult<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS clips (
            id INTEGER PRIMARY KEY,
            content TEXT NOT NULL,
            ts INTEGER NOT NULL
        );",
    )?;
    Ok(())
}

pub fn record(conn: &Connection, content: &str, ts: i64) -> CmdResult<()> {
    // Re-copying something moves it to the top rather than duplicating it.
    conn.execute("DELETE FROM clips WHERE content = ?1", [content])?;
    conn.execute(
        "INSERT INTO clips (content, ts) VALUES (?1, ?2)",
        (content, ts),
    )?;
    conn.execute(
        "DELETE FROM clips WHERE id NOT IN (SELECT id FROM clips ORDER BY id DESC LIMIT ?1)",
        [MAX_CLIPS],
    )?;
    Ok(())
}

pub fn history(conn: &Connection) -> CmdResult<Vec<Clip>> {
    let mut stmt = conn.prepare("SELECT id, content, ts FROM clips ORDER BY id DESC")?;
    let rows = stmt.query_map([], |row| {
        Ok(Clip {
            id: row.get(0)?,
            content: row.get(1)?,
            ts: row.get(2)?,
        })
    })?;
    Ok(rows.flatten().collect())
}

pub fn delete(conn: &Connection, id: i64) -> CmdResult<()> {
    conn.execute("DELETE FROM clips WHERE id = ?1", [id])?;
    Ok(())
}

pub fn clear(conn: &Connection) -> CmdResult<()> {
    conn.execute("DELETE FROM clips", [])?;
    Ok(())
}

/// Put text on the general pasteboard (the whole of "paste" scuttler is allowed to do —
/// auto-⌘V would need Accessibility, which the PRD bans).
pub fn set_string(text: &str) {
    use objc2_app_kit::{NSPasteboard, NSPasteboardTypeString};
    use objc2_foundation::NSString;
    // SAFETY: `generalPasteboard` returns a retained (`Retained<_>`), non-null shared
    // instance; `setString_forType` borrows an NSString we own and the immutable
    // framework constant `NSPasteboardTypeString`, both alive for the whole block.
    // objc2_app_kit does not mark NSPasteboard main-thread-only (no
    // `MainThreadMarker` needed), so calling it off the main thread is allowed.
    unsafe {
        let pasteboard = NSPasteboard::generalPasteboard();
        pasteboard.clearContents();
        pasteboard.setString_forType(&NSString::from_str(text), NSPasteboardTypeString);
    }
}

/// Read the pasteboard as text, honouring the de-facto privacy conventions: concealed
/// (password managers) and transient contents are never recorded.
pub fn read_if_recordable() -> Option<String> {
    use objc2_app_kit::{NSPasteboard, NSPasteboardTypeString};
    use objc2_foundation::NSString;
    // SAFETY: same pasteboard contract as `set_string`. `dataForType` and
    // `stringForType` return `Retained<_>` owned by us, and the string is copied into
    // a Rust `String` inside the pool, so nothing borrowed outlives it.
    objc2::rc::autoreleasepool(|_| unsafe {
        let pasteboard = NSPasteboard::generalPasteboard();
        let before = pasteboard.changeCount();
        for marker in [
            "org.nspasteboard.ConcealedType",
            "org.nspasteboard.TransientType",
        ] {
            let marker = NSString::from_str(marker);
            if pasteboard.dataForType(&marker).is_some() {
                return None;
            }
        }
        let s = pasteboard.stringForType(NSPasteboardTypeString)?;
        let s = s.to_string();
        // Ignore the empty string and absurd payloads (a 10MB copied file dump is not
        // something the history needs to hold).
        if pasteboard.changeCount() != before || s.is_empty() || s.len() > 100_000 {
            return None;
        }
        Some(s)
    })
}

/// Watch the pasteboard by changeCount. scuttler's own writes are recorded too, on
/// purpose: re-copying from history bumps the item to the top via `record`'s dedupe.
pub fn configure(app: &AppHandle, enabled: bool) {
    use std::sync::{mpsc, Mutex};
    static STOP: Mutex<Option<mpsc::Sender<()>>> = Mutex::new(None);
    let mut stop = STOP.lock().unwrap();
    if enabled == stop.is_some() {
        return;
    }
    if !enabled {
        // Disconnect the channel to wake the worker without polling while paused.
        *stop = None;
        return;
    }
    let (tx, rx) = mpsc::channel();
    *stop = Some(tx);
    let app = app.clone();
    std::thread::spawn(move || {
        use objc2_app_kit::NSPasteboard;
        let mut last_count = NSPasteboard::generalPasteboard().changeCount();
        while matches!(rx.recv_timeout(POLL), Err(mpsc::RecvTimeoutError::Timeout)) {
            let count = NSPasteboard::generalPasteboard().changeCount();
            if count == last_count {
                continue;
            }
            last_count = count;
            if let Some(text) = read_if_recordable() {
                let state = app.state::<crate::AppState>();
                let config = state.config.read().unwrap();
                if !config.clipboard_history
                    || rx
                        .try_recv()
                        .is_err_and(|err| err == mpsc::TryRecvError::Disconnected)
                {
                    return;
                }
                let db = state.db.lock().unwrap();
                if let Err(e) = record(&db, &text, crate::frecency::now_secs()) {
                    eprintln!("[scuttler] clip record failed: {e}");
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mem_db() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        init_table(&conn).unwrap();
        conn
    }

    #[test]
    fn records_newest_first_and_dedupes() {
        let conn = mem_db();
        record(&conn, "one", 1).unwrap();
        record(&conn, "two", 2).unwrap();
        record(&conn, "one", 3).unwrap(); // re-copy bumps to top
        let clips = history(&conn).unwrap();
        assert_eq!(
            clips.iter().map(|c| c.content.as_str()).collect::<Vec<_>>(),
            vec!["one", "two"]
        );
    }

    #[test]
    fn caps_history_at_max() {
        let conn = mem_db();
        for i in 0..(MAX_CLIPS + 50) {
            record(&conn, &format!("clip {i}"), i).unwrap();
        }
        assert_eq!(history(&conn).unwrap().len() as i64, MAX_CLIPS);
    }

    #[test]
    fn delete_removes_one_clip() {
        let conn = mem_db();
        record(&conn, "keep", 1).unwrap();
        record(&conn, "drop", 2).unwrap();
        let id = history(&conn).unwrap()[0].id;
        delete(&conn, id).unwrap();
        let left = history(&conn).unwrap();
        assert_eq!(left.len(), 1);
        assert_eq!(left[0].content, "keep");
    }

    #[test]
    fn clear_empties_history() {
        let conn = mem_db();
        record(&conn, "secret-ish", 1).unwrap();
        clear(&conn).unwrap();
        assert!(history(&conn).unwrap().is_empty());
    }
}
