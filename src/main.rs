//! NIRUNOTE: a minimal, keyboard-oriented Markdown editor with a styled
//! Preview, for the NIRU suite.
mod app;
mod canvas;
mod codehl;
mod dialogs;
mod doc;
mod editor;
mod export;
mod files;
mod fonts;
mod handoff;
mod images;
mod logo;
mod markdown;
mod nirulink_contract;
mod pdf;
mod preview;
mod settings;
mod spell;
mod table;
mod theme;
mod ui;
mod vault;
mod x;

const USAGE: &str = "usage: nirunote [OPTIONS] [FILE]

  FILE                 open FILE (also: --open FILE)
  --read-only          open a viewer: starts in Preview, cannot edit or save
  --heading TEXT       scroll to the heading TEXT (its title or #anchor slug)
  --preview            start in Preview (editable)
  --new                start with an empty document
  --focus              start in focus mode (full screen)
  --scratchpad         open the scratchpad instance
  --daily              open today's note in the notes folder (~/Notes)
  --search TEXT        open the search of every note with TEXT

Without a window:
  --export FORMAT FILE [--output OUT]
                       write FILE as pdf, html or docx (OUT defaults to
                       FILE with the new extension)
  --check-spelling FILE [--lang sv_SE]
                       list the misspelled words of FILE (language: auto)
  --install-spelling [sv|en] [--user]
                       install the dictionary: the distribution's package
                       (sudo), or with --user a checked download into
                       ~/.local/share/nirunote/dictionaries
  --spell-status       list the dictionaries NIRUNOTE finds
  --version            print the version
  --help               show this help";

#[derive(Debug, Default, PartialEq)]
pub struct Args {
    pub files: Vec<String>,
    pub open: Option<String>,
    pub heading: Option<String>,
    pub scratchpad: bool,
    pub new: bool,
    pub focus: bool,
    pub read_only: bool,
    pub preview: bool,
    pub help: bool,
    pub daily: bool,
    pub search: Option<String>,
}

/// Parse the command line; unknown options are ignored for compatibility.
pub fn parse_args(argv: &[String]) -> Result<Args, String> {
    let mut a = Args::default();
    let mut i = 0;
    let mut only_files = false;
    while i < argv.len() {
        let arg = &argv[i];
        i += 1;
        if only_files || !arg.starts_with('-') || arg == "-" {
            a.files.push(arg.clone());
            continue;
        }
        if arg == "--" {
            only_files = true;
            continue;
        }
        let (name, value) = match arg.split_once('=') {
            Some((n, v)) => (n, Some(v.to_string())),
            None => (arg.as_str(), None),
        };
        if name == "--open" || name == "--heading" || name == "--search" {
            let v = match value {
                Some(v) => v,
                None => {
                    if i >= argv.len() {
                        return Err(format!("{name} needs a value"));
                    }
                    i += 1;
                    argv[i - 1].clone()
                }
            };
            if name == "--open" {
                a.open = Some(v);
            } else if name == "--search" {
                a.search = Some(v);
            } else {
                a.heading = Some(v);
            }
            continue;
        }
        match arg.as_str() {
            "--help" | "-h" => a.help = true,
            "--scratchpad" => a.scratchpad = true,
            "--new" => a.new = true,
            "--focus" => a.focus = true,
            "--read-only" => a.read_only = true,
            "--preview" => a.preview = true,
            "--daily" => a.daily = true,
            _ => {}
        }
    }
    Ok(a)
}

fn core_self_test() -> i32 {
    let check = || -> Result<(), String> {
        let dir = std::env::temp_dir().join(format!("nirunote-core-{}", std::process::id()));
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let p = dir.join("atomic.md");
        files::atomic_write_bytes(&p, b"alpha").map_err(|e| e.to_string())?;
        files::atomic_write_bytes(&p, b"beta").map_err(|e| e.to_string())?;
        if std::fs::read(&p).map_err(|e| e.to_string())? != b"beta" {
            return Err("atomic save mismatch".into());
        }
        let _ = std::fs::remove_dir_all(&dir);
        if theme::palette_for("unknown") != theme::palette_for("dark") {
            return Err("unknown theme fallback mismatch".into());
        }
        let h = |s: &str| markdown::render_markdown(s).html;
        if !h("[ok](https://example.test)").contains("href=\"https://example.test\"") {
            return Err("safe link missing".into());
        }
        for bad in [
            "[bad](javascript:alert(1))",
            "[bad](data:text/html,x)",
            "[bad](file:///etc/passwd)",
        ] {
            if h(bad).contains("href=") {
                return Err(format!("unsafe link remained: {bad}"));
            }
        }
        if h("<small onclick=\"x\">safe</small>").contains("<small onclick=") {
            return Err("attribute HTML remained".into());
        }
        Ok(())
    };
    match check() {
        Ok(()) => {
            println!("NIRUNOTE core self-test: OK");
            0
        }
        Err(e) => {
            eprintln!("NIRUNOTE core self-test: FAILED ({e})");
            1
        }
    }
}

fn spell_self_test() -> i32 {
    let base = spell::resolve("sv", &spell::available())
        .map(|d| d.1)
        .unwrap_or_else(|| files::dictionary_dir().join("sv_SE"));
    match spell::Dictionary::open(&base, None) {
        Some(d) => {
            let good = d.check("Hej");
            let bad = !d.check("asdasdasd");
            if good && bad {
                println!("NIRUNOTE spell runtime self-test: OK (SV)");
                0
            } else {
                eprintln!(
                    "NIRUNOTE spell runtime self-test: FAILED (Hej={good}, asdasdasd_bad={bad})"
                );
                1
            }
        }
        None => {
            eprintln!("NIRUNOTE spell runtime self-test: FAILED (no Swedish dictionary)");
            1
        }
    }
}

/// The value after `name` in argv.
fn value_of(argv: &[String], name: &str) -> Option<String> {
    let i = argv.iter().position(|a| a == name)?;
    argv.get(i + 1).cloned()
}

/// Arguments that are not options or option values.
fn plain_args(argv: &[String], with_value: &[&str]) -> Vec<String> {
    let mut out = Vec::new();
    let mut skip = false;
    for a in argv {
        if skip {
            skip = false;
            continue;
        }
        if with_value.contains(&a.as_str()) {
            skip = true;
            continue;
        }
        if !a.starts_with("--") {
            out.push(a.clone());
        }
    }
    out
}

fn cli_export(argv: &[String]) -> i32 {
    let rest = plain_args(argv, &["--export", "--output", "-o"]);
    let Some(fmt) = value_of(argv, "--export").and_then(|f| export::Format::parse(&f)) else {
        eprintln!("nirunote: --export needs pdf, html or docx");
        return 2;
    };
    let Some(file) = rest.first() else {
        eprintln!("nirunote: --export needs a FILE");
        return 2;
    };
    let src = std::path::PathBuf::from(file);
    let text = match files::load(&src) {
        Ok(l) => l.text,
        Err(e) => {
            eprintln!("nirunote: {e}");
            return 1;
        }
    };
    let out = value_of(argv, "--output")
        .or_else(|| value_of(argv, "-o"))
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| src.with_extension(fmt.ext()));
    let title = export::title_of(&text, &vault::stem(&src));
    match export::export(&text, src.parent(), &title, fmt, &out) {
        Ok(()) => {
            println!("{}", out.display());
            0
        }
        Err(e) => {
            eprintln!("nirunote: {e}");
            1
        }
    }
}

fn cli_check_spelling(argv: &[String]) -> i32 {
    let rest = plain_args(argv, &["--check-spelling", "--lang"]);
    let Some(file) = value_of(argv, "--check-spelling").or_else(|| rest.first().cloned()) else {
        eprintln!("nirunote: --check-spelling needs a FILE");
        return 2;
    };
    let text = match files::load(std::path::Path::new(&file)) {
        Ok(l) => l.text,
        Err(e) => {
            eprintln!("nirunote: {e}");
            return 1;
        }
    };
    let lang = value_of(argv, "--lang").unwrap_or_else(|| "auto".into());
    let c = spell::choose(&lang, None, &text, &spell::available());
    let Some((name, base)) = c.dict else {
        eprintln!(
            "nirunote: no {} dictionary: run nirunote --install-spelling {}",
            spell::language_name(c.missing.as_deref().unwrap_or("sv")),
            c.missing.as_deref().unwrap_or("sv")
        );
        return 3;
    };
    let personal = files::dictionary_dir().join("personal.txt");
    let Some(d) = spell::Dictionary::open(&base, Some(&personal)) else {
        eprintln!("nirunote: {} could not be read", base.display());
        return 1;
    };
    let mut bad = 0;
    let mut seen = std::collections::HashSet::new();
    for (i, line) in text.lines().enumerate() {
        for w in line.split(|c: char| !(c.is_alphabetic() || c == '\'' || c == '-')) {
            let w = w.trim_matches(['\'', '-']);
            if w.chars().count() < 2 || !w.chars().any(char::is_alphabetic) {
                continue;
            }
            if !d.check(w) && seen.insert(w.to_string()) {
                println!("{}: {w}", i + 1);
                bad += 1;
            }
        }
    }
    eprintln!("{bad} unknown word(s), dictionary {name}");
    i32::from(bad > 0)
}

fn cli_install_spelling(argv: &[String]) -> i32 {
    let rest = plain_args(argv, &[]);
    let code = rest.first().map_or("sv", String::as_str);
    let how = if argv.iter().any(|a| a == "--user") {
        spell::How::User
    } else {
        spell::How::System
    };
    match spell::install(code, how, true) {
        Ok(m) => {
            println!("{} spell checking: {m}", spell::language_name(code));
            0
        }
        Err(e) => {
            eprintln!("nirunote: {e}");
            1
        }
    }
}

fn cli_spell_status() -> i32 {
    let a = spell::available();
    if a.is_empty() {
        println!("No dictionaries found. Install one: nirunote --install-spelling sv");
        return 1;
    }
    for (n, p) in a {
        println!(
            "{n}\t{}\t{}",
            spell::language_name(spell::code_of(&n)),
            p.display()
        );
    }
    0
}

fn main() {
    let started = std::time::Instant::now();
    // A handoff from another machine (`nirux handoff`): taken before any
    // thread exists, since it changes the environment.
    let handed = nirulink_contract::take_restore(handoff::APP);
    let argv: Vec<String> = std::env::args().skip(1).collect();
    // Probes for installers and wrappers never open a window.
    if argv.iter().any(|a| a == "--spell-self-test") {
        std::process::exit(spell_self_test());
    }
    if argv.iter().any(|a| a == "--core-self-test") {
        std::process::exit(core_self_test());
    }
    if argv.iter().any(|a| a == "--export") {
        std::process::exit(cli_export(&argv));
    }
    if argv.iter().any(|a| a == "--check-spelling") {
        std::process::exit(cli_check_spelling(&argv));
    }
    if argv.iter().any(|a| a == "--install-spelling") {
        std::process::exit(cli_install_spelling(&argv));
    }
    if argv.iter().any(|a| a == "--spell-status") {
        std::process::exit(cli_spell_status());
    }
    if argv.iter().any(|a| a == "--version" || a == "-V") {
        println!("{} {}", app::APP, app::VERSION);
        return;
    }
    if argv.iter().any(|a| a == "--self-test") {
        match x::X::open(0, 0, 200, 100, "NIRUNOTE self-test") {
            Ok(_) => {
                println!("{} {}: GUI OK", app::APP, app::VERSION);
                return;
            }
            Err(e) => {
                eprintln!("{} {}: GUI FAILED ({e})", app::APP, app::VERSION);
                std::process::exit(1);
            }
        }
    }
    let a = match parse_args(&argv) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("nirunote: {e}");
            eprintln!("{USAGE}");
            std::process::exit(2);
        }
    };
    if a.help {
        println!("{USAGE}");
        return;
    }
    let mut opts = app::Options {
        read_only: a.read_only && !a.scratchpad,
        scratchpad: a.scratchpad,
        preview: a.preview,
        focus: a.focus,
        new: a.new,
        file: a.open.clone().or_else(|| a.files.first().cloned()),
        heading: a.heading.clone(),
        cursor: None,
        daily: a.daily,
        search: a.search.clone(),
    };
    if let Some(r) = &handed {
        let s = handoff::start(r);
        if let Some(f) = s.file {
            // The scratchpad keeps its own note; any other window opens
            // the note it had.
            if !opts.scratchpad {
                opts.file = Some(f.to_string_lossy().into_owned());
                opts.new = false;
            }
            opts.preview |= s.preview;
            opts.cursor = s.cursor;
        }
    }
    match app::App::new(opts, started).and_then(|mut w| w.run_loop()) {
        Ok(()) => {}
        Err(e) => {
            eprintln!("nirunote: {e}");
            // As the 0.x launcher did: the reason a window did not start.
            let dir = files::state_dir();
            let _ = std::fs::create_dir_all(&dir);
            if let Ok(mut f) = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(dir.join("launcher.log"))
            {
                use std::io::Write;
                let _ = writeln!(f, "{} ERROR: {e}", files::local_time("%Y-%m-%d %H:%M:%S"));
            }
            std::process::exit(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(a: &[&str]) -> Vec<String> {
        a.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn the_command_line_of_nirunote_0_7() {
        let a = parse_args(&v(&[
            "notes.md",
            "--read-only",
            "--heading",
            "Key bindings",
        ]))
        .unwrap();
        assert_eq!(a.files, vec!["notes.md"]);
        assert!(a.read_only);
        assert_eq!(a.heading.as_deref(), Some("Key bindings"));
        let a = parse_args(&v(&[
            "--heading=lock",
            "--preview",
            "--open",
            "x.md",
            "--unknown",
        ]))
        .unwrap();
        assert_eq!(a.heading.as_deref(), Some("lock"));
        assert!(a.preview);
        assert_eq!(a.open.as_deref(), Some("x.md"));
        assert!(a.files.is_empty());
        assert_eq!(
            parse_args(&v(&["--", "--weird.md"])).unwrap().files,
            vec!["--weird.md"]
        );
        assert!(parse_args(&v(&["--heading"])).is_err());
        assert!(core_self_test() == 0);
    }
}
