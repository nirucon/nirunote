//! The notes folder ("vault", `~/Notes` by default): every Markdown note
//! under it, full-text search, `[[wiki links]]` and their backlinks, tags,
//! daily notes and templates. Everything is plain files: the folder works
//! with any other editor and with sync tools, and nothing is indexed on
//! disk (a search reads the notes from the page cache; a vault of a few
//! thousand notes is searched in milliseconds).
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

pub const MAX_NOTES: usize = 20_000;
const MAX_NOTE_BYTES: u64 = 4 * 1024 * 1024;

pub fn default_root() -> PathBuf {
    crate::theme::home().join("Notes")
}

fn is_note(p: &Path) -> bool {
    p.extension().is_some_and(|x| {
        let x = x.to_string_lossy().to_lowercase();
        x == "md" || x == "markdown" || x == "txt"
    })
}

/// Every note under `root`, sorted by path. Hidden folders (`.git`,
/// `.trash`, `.obsidian`) are skipped.
pub fn notes(root: &Path, cancel: &AtomicBool) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        let Ok(rd) = std::fs::read_dir(&dir) else {
            continue;
        };
        for e in rd.flatten() {
            let name = e.file_name();
            if name.to_string_lossy().starts_with('.') {
                continue;
            }
            let Ok(ft) = e.file_type() else { continue };
            let p = e.path();
            if ft.is_dir() {
                stack.push(p);
            } else if (ft.is_file() || (ft.is_symlink() && p.is_file())) && is_note(&p) {
                found.push(p);
                if found.len() >= MAX_NOTES {
                    found.sort();
                    return found;
                }
            }
        }
    }
    found.sort();
    found
}

/// The name a note is linked by: its file name without the extension.
pub fn stem(p: &Path) -> String {
    p.file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// "Projects/Plan" for root/Projects/Plan.md.
pub fn rel_name(root: &Path, p: &Path) -> String {
    let rel = p.strip_prefix(root).unwrap_or(p);
    let s = rel.with_extension("").to_string_lossy().into_owned();
    if s.is_empty() {
        stem(p)
    } else {
        s
    }
}

/// A note name made safe as a file name.
pub fn clean_name(name: &str) -> String {
    let n: String = name
        .chars()
        .map(|c| {
            if "\\:*?\"<>|\n\r\t".contains(c) {
                ' '
            } else {
                c
            }
        })
        .collect();
    n.trim()
        .trim_matches('/')
        .trim_end_matches('.')
        .trim()
        .to_string()
}

/// Split `[[target#heading|alias]]`'s inside into (target, heading, alias).
pub fn split_link(inner: &str) -> (String, String, String) {
    let (left, alias) = inner.split_once('|').unwrap_or((inner, ""));
    let (target, heading) = left.split_once('#').unwrap_or((left, ""));
    (
        target.trim().to_string(),
        heading.trim().to_string(),
        alias.trim().to_string(),
    )
}

/// The note a wiki link names: a path from the vault root ("Projects/Plan"),
/// else a note with that name, the one nearest to `near` first; names are
/// compared without case.
pub fn resolve(root: &Path, target: &str, near: Option<&Path>, all: &[PathBuf]) -> Option<PathBuf> {
    let target = target.trim().trim_end_matches(".md");
    if target.is_empty() {
        return None;
    }
    if target.contains('/') {
        for ext in ["md", "markdown", "txt"] {
            let p = root.join(format!("{target}.{ext}"));
            if p.is_file() {
                return Some(p);
            }
        }
    }
    let want = target.rsplit('/').next().unwrap_or(target).to_lowercase();
    let mut hits: Vec<&PathBuf> = all
        .iter()
        .filter(|p| stem(p).to_lowercase() == want)
        .collect();
    if let Some(n) = near {
        hits.sort_by_key(|p| {
            let same = p.parent() == Some(n);
            (!same, p.components().count())
        });
    } else {
        hits.sort_by_key(|p| p.components().count());
    }
    hits.first().map(|p| (*p).clone())
}

/// The file a new note `name` gets in the vault.
pub fn new_note_path(root: &Path, name: &str) -> PathBuf {
    let n = clean_name(name);
    let n = if n.is_empty() { "Untitled".into() } else { n };
    root.join(format!("{n}.md"))
}

/// The wiki-link targets in a text (outside code).
pub fn links_in(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in prose_lines(text) {
        let mut rest = line;
        while let Some(i) = rest.find("[[") {
            let after = &rest[i + 2..];
            let Some(j) = after.find("]]") else { break };
            let inner = &after[..j];
            if !inner.contains('[') && !inner.is_empty() {
                out.push(split_link(inner).0);
            }
            rest = &after[j + 2..];
        }
    }
    out
}

/// Lines outside fenced code blocks.
fn prose_lines(text: &str) -> impl Iterator<Item = &str> {
    let mut fence = false;
    text.lines().filter(move |l| {
        let t = l.trim_start();
        if t.starts_with("```") || t.starts_with("~~~") {
            fence = !fence;
            return false;
        }
        !fence
    })
}

/// `#tags` in a text: `#` at the start or after a space, then a letter, then
/// letters, digits, `_`, `-` or `/`. Headings (`# Title`) are not tags.
pub fn tags_in(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in prose_lines(text) {
        let chars: Vec<char> = line.chars().collect();
        let mut i = 0;
        let mut in_code = false;
        while i < chars.len() {
            let c = chars[i];
            if c == '`' {
                in_code = !in_code;
            }
            if !in_code
                && c == '#'
                && (i == 0 || chars[i - 1].is_whitespace() || chars[i - 1] == '(')
                && chars.get(i + 1).is_some_and(|n| n.is_alphabetic())
            {
                let mut j = i + 1;
                while j < chars.len()
                    && (chars[j].is_alphanumeric() || matches!(chars[j], '_' | '-' | '/'))
                {
                    j += 1;
                }
                let tag: String = chars[i..j].iter().collect();
                let tag = tag.trim_end_matches(['-', '/']).to_string();
                if !out.contains(&tag) {
                    out.push(tag);
                }
                i = j;
                continue;
            }
            i += 1;
        }
    }
    out
}

fn read_note(p: &Path) -> Option<String> {
    let m = std::fs::metadata(p).ok()?;
    if m.len() > MAX_NOTE_BYTES {
        return None;
    }
    let b = std::fs::read(p).ok()?;
    String::from_utf8(b).ok()
}

/// One search hit: a note and a line in it (`line` None for a name match).
#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    pub path: PathBuf,
    pub line: Option<usize>,
    pub text: String,
}

/// The terms of a query: words, or "a quoted phrase", without case.
pub fn terms(query: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = query.trim();
    while !rest.is_empty() {
        if let Some(r) = rest.strip_prefix('"') {
            let end = r.find('"').unwrap_or(r.len());
            let t = r[..end].trim().to_lowercase();
            if !t.is_empty() {
                out.push(t);
            }
            rest = r.get(end + 1..).unwrap_or("").trim_start();
        } else {
            let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
            out.push(rest[..end].to_lowercase());
            rest = rest[end..].trim_start();
        }
    }
    out
}

fn snippet(line: &str, first: &str) -> String {
    let t = line.trim();
    let lower = t.to_lowercase();
    let chars: Vec<char> = t.chars().collect();
    if chars.len() <= 90 {
        return t.to_string();
    }
    let at = lower.find(first).map_or(0, |b| lower[..b].chars().count());
    let start = at.saturating_sub(30);
    let end = (start + 90).min(chars.len());
    let mut s: String = chars[start..end].iter().collect();
    if start > 0 {
        s.insert(0, '…');
    }
    if end < chars.len() {
        s.push('…');
    }
    s
}

/// Notes whose name holds every term, then every line that holds every
/// term (at most `limit` hits; names first).
pub fn search(root: &Path, query: &str, cancel: &AtomicBool, limit: usize) -> Vec<Hit> {
    let t = terms(query);
    if t.is_empty() {
        return Vec::new();
    }
    let all = notes(root, cancel);
    let mut names = Vec::new();
    let mut lines = Vec::new();
    for p in &all {
        if cancel.load(Ordering::Relaxed) || names.len() + lines.len() >= limit {
            break;
        }
        let name = rel_name(root, p).to_lowercase();
        if t.iter().all(|x| name.contains(x.as_str())) {
            names.push(Hit {
                path: p.clone(),
                line: None,
                text: String::new(),
            });
        }
        let Some(text) = read_note(p) else { continue };
        let lower = text.to_lowercase();
        if !t.iter().all(|x| lower.contains(x.as_str())) {
            continue;
        }
        for (i, l) in text.lines().enumerate() {
            let ll = l.to_lowercase();
            if t.iter().all(|x| ll.contains(x.as_str())) {
                lines.push(Hit {
                    path: p.clone(),
                    line: Some(i),
                    text: snippet(l, &t[0]),
                });
                if names.len() + lines.len() >= limit {
                    break;
                }
            }
        }
    }
    names.extend(lines);
    names
}

/// Lines in other notes that link to `target` with `[[...]]` or a
/// Markdown link to its file.
pub fn backlinks(root: &Path, target: &Path, cancel: &AtomicBool) -> Vec<Hit> {
    let want = stem(target).to_lowercase();
    let rel = rel_name(root, target).to_lowercase();
    let file = target
        .file_name()
        .map(|n| n.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let canon = std::fs::canonicalize(target).unwrap_or(target.to_path_buf());
    let mut out = Vec::new();
    let all = notes(root, cancel);
    for p in &all {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        if std::fs::canonicalize(p).unwrap_or(p.clone()) == canon {
            continue;
        }
        let Some(text) = read_note(p) else { continue };
        let lower = text.to_lowercase();
        if !lower.contains(&want) {
            continue;
        }
        for (i, l) in text.lines().enumerate() {
            let ll = l.to_lowercase();
            let wiki = links_in(&ll).iter().any(|t| {
                let t = t.trim_end_matches(".md");
                t == want || t == rel || t.rsplit('/').next() == Some(want.as_str())
            });
            let md = !file.is_empty()
                && (ll.contains(&format!("]({file}")) || ll.contains(&format!("/{file})")));
            if wiki || md {
                out.push(Hit {
                    path: p.clone(),
                    line: Some(i),
                    text: snippet(l, &want),
                });
            }
        }
    }
    out
}

/// Every tag in the vault with the number of notes that have it, the most
/// used first.
pub fn all_tags(root: &Path, cancel: &AtomicBool) -> Vec<(String, usize)> {
    let mut counts: std::collections::HashMap<String, usize> = Default::default();
    for p in notes(root, cancel) {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        if let Some(text) = read_note(&p) {
            for t in tags_in(&text) {
                *counts.entry(t.to_lowercase()).or_default() += 1;
            }
        }
    }
    let mut v: Vec<(String, usize)> = counts.into_iter().collect();
    v.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    v
}

/// Replace `[[old]]` (also with a heading or an alias, or with folders)
/// by `[[new]]` in every note of the vault; returns the notes changed.
pub fn rename_links(root: &Path, old: &str, new: &str, cancel: &AtomicBool) -> Vec<PathBuf> {
    let mut changed = Vec::new();
    let old_l = old.to_lowercase();
    for p in notes(root, cancel) {
        let Some(text) = read_note(&p) else { continue };
        if !text.to_lowercase().contains(&old_l) {
            continue;
        }
        let out = replace_links(&text, old, new);
        if out != text {
            // Keep the file's bytes otherwise (line endings stay as they
            // are because the text is edited in place).
            if crate::files::atomic_write_bytes(&p, out.as_bytes()).is_ok() {
                changed.push(p);
            }
        }
    }
    changed
}

pub fn replace_links(text: &str, old: &str, new: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    let old_l = old.to_lowercase();
    while let Some(i) = rest.find("[[") {
        out.push_str(&rest[..i + 2]);
        let after = &rest[i + 2..];
        let Some(j) = after.find("]]") else {
            rest = after;
            continue;
        };
        let inner = &after[..j];
        let (target, _, _) = split_link(inner);
        let last = target.rsplit('/').next().unwrap_or(&target).to_lowercase();
        if !inner.contains('\n') && (target.to_lowercase() == old_l || last == old_l) {
            let start = inner.find(target.as_str()).unwrap_or(0);
            let replaced = if target.contains('/') && !old.contains('/') {
                let cut = target.rfind('/').map_or(0, |k| k + 1);
                format!("{}{new}", &target[..cut])
            } else {
                new.to_string()
            };
            out.push_str(&inner[..start]);
            out.push_str(&replaced);
            out.push_str(&inner[start + target.len()..]);
        } else {
            out.push_str(inner);
        }
        out.push_str("]]");
        rest = &after[j + 2..];
    }
    out.push_str(rest);
    out
}

// ------------------------------------------------------------ daily notes

pub fn daily_path(root: &Path, date: &str) -> PathBuf {
    root.join("Daily").join(format!("{date}.md"))
}

/// Templates in `root/Templates` as (name, path), sorted.
pub fn templates(root: &Path) -> Vec<(String, PathBuf)> {
    let dir = root.join("Templates");
    let mut v: Vec<(String, PathBuf)> = std::fs::read_dir(dir)
        .map(|rd| {
            rd.flatten()
                .map(|e| e.path())
                .filter(|p| p.is_file() && is_note(p))
                .map(|p| (stem(&p), p))
                .collect()
        })
        .unwrap_or_default();
    v.sort();
    v
}

/// Fill a template's `{{title}}`, `{{date}}`, `{{time}}`, `{{weekday}}`
/// and `{{yesterday}}`/`{{tomorrow}}`; `{{cursor}}` is removed and its
/// character offset returned.
pub fn fill(template: &str, title: &str, now: f64) -> (String, Option<usize>) {
    use crate::files::format_time;
    let mut s = template
        .replace("{{title}}", title)
        .replace("{{date}}", &format_time("%Y-%m-%d", now))
        .replace("{{time}}", &format_time("%H:%M", now))
        .replace("{{weekday}}", &format_time("%A", now))
        .replace("{{yesterday}}", &format_time("%Y-%m-%d", now - 86_400.0))
        .replace("{{tomorrow}}", &format_time("%Y-%m-%d", now + 86_400.0));
    let cursor = s.find("{{cursor}}").map(|b| s[..b].chars().count());
    s = s.replace("{{cursor}}", "");
    (s, cursor)
}

pub const DAILY_TEMPLATE: &str = "# {{date}} {{weekday}}\n\n← [[{{yesterday}}]] · [[{{tomorrow}}]] →\n\n## Notes\n\n{{cursor}}\n\n## Tasks\n\n- [ ] \n";
pub const MEETING_TEMPLATE: &str = "# {{title}}\n\n{{date}} {{time}}\n\n## Present\n\n- \n\n## Agenda\n\n1. {{cursor}}\n\n## Decisions\n\n- \n\n## Actions\n\n- [ ] \n";

/// Make the vault folder when it is missing, with a Templates folder that
/// has a daily and a meeting template to start from.
pub fn ensure(root: &Path) -> std::io::Result<()> {
    if root.is_dir() {
        return Ok(());
    }
    std::fs::create_dir_all(root.join("Templates"))?;
    std::fs::write(root.join("Templates/Daily.md"), DAILY_TEMPLATE)?;
    std::fs::write(root.join("Templates/Meeting.md"), MEETING_TEMPLATE)?;
    Ok(())
}

/// The daily note's text for a new day: the vault's Daily template, else
/// the built-in one.
pub fn daily_text(root: &Path, now: f64) -> (String, Option<usize>) {
    let t = std::fs::read_to_string(root.join("Templates/Daily.md"))
        .unwrap_or_else(|_| DAILY_TEMPLATE.to_string());
    fill(&t, &crate::files::format_time("%Y-%m-%d", now), now)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("nirunote-vault-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn links_tags_and_names() {
        assert_eq!(
            split_link("Plan#Goals|the plan"),
            ("Plan".into(), "Goals".into(), "the plan".into())
        );
        assert_eq!(
            links_in("See [[Plan]] and [[Ideas|ideas]].\n```\n[[not]]\n```\n"),
            vec!["Plan".to_string(), "Ideas".into()]
        );
        assert_eq!(
            tags_in("# Heading\nA #todo and #work/plan, not a#b or `#code`.\n"),
            vec!["#todo".to_string(), "#work/plan".into()]
        );
        assert_eq!(clean_name("a/b: c?"), "a/b  c");
        assert_eq!(
            terms("one \"two three\"  Four"),
            vec!["one", "two three", "four"]
        );
    }

    #[test]
    fn search_backlinks_tags_and_resolve() {
        let root = tmp("search");
        std::fs::create_dir_all(root.join("Projects")).unwrap();
        std::fs::create_dir_all(root.join(".git")).unwrap();
        std::fs::write(root.join("Plan.md"), "# Plan\n\nThe kitchen #home plan.\n").unwrap();
        std::fs::write(
            root.join("Projects/Kitchen.md"),
            "Link to [[Plan]] and [[plan#Goals|goals]].\nKitchen budget.\n",
        )
        .unwrap();
        std::fs::write(root.join(".git/x.md"), "kitchen [[Plan]]").unwrap();
        let c = AtomicBool::new(false);
        let all = notes(&root, &c);
        assert_eq!(all.len(), 2);
        let hits = search(&root, "kitchen", &c, 100);
        assert_eq!(hits[0].line, None, "the name match comes first");
        assert_eq!(hits.len(), 3);
        assert!(search(&root, "kitchen budget", &c, 100)
            .iter()
            .any(|h| h.line == Some(1)));
        assert!(search(&root, "\"kitchen budget\"", &c, 100).len() == 1);
        let back = backlinks(&root, &root.join("Plan.md"), &c);
        assert_eq!(back.len(), 1);
        assert_eq!(back[0].line, Some(0));
        assert_eq!(all_tags(&root, &c), vec![("#home".to_string(), 1)]);
        assert_eq!(
            resolve(&root, "kitchen", None, &all),
            Some(root.join("Projects/Kitchen.md"))
        );
        assert_eq!(
            resolve(&root, "Projects/Kitchen", None, &all),
            Some(root.join("Projects/Kitchen.md"))
        );
        assert_eq!(resolve(&root, "nothing", None, &all), None);
        let changed = rename_links(&root, "Plan", "Big plan", &c);
        assert_eq!(changed.len(), 1);
        assert_eq!(
            std::fs::read_to_string(root.join("Projects/Kitchen.md")).unwrap(),
            "Link to [[Big plan]] and [[Big plan#Goals|goals]].\nKitchen budget.\n"
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn templates_and_daily() {
        let root = tmp("daily");
        let v = root.join("Notes");
        ensure(&v).unwrap();
        assert_eq!(templates(&v).len(), 2);
        let (t, cur) = fill("# {{title}}\n{{cursor}}x", "Hello", 0.0);
        assert_eq!(t, "# Hello\nx");
        assert_eq!(cur, Some(8));
        let (d, cur) = daily_text(&v, 86_400.0 * 365.0);
        assert!(d.starts_with("# 1971-01-01"), "{d}");
        assert!(cur.is_some());
        assert!(daily_path(&v, "2026-12-20").ends_with("Daily/2026-12-20.md"));
        assert_eq!(
            replace_links("[[a/Old|x]] [[Older]]", "Old", "New"),
            "[[a/New|x]] [[Older]]"
        );
        std::fs::remove_dir_all(root).unwrap();
    }
}
