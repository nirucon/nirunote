//! NIRULINK session handoff (`nirux handoff HOST`): the open note comes over
//! to the machine you sit at, at the same line and column.
//!
//! The state names the note (`~`-relative under the home folder, also
//! listed as a file reference for the files layer), the cursor, the scroll
//! position and whether the preview was shown. An unsaved buffer is not
//! sent: with autosave (on by default) the note on disk is current within
//! seconds, and the state says `modified` so the target can tell.
//! The design's recovery copy for unsaved text is left for later.

use crate::nirulink_contract::{self as contract, Dump, Restore};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

pub const APP: &str = "nirunote";

/// What the window shows, kept current by the window for the contract
/// thread.
pub type Shared = Arc<Mutex<Value>>;

pub fn state(
    path: Option<&Path>,
    line: usize,
    col: usize,
    scroll_y: i32,
    previewing: bool,
    modified: bool,
) -> Value {
    let path = path
        .map(|p| contract::home_relative(p).unwrap_or_else(|| p.to_string_lossy().into_owned()));
    json!({
        "v": 1,
        "path": path,
        "line": line,
        "col": col,
        "scroll_y": scroll_y,
        "previewing": previewing,
        "modified": modified,
    })
}

/// The dump: the state and, for a note under `~`, its file reference.
pub fn dump(state: &Value) -> Dump {
    let mut d = Dump::one(APP, state.clone());
    if let Some(p) = state
        .get("path")
        .and_then(Value::as_str)
        .filter(|p| p.starts_with("~/"))
    {
        d.paths.push(p.to_string());
    }
    d
}

struct Contract(Shared);

impl contract::Handler for Contract {
    fn dump(&self) -> Dump {
        let s = self.0.lock().map(|s| s.clone()).unwrap_or(Value::Null);
        dump(&s)
    }
}

pub fn serve(shared: Shared) -> Option<contract::Server> {
    contract::serve(Arc::new(Contract(shared))).ok()
}

/// What a handed-over state asks of the start: the note to open (when it
/// is on this machine), the preview, and the cursor and scroll.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Start {
    pub file: Option<PathBuf>,
    pub preview: bool,
    pub cursor: Option<(usize, usize, i32)>,
}

pub fn start(r: &Restore) -> Start {
    let s = &r.state;
    let file = s
        .get("path")
        .and_then(Value::as_str)
        .and_then(|p| r.path(p))
        .filter(|p| p.is_file());
    let num = |k: &str| s.get(k).and_then(Value::as_u64).unwrap_or(0) as usize;
    Start {
        cursor: file.as_ref().map(|_| {
            (
                num("line"),
                num("col"),
                s.get("scroll_y")
                    .and_then(Value::as_i64)
                    .unwrap_or(0)
                    .max(0) as i32,
            )
        }),
        preview: s
            .get("previewing")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        file,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_note_and_cursor_round_trip() {
        let home = PathBuf::from(std::env::var("HOME").unwrap());
        let dir = home.join(format!(".cache/nirunote-handoff-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let note = dir.join("a.md");
        std::fs::write(&note, "# A\n\nline\n").unwrap();
        let s = state(Some(&note), 2, 3, 40, false, true);
        let rel = format!("~/.cache/nirunote-handoff-{}/a.md", std::process::id());
        assert_eq!(s["path"], rel.as_str());
        let d = dump(&s);
        assert_eq!(d.app, APP);
        assert_eq!(d.paths, vec![rel.clone()]);
        let r = Restore {
            state: s.clone(),
            ..Default::default()
        };
        let st = start(&r);
        assert_eq!(st.file.as_deref(), Some(note.as_path()));
        assert_eq!(st.cursor, Some((2, 3, 40)));
        assert!(!st.preview);
        // A note that is not on this machine opens nothing.
        std::fs::remove_file(&note).unwrap();
        assert_eq!(start(&r), Start::default());
        // Outside the home folder the path stays as it is, and is no file
        // reference.
        let s = state(Some(Path::new("/srv/notes/b.md")), 0, 0, 0, true, false);
        assert_eq!(s["path"], "/srv/notes/b.md");
        assert!(dump(&s).paths.is_empty());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
