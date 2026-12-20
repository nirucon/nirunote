//! Spell checking in-process with spellbook (a Rust reader of Hunspell
//! dictionaries): no `hunspell` program is needed, only the dictionary files
//! (`LANG.aff` and `LANG.dic`). The user-local folder
//! `~/.local/share/nirunote/dictionaries` is searched first, then the
//! distribution's. A personal word list (`personal.txt`) is shared by all
//! languages.
//!
//! The language is chosen per document: the setting `auto` looks at the text
//! (common words and letters of Swedish and English) and a language picked
//! by hand for a file is remembered for it. When the dictionary for the
//! language is missing, [`install`] installs the distribution's package
//! (through `pkexec`, or `sudo` in a terminal) or downloads a pinned copy of
//! LibreOffice's dictionary for this user only.
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

pub const SYSTEM_DIRS: [&str; 3] = [
    "/usr/share/hunspell",
    "/usr/share/myspell/dicts",
    "/usr/share/myspell",
];

pub struct Dictionary {
    /// `sv_SE`, `en_US`, ...
    pub name: String,
    inner: spellbook::Dictionary,
    personal: Option<PathBuf>,
    pub personal_words: Mutex<HashSet<String>>,
}

/// Dictionary text in the encoding its `.aff` names (`SET`): UTF-8 or
/// ISO 8859-1/15 (older dictionaries).
fn decode(bytes: &[u8], latin: bool) -> String {
    if latin {
        bytes.iter().map(|b| *b as char).collect()
    } else {
        String::from_utf8_lossy(bytes).into_owned()
    }
}

fn is_latin(aff: &[u8]) -> bool {
    let head = String::from_utf8_lossy(&aff[..aff.len().min(4096)]).to_uppercase();
    head.lines().any(|l| {
        let l = l.trim();
        l.starts_with("SET ISO8859-1")
            || l.starts_with("SET ISO-8859-1")
            || l.starts_with("SET ISO8859-15")
            || l.starts_with("SET ISO-8859-15")
    })
}

impl Dictionary {
    pub fn open(base: &Path, personal: Option<&Path>) -> Option<Dictionary> {
        let b = base.to_string_lossy().into_owned();
        let aff = std::fs::read(format!("{b}.aff")).ok()?;
        let dic = std::fs::read(format!("{b}.dic")).ok()?;
        let latin = is_latin(&aff);
        let inner = spellbook::Dictionary::new(&decode(&aff, latin), &decode(&dic, latin)).ok()?;
        let mut words = HashSet::new();
        if let Some(p) = personal {
            if let Ok(t) = std::fs::read_to_string(p) {
                words = t
                    .lines()
                    .map(|w| w.trim().to_lowercase())
                    .filter(|w| !w.is_empty())
                    .collect();
            }
        }
        Some(Dictionary {
            name: base
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
            inner,
            personal: personal.map(Path::to_path_buf),
            personal_words: Mutex::new(words),
        })
    }

    /// Check one word (microseconds: painting asks directly).
    pub fn check(&self, word: &str) -> bool {
        let key = word.to_lowercase();
        if self.personal_words.lock().unwrap().contains(&key) {
            return true;
        }
        self.inner.check(word)
    }

    /// The editor's lookup: always known now.
    pub fn cached(&self, word: &str) -> Option<bool> {
        Some(self.check(word))
    }

    pub fn add_word(&self, word: &str) {
        let w = word.trim();
        let Some(p) = &self.personal else { return };
        if w.is_empty() {
            return;
        }
        let key = w.to_lowercase();
        let mut words = self.personal_words.lock().unwrap();
        if !words.contains(&key) {
            if let Some(d) = p.parent() {
                let _ = std::fs::create_dir_all(d);
            }
            use std::io::Write;
            if let Ok(mut f) = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(p)
            {
                let _ = writeln!(f, "{w}");
            }
            words.insert(key);
        }
    }

    pub fn ignore(&self, word: &str) {
        self.personal_words
            .lock()
            .unwrap()
            .insert(word.to_lowercase());
    }

    /// "…/sv_SE" -> "sv".
    pub fn language(&self) -> String {
        self.name
            .split(['_', '-'])
            .next()
            .unwrap_or("")
            .to_lowercase()
    }
}

/// Suggestions, at most `n`, given up after 1.5 s (a long compound word can
/// take a while; the menu must open anyway).
pub fn suggest(d: &Arc<Dictionary>, word: &str, n: usize) -> Vec<String> {
    let (tx, rx) = std::sync::mpsc::channel();
    let (d, w) = (d.clone(), word.to_string());
    std::thread::spawn(move || {
        let mut out = Vec::new();
        d.inner.suggest(&w, &mut out);
        let _ = tx.send(out);
    });
    let mut v = rx
        .recv_timeout(std::time::Duration::from_millis(1500))
        .unwrap_or_default();
    v.truncate(n);
    v
}

// ------------------------------------------------------------ dictionaries

fn system_dirs() -> Vec<PathBuf> {
    if let Some(v) = std::env::var_os("NIRUNOTE_SYSTEM_DICTS") {
        return std::env::split_paths(&v).collect();
    }
    SYSTEM_DIRS.iter().map(PathBuf::from).collect()
}

/// Installed dictionaries as (name, base path), the user's folder first;
/// a name is listed once.
pub fn available() -> Vec<(String, PathBuf)> {
    let mut out: Vec<(String, PathBuf)> = Vec::new();
    let dirs = std::iter::once(crate::files::dictionary_dir()).chain(system_dirs());
    for d in dirs {
        let Ok(rd) = std::fs::read_dir(&d) else {
            continue;
        };
        let mut names: Vec<String> = rd
            .flatten()
            .filter_map(|e| {
                let n = e.file_name().to_string_lossy().into_owned();
                n.strip_suffix(".aff").map(str::to_string)
            })
            .filter(|n| !n.starts_with("hyph") && !n.starts_with("th_"))
            .filter(|n| d.join(format!("{n}.dic")).is_file())
            .collect();
        names.sort();
        for n in names {
            if !out.iter().any(|(x, _)| *x == n) {
                out.push((n.clone(), d.join(&n)));
            }
        }
    }
    out
}

/// The best dictionary for a language code ("sv" -> sv_SE first).
pub fn resolve(code: &str, avail: &[(String, PathBuf)]) -> Option<(String, PathBuf)> {
    let preferred = match code {
        "sv" => "sv_SE",
        "en" => "en_US",
        other => other,
    };
    avail
        .iter()
        .find(|(n, _)| n == preferred)
        .or_else(|| avail.iter().find(|(n, _)| n == code))
        .or_else(|| {
            avail
                .iter()
                .find(|(n, _)| n.split(['_', '-']).next() == Some(code))
        })
        .cloned()
}

pub fn code_of(name: &str) -> &str {
    name.split(['_', '-']).next().unwrap_or(name)
}

pub fn language_name(code: &str) -> String {
    match code {
        "sv" => "Swedish".into(),
        "en" => "English".into(),
        "de" => "German".into(),
        "fi" => "Finnish".into(),
        "nb" | "no" | "nn" => "Norwegian".into(),
        "da" => "Danish".into(),
        "fr" => "French".into(),
        "es" => "Spanish".into(),
        other => other.to_string(),
    }
}

// ------------------------------------------------------------ detection

const SV: [&str; 40] = [
    "och", "att", "det", "som", "är", "på", "för", "med", "inte", "jag", "har", "till", "av",
    "den", "om", "var", "ett", "kan", "så", "men", "vi", "du", "hon", "han", "eller", "från",
    "när", "ska", "också", "här", "nu", "bara", "sig", "vad", "efter", "mycket", "måste", "detta",
    "dem", "skulle",
];
const EN: [&str; 40] = [
    "the", "and", "to", "of", "is", "in", "that", "it", "for", "you", "with", "on", "this", "are",
    "be", "was", "not", "have", "as", "but", "at", "from", "or", "an", "will", "can", "we", "they",
    "which", "would", "there", "their", "what", "about", "when", "should", "these", "has", "been",
    "your",
];

/// "sv" or "en" from common words (and å, ä, ö) in the first 20,000
/// characters, or None when the text says too little.
pub fn detect(text: &str) -> Option<&'static str> {
    let mut sv = 0usize;
    let mut en = 0usize;
    let mut letters = 0usize;
    for w in text
        .chars()
        .take(20_000)
        .collect::<String>()
        .split(|c: char| !c.is_alphabetic())
    {
        if w.is_empty() {
            continue;
        }
        let l = w.to_lowercase();
        if SV.contains(&l.as_str()) {
            sv += 2;
        }
        if EN.contains(&l.as_str()) {
            en += 2;
        }
        if l.contains(['å', 'ä', 'ö']) {
            letters += 1;
        }
    }
    sv += letters;
    if sv + en < 4 {
        return None;
    }
    if sv >= en * 3 / 2 + 2 {
        Some("sv")
    } else if en >= sv * 3 / 2 + 2 {
        Some("en")
    } else {
        None
    }
}

/// What dictionary a document gets.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Choice {
    /// The dictionary to load (`sv_SE`), if one is installed.
    pub dict: Option<(String, PathBuf)>,
    /// Chosen from the text (setting `auto`).
    pub auto: bool,
    /// The language code that has no dictionary installed.
    pub missing: Option<String>,
}

/// `setting` is `auto` or a dictionary name; `per_file` a name picked for
/// this file. Without a clear language `auto` takes Swedish, else English.
pub fn choose(
    setting: &str,
    per_file: Option<&str>,
    text: &str,
    avail: &[(String, PathBuf)],
) -> Choice {
    if let Some(n) = per_file.filter(|n| !n.is_empty() && *n != "auto") {
        if let Some(d) = avail.iter().find(|(x, _)| x == n) {
            return Choice {
                dict: Some(d.clone()),
                auto: false,
                missing: None,
            };
        }
        return Choice {
            dict: None,
            auto: false,
            missing: Some(code_of(n).to_string()),
        };
    }
    if setting != "auto" && !setting.is_empty() {
        if let Some(d) = avail.iter().find(|(x, _)| x == setting) {
            return Choice {
                dict: Some(d.clone()),
                auto: false,
                missing: None,
            };
        }
        return match resolve(code_of(setting), avail) {
            Some(d) => Choice {
                dict: Some(d),
                auto: false,
                missing: None,
            },
            None => Choice {
                dict: None,
                auto: false,
                missing: Some(code_of(setting).to_string()),
            },
        };
    }
    let code = detect(text).unwrap_or(if resolve("sv", avail).is_some() || avail.is_empty() {
        "sv"
    } else {
        "en"
    });
    match resolve(code, avail) {
        Some(d) => Choice {
            dict: Some(d),
            auto: true,
            missing: None,
        },
        None => Choice {
            dict: None,
            auto: true,
            missing: Some(code.to_string()),
        },
    }
}

// ------------------------------------------------------------ status

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum State {
    Off,
    Starting,
    Ready,
    Unavailable,
    Installing,
}

pub fn status_text(
    enabled: bool,
    state: State,
    dict: Option<&Dictionary>,
    hint: &str,
    large: bool,
) -> String {
    if !enabled || state == State::Off {
        return "Spelling: off".into();
    }
    if large {
        return "Spelling: paused (large document)".into();
    }
    match (state, dict) {
        (State::Ready, Some(d)) => {
            if hint.is_empty() {
                format!("Spelling: {}", d.language())
            } else {
                format!("Spelling: {} ({hint})", d.language())
            }
        }
        (State::Starting, _) => "Spelling: starting…".into(),
        (State::Installing, _) => format!("Spelling: {hint}"),
        _ => {
            if hint.is_empty() {
                "Spelling: unavailable".into()
            } else {
                format!("Spelling: {hint}")
            }
        }
    }
}

// ------------------------------------------------------------ installing

/// The distribution family from os-release: "debian", "arch", "void" or
/// "" (NIRUNOTE_OS_RELEASE names another file, for tests).
pub fn distro() -> &'static str {
    let path = std::env::var("NIRUNOTE_OS_RELEASE").unwrap_or_else(|_| "/etc/os-release".into());
    let text = std::fs::read_to_string(path).unwrap_or_default();
    distro_of(&text)
}

pub fn distro_of(os_release: &str) -> &'static str {
    let mut ids = String::new();
    for l in os_release.lines() {
        if let Some(v) = l.strip_prefix("ID=").or_else(|| l.strip_prefix("ID_LIKE=")) {
            ids.push(' ');
            ids.push_str(&v.trim_matches('"').to_lowercase());
        }
    }
    let has = |w: &str| ids.split_whitespace().any(|x| x == w);
    if has("void") {
        "void"
    } else if has("arch") || has("archlinux") || has("manjaro") || has("endeavouros") {
        "arch"
    } else if has("debian") || has("ubuntu") {
        "debian"
    } else {
        ""
    }
}

/// The distribution's packages for a language (None: it has none, such as
/// Swedish on Arch, where the dictionary is downloaded).
pub fn packages(distro: &str, code: &str) -> Option<Vec<&'static str>> {
    Some(match (distro, code) {
        ("debian", "sv") => vec!["hunspell", "hunspell-sv"],
        ("debian", "en") => vec!["hunspell", "hunspell-en-us"],
        ("void", "sv") => vec!["hunspell", "hunspell-sv"],
        ("void", "en") => vec!["hunspell", "hunspell-en_US"],
        ("arch", "en") => vec!["hunspell", "hunspell-en_us"],
        _ => return None,
    })
}

/// The package manager command that installs `pkgs` (without pkexec/sudo).
pub fn install_command(distro: &str, pkgs: &[&str]) -> Vec<String> {
    let head: &[&str] = match distro {
        "debian" => &["apt-get", "install", "-y"],
        "void" => &["xbps-install", "-Sy"],
        _ => &["pacman", "-S", "--needed", "--noconfirm"],
    };
    head.iter().chain(pkgs).map(|s| s.to_string()).collect()
}

/// LibreOffice's dictionaries (the same files as Debian's hunspell-sv),
/// pinned to a tag and checked against SHA-256 before they are used.
const DICT_TAG: &str = "libreoffice-25.8.3.2";
const DOWNLOADS: [(&str, &str, &str, &str); 5] = [
    (
        "sv",
        "sv_SE/sv_SE.aff",
        "sv_SE.aff",
        "b721c9d44bee912feb182b601a1bc2ae3e7dffef660f4130cf2751867488a9dd",
    ),
    (
        "sv",
        "sv_SE/sv_SE.dic",
        "sv_SE.dic",
        "8bf485a6b0be30bd901d7acbdc1a8ee9c70471885b476f2e42eeba6fe2959bee",
    ),
    (
        "sv",
        "sv_SE/LICENSE_sv_SE.txt",
        "LICENSE-sv_SE.txt",
        "19a8bb060a50a0946aa33124608faf95ab215259b8b96b9f797b18a5ffa41599",
    ),
    (
        "en",
        "en/en_US.aff",
        "en_US.aff",
        "e746c882dd6f303c2c46e7452804b9201115a6942cfeb15f18f8edf774d2e24e",
    ),
    (
        "en",
        "en/en_US.dic",
        "en_US.dic",
        "f0b1a234bd178bdd01875b2a392a9647f888b8fe879f79c52aae62c2759b3647",
    ),
];

pub fn can_download(code: &str) -> bool {
    DOWNLOADS.iter().any(|d| d.0 == code)
}

fn sha256_file(p: &Path) -> Option<String> {
    let out = std::process::Command::new("sha256sum")
        .arg(p)
        .stderr(std::process::Stdio::null())
        .output()
        .ok()?;
    String::from_utf8_lossy(&out.stdout)
        .split_whitespace()
        .next()
        .map(str::to_string)
}

fn fetch(url: &str, to: &Path) -> bool {
    let to_s = to.to_string_lossy().into_owned();
    let curl = std::process::Command::new("curl")
        .args(["-fsSL", "--max-time", "120", "-o", &to_s, url])
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();
    if curl.map(|s| s.success()).unwrap_or(false) {
        return true;
    }
    std::process::Command::new("wget")
        .args(["-q", "-T", "120", "-O", &to_s, url])
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

/// Download the pinned dictionary of `code` into `dir` (the user's folder),
/// verified; nothing is left half-written.
pub fn download(code: &str, dir: &Path) -> Result<String, String> {
    let base = std::env::var("NIRUNOTE_DICT_URL").unwrap_or_else(|_| {
        format!("https://raw.githubusercontent.com/LibreOffice/dictionaries/{DICT_TAG}")
    });
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let mut done: Vec<(PathBuf, PathBuf)> = Vec::new();
    for (c, rel, name, sum) in DOWNLOADS {
        if c != code || name.is_empty() {
            continue;
        }
        let tmp = dir.join(format!(".{name}.part"));
        if !fetch(&format!("{base}/{rel}"), &tmp) {
            let _ = std::fs::remove_file(&tmp);
            for (t, _) in &done {
                let _ = std::fs::remove_file(t);
            }
            return Err("the download failed (no network, or curl/wget missing)".into());
        }
        if sha256_file(&tmp).as_deref() != Some(sum) {
            let _ = std::fs::remove_file(&tmp);
            for (t, _) in &done {
                let _ = std::fs::remove_file(t);
            }
            return Err(format!(
                "{name} did not match its checksum; nothing was installed"
            ));
        }
        done.push((tmp, dir.join(name)));
    }
    if done.is_empty() {
        return Err(format!("no download for {}", language_name(code)));
    }
    for (t, f) in &done {
        std::fs::rename(t, f).map_err(|e| format!("{}: {e}", f.display()))?;
    }
    Ok(format!(
        "{} dictionary downloaded to {}",
        language_name(code),
        dir.display()
    ))
}

fn euid() -> u32 {
    unsafe { libc::geteuid() }
}

fn have(cmd: &str) -> bool {
    std::env::var_os("PATH")
        .is_some_and(|p| std::env::split_paths(&p).any(|d| d.join(cmd).is_file()))
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum How {
    /// The distribution's package (pkexec in the window, sudo in a
    /// terminal); falls back to the download where there is no package.
    System,
    /// The pinned download into the user's folder, no password.
    User,
}

/// Install the dictionary for `code` (blocking: a worker thread or the
/// command line). `terminal` uses sudo instead of pkexec.
pub fn install(code: &str, how: How, terminal: bool) -> Result<String, String> {
    let user_dir = crate::files::dictionary_dir();
    let d = distro();
    let pkgs = packages(d, code);
    if how == How::User || pkgs.is_none() {
        if !can_download(code) {
            return Err(format!(
                "no {} dictionary is known for this system; install your distribution's hunspell dictionary",
                language_name(code)
            ));
        }
        let msg = download(code, &user_dir)?;
        return Ok(if how == How::System {
            format!("{msg} (this distribution has no package for it)")
        } else {
            msg
        });
    }
    let pkgs = pkgs.unwrap_or_default();
    let mut argv = install_command(d, &pkgs);
    if euid() != 0 {
        let elevate = if terminal && have("sudo") {
            "sudo"
        } else if have("pkexec") {
            "pkexec"
        } else if have("sudo") {
            "sudo"
        } else {
            return Err(format!(
                "pkexec is missing: run `nirux spell install {code}` or `sudo {}` in a terminal",
                argv.join(" ")
            ));
        };
        argv.insert(0, elevate.to_string());
    }
    let mut c = std::process::Command::new(&argv[0]);
    c.args(&argv[1..]);
    if !terminal {
        c.stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
    }
    let status = c.status().map_err(|e| format!("{}: {e}", argv[0]))?;
    if !status.success() {
        return Err(match status.code() {
            Some(126) => "cancelled".to_string(),
            Some(127) if argv[0] == "pkexec" => {
                format!("no password prompt is available (no polkit agent): run `nirux spell install {code}` or `nirunote --install-spelling {code}` in a terminal, or choose For me only")
            }
            _ => format!("`{}` failed", argv.join(" ")),
        });
    }
    if resolve(code, &available()).is_some() {
        Ok(format!("installed {}", pkgs.join(" ")))
    } else {
        Err(format!(
            "{} was installed but no {} dictionary was found",
            pkgs.join(" "),
            language_name(code)
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_lines_say_what_is_missing() {
        assert_eq!(
            status_text(false, State::Off, None, "", false),
            "Spelling: off"
        );
        assert_eq!(
            status_text(
                true,
                State::Unavailable,
                None,
                "Swedish not installed, click to install",
                false
            ),
            "Spelling: Swedish not installed, click to install"
        );
        assert_eq!(
            status_text(true, State::Starting, None, "", true),
            "Spelling: paused (large document)"
        );
    }

    #[test]
    fn detects_swedish_and_english() {
        assert_eq!(
            detect("Det här är en anteckning om mötet och vad vi ska göra efter jul."),
            Some("sv")
        );
        assert_eq!(
            detect("This is a note about the meeting and what we should do after it."),
            Some("en")
        );
        assert_eq!(detect("# TODO\n\n- x"), None);
    }

    #[test]
    fn chooses_per_file_setting_and_auto() {
        let avail = vec![
            ("en_US".to_string(), PathBuf::from("/d/en_US")),
            ("sv_SE".to_string(), PathBuf::from("/d/sv_SE")),
        ];
        let c = choose("auto", None, "the meeting and what we should do", &avail);
        assert_eq!(c.dict.unwrap().0, "en_US");
        assert!(c.auto);
        let c = choose("auto", None, "kort", &avail);
        assert_eq!(c.dict.unwrap().0, "sv_SE");
        let c = choose("auto", Some("en_US"), "och att det som är på", &avail);
        assert_eq!(c.dict.unwrap().0, "en_US");
        assert!(!c.auto);
        let only_en = vec![("en_US".to_string(), PathBuf::from("/d/en_US"))];
        let c = choose("auto", None, "och att det som är på för med", &only_en);
        assert_eq!(c.missing.as_deref(), Some("sv"));
        let c = choose("sv_SE", None, "", &only_en);
        assert_eq!(c.missing.as_deref(), Some("sv"));
    }

    #[test]
    fn distributions_and_packages() {
        assert_eq!(distro_of("ID=debian\n"), "debian");
        assert_eq!(distro_of("ID=ubuntu\nID_LIKE=debian\n"), "debian");
        assert_eq!(distro_of("ID=\"arch\"\n"), "arch");
        assert_eq!(distro_of("ID=\"void\"\n"), "void");
        assert_eq!(distro_of("ID=fedora\n"), "");
        assert_eq!(
            packages("debian", "sv").unwrap(),
            vec!["hunspell", "hunspell-sv"]
        );
        assert!(packages("arch", "sv").is_none());
        assert!(can_download("sv"));
        assert_eq!(
            install_command("void", &["hunspell-sv"]),
            vec!["xbps-install", "-Sy", "hunspell-sv"]
        );
    }

    #[test]
    fn a_small_dictionary_checks_and_suggests() {
        let dir = std::env::temp_dir().join(format!("nirunote-spell-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("xx_XX.aff"),
            "SET UTF-8\nTRY esianrtolcdugmphbyfvkwz\n",
        )
        .unwrap();
        std::fs::write(dir.join("xx_XX.dic"), "3\nhej\nwrong\nkärlek\n").unwrap();
        let d = Arc::new(Dictionary::open(&dir.join("xx_XX"), None).unwrap());
        assert!(d.check("hej") && d.check("Hej") && d.check("kärlek"));
        assert!(!d.check("wrongg"));
        assert!(suggest(&d, "wrongg", 5).contains(&"wrong".to_string()));
        d.ignore("wrongg");
        assert!(d.check("wrongg"));
        assert_eq!(d.language(), "xx");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
