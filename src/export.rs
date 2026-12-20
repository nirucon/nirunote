//! Export a note as HTML (one self-contained file: the images are inside),
//! DOCX (Office Open XML written here, no office suite needed) and PDF
//! (see `pdf.rs`). Every format starts from the Preview's renderer, so an
//! export looks like the Preview.
use crate::markdown;
use crate::preview::{parse_html, Node};
use std::collections::HashMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Format {
    Html,
    Pdf,
    Docx,
}

impl Format {
    pub fn ext(self) -> &'static str {
        match self {
            Format::Html => "html",
            Format::Pdf => "pdf",
            Format::Docx => "docx",
        }
    }
    pub fn parse(s: &str) -> Option<Format> {
        match s.to_ascii_lowercase().as_str() {
            "html" | "htm" => Some(Format::Html),
            "pdf" => Some(Format::Pdf),
            "docx" | "word" => Some(Format::Docx),
            _ => None,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Format::Html => "HTML",
            Format::Pdf => "PDF",
            Format::Docx => "Word (DOCX)",
        }
    }
}

/// The document title: the first heading, else the file name.
pub fn title_of(text: &str, fallback: &str) -> String {
    markdown::extract_headings(text)
        .first()
        .map(|h| h.2.clone())
        .unwrap_or_else(|| fallback.to_string())
}

/// Write `text` (a note in `base`) as `fmt` to `out`.
pub fn export(
    text: &str,
    base: Option<&Path>,
    title: &str,
    fmt: Format,
    out: &Path,
) -> Result<(), String> {
    let bytes = match fmt {
        Format::Html => html(text, base, title).into_bytes(),
        Format::Docx => docx(text, base, title),
        Format::Pdf => crate::pdf::pdf(text, base, title)?,
    };
    crate::files::atomic_write_bytes(out, &bytes).map_err(|e| format!("{}: {e}", out.display()))
}

/// Nirufont icons in the renderer's output become ordinary symbols.
fn plain_symbols(s: &str) -> String {
    s.chars().map(crate::fonts::plain).collect()
}

/// `wiki:Name#heading` links in exported files point at `Name.md`.
fn wiki_href(target: &str, ext: &str) -> String {
    let (t, frag) = target.split_once('#').unwrap_or((target, ""));
    let t = t.trim_end_matches(".md");
    let mut s = format!("{t}.{ext}");
    if !frag.is_empty() {
        s.push('#');
        s.push_str(&markdown::slugify(frag, None));
    }
    s
}

// ------------------------------------------------------------ base64

pub fn base64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::with_capacity(data.len().div_ceil(3) * 4);
    for c in data.chunks(3) {
        let n = (c[0] as u32) << 16
            | (*c.get(1).unwrap_or(&0) as u32) << 8
            | *c.get(2).unwrap_or(&0) as u32;
        s.push(T[(n >> 18) as usize & 63] as char);
        s.push(T[(n >> 12) as usize & 63] as char);
        s.push(if c.len() > 1 {
            T[(n >> 6) as usize & 63] as char
        } else {
            '='
        });
        s.push(if c.len() > 2 {
            T[n as usize & 63] as char
        } else {
            '='
        });
    }
    s
}

fn mime(path: &str) -> Option<&'static str> {
    let l = path.to_ascii_lowercase();
    let l = l.split(['?', '#']).next().unwrap_or("");
    Some(if l.ends_with(".png") {
        "image/png"
    } else if l.ends_with(".jpg") || l.ends_with(".jpeg") {
        "image/jpeg"
    } else if l.ends_with(".gif") {
        "image/gif"
    } else if l.ends_with(".webp") {
        "image/webp"
    } else if l.ends_with(".svg") {
        "image/svg+xml"
    } else {
        return None;
    })
}

fn local_image(src: &str, base: Option<&Path>) -> Option<(PathBuf, Vec<u8>)> {
    let l = src.to_ascii_lowercase();
    if l.starts_with("http://") || l.starts_with("https://") || l.starts_with("data:") {
        return None;
    }
    let p = crate::images::local_path(src, base)?;
    let m = std::fs::metadata(&p).ok()?;
    if !m.is_file() || m.len() > 20 * 1024 * 1024 {
        return None;
    }
    let d = std::fs::read(&p).ok()?;
    Some((p, d))
}

// ------------------------------------------------------------ HTML

const CSS: &str = r#"
:root { color-scheme: light dark; --fg:#1f2328; --bg:#ffffff; --muted:#656d76; --panel:#f6f8fa; --border:#d0d7de; --link:#0969da; }
@media (prefers-color-scheme: dark) { :root { --fg:#e6edf3; --bg:#0d1117; --muted:#8d96a0; --panel:#161b22; --border:#30363d; --link:#4493f8; } }
html { background: var(--bg); color: var(--fg); }
body { font: 16px/1.6 "Nirufont Sans", system-ui, -apple-system, "Segoe UI", sans-serif; max-width: 46em; margin: 2.5em auto; padding: 0 1.2em; }
h1, h2, h3, h4, h5, h6 { line-height: 1.25; margin: 1.4em 0 .5em; }
h1 { font-size: 1.75em; } h2 { font-size: 1.4em; } h3 { font-size: 1.18em; } h4 { font-size: 1.05em; }
a { color: var(--link); text-decoration: none; } a:hover { text-decoration: underline; }
code, pre, kbd { font-family: "Nirufont Mono", ui-monospace, "DejaVu Sans Mono", monospace; font-size: .9em; }
code { background: var(--panel); padding: .1em .35em; border-radius: 4px; }
pre { margin: 0; white-space: pre-wrap; }
table.code { background: var(--panel); border-radius: 6px; margin: .8em 0; }
table.code td { padding: .7em 1em; }
p.lang { color: var(--muted); font-size: .8em; margin: .8em 0 -.6em; text-transform: uppercase; letter-spacing: .05em; }
table.quote, table.alert { margin: .8em 0; border-collapse: collapse; }
td.qbar { border-left: 4px solid var(--border); padding: 0 1em; color: var(--muted); }
td[class^="a-"] { border-left: 4px solid var(--border); padding: .3em 1em; background: var(--panel); }
td.a-note { border-color: #0969da; } td.a-tip { border-color: #1a7f37; } td.a-important { border-color: #8250df; }
td.a-warning { border-color: #9a6700; } td.a-caution { border-color: #cf222e; }
table.grid { border-collapse: collapse; margin: .8em 0; }
table.grid th, table.grid td { border: 1px solid var(--border); padding: .35em .7em; }
table.grid tr.odd td { background: var(--panel); }
img { max-width: 100%; height: auto; }
hr { border: 0; border-top: 1px solid var(--border); margin: 1.6em 0; }
p.end { margin-bottom: 0; }
.tk { color: #cf222e; } .ts { color: #0a3069; } .tc { color: var(--muted); font-style: italic; }
.tn, .tp { color: #953800; } .tb, .th { color: #0550ae; } .tf { color: #8250df; } .ta { color: #116329; } .td { color: #82071e; }
.done { color: #1a7f37; } .todo { color: var(--muted); }
@media (prefers-color-scheme: dark) { .tk { color: #ff7b72; } .ts { color: #a5d6ff; } .tn, .tp { color: #ffa657; } .tb, .th { color: #79c0ff; } .tf { color: #d2a8ff; } .ta { color: #7ee787; } .td { color: #ffa198; } }
@media print { body { margin: 0; max-width: none; } a { color: inherit; } }
"#;

fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// One HTML file that needs nothing else: local images are embedded as
/// data URIs and wiki links point at the notes' `.html` exports.
pub fn html(text: &str, base: Option<&Path>, title: &str) -> String {
    let r = markdown::render_markdown(text);
    let mut body = plain_symbols(&r.html);
    // Rewrite src="..." of local images and href="wiki:...".
    let mut out = String::with_capacity(body.len());
    let mut rest = body.as_str();
    loop {
        let src = rest.find(" src=\"");
        let wiki = rest.find(" href=\"wiki:");
        let (at, is_src) = match (src, wiki) {
            (Some(a), Some(b)) if b < a => (b, false),
            (Some(a), _) => (a, true),
            (None, Some(b)) => (b, false),
            (None, None) => break,
        };
        let start = at + if is_src { 6 } else { 7 };
        out.push_str(&rest[..start]);
        let after = &rest[start..];
        let end = after.find('"').unwrap_or(after.len());
        let raw = markdown::unescape(&after[..end]);
        if is_src {
            match local_image(&raw, base)
                .and_then(|(p, d)| mime(&p.to_string_lossy()).map(|m| (m, d)))
            {
                Some((m, d)) => {
                    let _ = write!(out, "data:{m};base64,{}", base64(&d));
                }
                None => out.push_str(&after[..end]),
            }
        } else {
            out.push_str(&esc(&wiki_href(raw.trim_start_matches("wiki:"), "html")));
        }
        rest = &after[end..];
    }
    out.push_str(rest);
    body = out;
    format!(
        "<!DOCTYPE html>\n<html>\n<head>\n<meta charset=\"utf-8\">\n<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n<meta name=\"generator\" content=\"NIRUNOTE {}\">\n<title>{}</title>\n<style>{CSS}</style>\n</head>\n<body>\n{body}\n</body>\n</html>\n",
        crate::app::VERSION,
        esc(title)
    )
}

// ------------------------------------------------------------ ZIP

pub fn crc32(data: &[u8]) -> u32 {
    static TABLE: std::sync::OnceLock<[u32; 256]> = std::sync::OnceLock::new();
    let t = TABLE.get_or_init(|| {
        let mut t = [0u32; 256];
        for (i, v) in t.iter_mut().enumerate() {
            let mut c = i as u32;
            for _ in 0..8 {
                c = if c & 1 != 0 {
                    0xEDB8_8320 ^ (c >> 1)
                } else {
                    c >> 1
                };
            }
            *v = c;
        }
        t
    });
    let mut c = 0xFFFF_FFFFu32;
    for b in data {
        c = t[((c ^ *b as u32) & 0xff) as usize] ^ (c >> 8);
    }
    !c
}

/// A ZIP archive (deflate, or stored for data that does not shrink).
pub fn zip(files: &[(&str, Vec<u8>)]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut central = Vec::new();
    for (name, data) in files {
        let crc = crc32(data);
        let packed = miniz_oxide::deflate::compress_to_vec(data, 6);
        let (method, body): (u16, &[u8]) = if packed.len() < data.len() {
            (8, &packed)
        } else {
            (0, data)
        };
        let off = out.len() as u32;
        let n = name.as_bytes();
        let header = |sig: u32, central: bool| -> Vec<u8> {
            let mut h = Vec::new();
            h.extend(sig.to_le_bytes());
            if central {
                h.extend(20u16.to_le_bytes());
            }
            h.extend(20u16.to_le_bytes()); // version needed
            h.extend(0x0800u16.to_le_bytes()); // UTF-8 names
            h.extend(method.to_le_bytes());
            h.extend(0u16.to_le_bytes()); // time
            h.extend(0x5A21u16.to_le_bytes()); // date 2025-01-01
            h.extend(crc.to_le_bytes());
            h.extend((body.len() as u32).to_le_bytes());
            h.extend((data.len() as u32).to_le_bytes());
            h.extend((n.len() as u16).to_le_bytes());
            h.extend(0u16.to_le_bytes()); // extra
            if central {
                h.extend(0u16.to_le_bytes()); // comment
                h.extend(0u16.to_le_bytes()); // disk
                h.extend(0u16.to_le_bytes()); // internal attrs
                h.extend(0u32.to_le_bytes()); // external attrs
                h.extend(off.to_le_bytes());
            }
            h.extend(n);
            h
        };
        out.extend(header(0x0403_4b50, false));
        out.extend_from_slice(body);
        central.extend(header(0x0201_4b50, true));
    }
    let cd_off = out.len() as u32;
    let cd_len = central.len() as u32;
    out.extend(central);
    out.extend(0x0605_4b50u32.to_le_bytes());
    out.extend([0u8; 4]);
    out.extend((files.len() as u16).to_le_bytes());
    out.extend((files.len() as u16).to_le_bytes());
    out.extend(cd_len.to_le_bytes());
    out.extend(cd_off.to_le_bytes());
    out.extend(0u16.to_le_bytes());
    out
}

// ------------------------------------------------------------ DOCX

fn x(s: &str) -> String {
    esc(s).replace('\'', "&apos;")
}

#[derive(Clone, Default)]
struct Style {
    bold: bool,
    italic: bool,
    code: bool,
    strike: bool,
    sup: bool,
    sub: bool,
    small: bool,
    mark: bool,
    color: Option<&'static str>,
    link: Option<String>,
}

struct Docx<'a> {
    base: Option<&'a Path>,
    body: String,
    rels: Vec<(String, String, String)>, // id, type, target(+mode)
    media: Vec<(String, Vec<u8>)>,
    nums: Vec<(usize, Option<u32>)>, // abstract (0 bullet, 1 decimal), start
    para: String,
    para_open: bool,
    ppr: String,
    links: HashMap<String, String>,
}

const R_HYPERLINK: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink";
const R_IMAGE: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/image";

impl<'a> Docx<'a> {
    fn open(&mut self, ppr: &str) {
        if !self.para_open {
            self.para_open = true;
            self.ppr = ppr.to_string();
            self.para.clear();
        }
    }

    fn close(&mut self) {
        if self.para_open {
            let _ = write!(
                self.body,
                "<w:p>{}{}</w:p>",
                if self.ppr.is_empty() {
                    String::new()
                } else {
                    format!("<w:pPr>{}</w:pPr>", self.ppr)
                },
                self.para
            );
            self.para_open = false;
        }
    }

    fn rel(&mut self, kind: &str, target: &str, external: bool) -> String {
        let id = format!("rId{}", self.rels.len() + 10);
        self.rels.push((
            id.clone(),
            kind.to_string(),
            if external {
                format!("{}\" TargetMode=\"External", x(target))
            } else {
                x(target)
            },
        ));
        id
    }

    fn run(&mut self, text: &str, st: &Style) {
        if text.is_empty() {
            return;
        }
        let mut rpr = String::new();
        if st.link.is_some() {
            rpr.push_str("<w:rStyle w:val=\"Hyperlink\"/>");
        }
        if st.code {
            rpr.push_str("<w:rFonts w:ascii=\"Consolas\" w:hAnsi=\"Consolas\" w:cs=\"Consolas\"/>");
        }
        if st.bold {
            rpr.push_str("<w:b/>");
        }
        if st.italic {
            rpr.push_str("<w:i/>");
        }
        if st.strike {
            rpr.push_str("<w:strike/>");
        }
        if let Some(c) = st.color {
            let _ = write!(rpr, "<w:color w:val=\"{c}\"/>");
        }
        if st.code {
            rpr.push_str("<w:shd w:val=\"clear\" w:color=\"auto\" w:fill=\"F2F2F2\"/>");
        }
        if st.mark {
            rpr.push_str("<w:highlight w:val=\"yellow\"/>");
        }
        if st.small {
            rpr.push_str("<w:sz w:val=\"18\"/>");
        }
        if st.sup {
            rpr.push_str("<w:vertAlign w:val=\"superscript\"/>");
        } else if st.sub {
            rpr.push_str("<w:vertAlign w:val=\"subscript\"/>");
        }
        let mut runs = String::new();
        for (i, part) in text.split('\n').enumerate() {
            if i > 0 {
                runs.push_str("<w:r><w:br/></w:r>");
            }
            if !part.is_empty() {
                let _ = write!(
                    runs,
                    "<w:r>{}<w:t xml:space=\"preserve\">{}</w:t></w:r>",
                    if rpr.is_empty() {
                        String::new()
                    } else {
                        format!("<w:rPr>{rpr}</w:rPr>")
                    },
                    x(part)
                );
            }
        }
        match &st.link {
            Some(l) if l.starts_with('#') => {
                let anchor = &l[1..];
                let _ = write!(
                    self.para,
                    "<w:hyperlink w:anchor=\"{}\">{runs}</w:hyperlink>",
                    x(&bm(anchor))
                );
            }
            Some(l) => {
                let id = match self.links.get(l) {
                    Some(id) => id.clone(),
                    None => {
                        let id = self.rel(R_HYPERLINK, l, true);
                        self.links.insert(l.clone(), id.clone());
                        id
                    }
                };
                let _ = write!(self.para, "<w:hyperlink r:id=\"{id}\">{runs}</w:hyperlink>");
            }
            None => self.para.push_str(&runs),
        }
    }

    fn image(&mut self, src: &str, alt: &str) {
        let Some((p, data)) = local_image(src, self.base) else {
            self.run(alt, &Style::default());
            return;
        };
        let name = p.to_string_lossy().to_lowercase();
        let Some(img) = crate::images::decode(&data, &name) else {
            self.run(alt, &Style::default());
            return;
        };
        let (bytes, ext) = if name.ends_with(".png") {
            (data, "png")
        } else if name.ends_with(".jpg") || name.ends_with(".jpeg") {
            (data, "jpeg")
        } else {
            match png_of(&img) {
                Some(b) => (b, "png"),
                None => return,
            }
        };
        let n = self.media.len() + 1;
        let file = format!("image{n}.{ext}");
        self.media.push((file.clone(), bytes));
        let id = self.rel(R_IMAGE, &format!("media/{file}"), false);
        // 96 dpi, at most 16 cm wide.
        let emu = 9525i64;
        let maxw = 5_760_000i64;
        let (mut cx, mut cy) = (img.w as i64 * emu, img.h as i64 * emu);
        if cx > maxw {
            cy = cy * maxw / cx;
            cx = maxw;
        }
        let _ = write!(
            self.para,
            "<w:r><w:drawing><wp:inline distT=\"0\" distB=\"0\" distL=\"0\" distR=\"0\"><wp:extent cx=\"{cx}\" cy=\"{cy}\"/><wp:docPr id=\"{n}\" name=\"Picture {n}\" descr=\"{}\"/><a:graphic xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\"><a:graphicData uri=\"http://schemas.openxmlformats.org/drawingml/2006/picture\"><pic:pic xmlns:pic=\"http://schemas.openxmlformats.org/drawingml/2006/picture\"><pic:nvPicPr><pic:cNvPr id=\"{n}\" name=\"{file}\"/><pic:cNvPicPr/></pic:nvPicPr><pic:blipFill><a:blip r:embed=\"{id}\"/><a:stretch><a:fillRect/></a:stretch></pic:blipFill><pic:spPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"{cx}\" cy=\"{cy}\"/></a:xfrm><a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></pic:spPr></pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing></w:r>",
            x(alt)
        );
    }

    fn inline(&mut self, nodes: &[Node], st: &Style, ppr: &str) {
        for n in nodes {
            match n {
                Node::Text(t) => {
                    self.open(ppr);
                    let t = plain_symbols(t);
                    self.run(&t, st);
                }
                Node::El { tag, attrs, kids } => {
                    let a = |k: &str| {
                        attrs
                            .iter()
                            .find(|(n, _)| n == k)
                            .map(|(_, v)| v.as_str())
                            .unwrap_or("")
                    };
                    let mut s = st.clone();
                    match tag.as_str() {
                        "strong" | "b" => s.bold = true,
                        "em" | "i" => s.italic = true,
                        "code" | "kbd" => s.code = true,
                        "s" | "del" | "strike" => s.strike = true,
                        "sup" => s.sup = true,
                        "sub" => s.sub = true,
                        "small" => s.small = true,
                        "mark" => s.mark = true,
                        "br" => {
                            self.open(ppr);
                            self.para.push_str("<w:r><w:br/></w:r>");
                            continue;
                        }
                        "img" => {
                            self.open(ppr);
                            self.image(a("src"), a("alt"));
                            continue;
                        }
                        "a" => {
                            let h = a("href");
                            if !a("name").is_empty() && h.is_empty() {
                                self.open(ppr);
                                let id = self.body.len() + self.para.len();
                                let _ = write!(
                                    self.para,
                                    "<w:bookmarkStart w:id=\"{id}\" w:name=\"{}\"/><w:bookmarkEnd w:id=\"{id}\"/>",
                                    x(&bm(a("name")))
                                );
                                continue;
                            }
                            if let Some(w) = h.strip_prefix("wiki:") {
                                s.link = Some(wiki_href(w, "docx"));
                            } else if !h.is_empty() {
                                s.link = Some(h.to_string());
                            }
                        }
                        "span" => match a("class") {
                            "done" => s.color = Some("1A7F37"),
                            "todo" => s.color = Some("656D76"),
                            "tc" => s.color = Some("6E7781"),
                            "tk" => s.color = Some("CF222E"),
                            "ts" => s.color = Some("0A3069"),
                            "tf" => s.color = Some("8250DF"),
                            "tn" | "tp" => s.color = Some("953800"),
                            "tb" | "th" => s.color = Some("0550AE"),
                            _ => {}
                        },
                        _ => {}
                    }
                    self.inline(kids, &s, ppr);
                }
            }
        }
    }

    fn is_block(n: &Node) -> bool {
        matches!(n, Node::El { tag, .. } if matches!(tag.as_str(),
            "p" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "ul" | "ol" | "li" | "table" | "pre" | "hr" | "div" | "blockquote" | "details" | "summary"))
    }

    fn code_lines(&mut self, n: &Node) {
        // Code blocks keep their colours: each line one paragraph.
        let mut lines: Vec<String> = vec![String::new()];
        fn walk(n: &Node, st: &Style, out: &mut Vec<(String, Style)>) {
            match n {
                Node::Text(t) => out.push((t.clone(), st.clone())),
                Node::El { tag, attrs, kids } => {
                    let mut s = st.clone();
                    if tag == "span" {
                        let cls = attrs
                            .iter()
                            .find(|(k, _)| k == "class")
                            .map(|(_, v)| v.as_str())
                            .unwrap_or("");
                        s.color = match cls {
                            "tk" => Some("CF222E"),
                            "ts" => Some("0A3069"),
                            "tc" => Some("6E7781"),
                            "tn" | "tp" => Some("953800"),
                            "tb" | "th" => Some("0550AE"),
                            "tf" => Some("8250DF"),
                            "ta" => Some("116329"),
                            "td" => Some("82071E"),
                            _ => s.color,
                        };
                    }
                    for k in kids {
                        walk(k, &s, out);
                    }
                }
            }
        }
        let mut parts = Vec::new();
        walk(
            n,
            &Style {
                code: true,
                ..Default::default()
            },
            &mut parts,
        );
        let mut runs: Vec<Vec<(String, Style)>> = vec![Vec::new()];
        for (t, s) in parts {
            for (i, seg) in t.split('\n').enumerate() {
                if i > 0 {
                    runs.push(Vec::new());
                    lines.push(String::new());
                }
                if !seg.is_empty() {
                    runs.last_mut().unwrap().push((seg.to_string(), s.clone()));
                }
            }
        }
        if runs.len() > 1 && runs.last().is_some_and(Vec::is_empty) {
            runs.pop();
        }
        for r in runs {
            self.open("<w:pStyle w:val=\"Code\"/>");
            for (t, s) in r {
                self.run(&t.replace('\t', "    "), &s);
            }
            self.close();
        }
    }

    fn blocks(&mut self, nodes: &[Node], ppr: &str, list: &[(usize, usize)]) {
        for n in nodes {
            let Node::El { tag, attrs, kids } = n else {
                if let Node::Text(t) = n {
                    if !t.trim().is_empty() {
                        self.inline(std::slice::from_ref(n), &Style::default(), ppr);
                    }
                }
                continue;
            };
            let a = |k: &str| {
                attrs
                    .iter()
                    .find(|(n, _)| n == k)
                    .map(|(_, v)| v.as_str())
                    .unwrap_or("")
            };
            match tag.as_str() {
                "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                    self.close();
                    let lvl = &tag[1..];
                    self.inline(
                        kids,
                        &Style::default(),
                        &format!("<w:pStyle w:val=\"Heading{lvl}\"/>"),
                    );
                    self.close();
                }
                "p" => {
                    if a("class") == "lang" {
                        continue;
                    }
                    self.close();
                    self.inline(kids, &Style::default(), ppr);
                    self.close();
                }
                "summary" => {
                    self.close();
                    self.inline(
                        kids,
                        &Style {
                            bold: true,
                            ..Default::default()
                        },
                        ppr,
                    );
                    self.close();
                }
                "hr" => {
                    self.close();
                    self.body.push_str("<w:p><w:pPr><w:pBdr><w:bottom w:val=\"single\" w:sz=\"6\" w:space=\"1\" w:color=\"BBBBBB\"/></w:pBdr></w:pPr></w:p>");
                }
                "pre" => {
                    self.close();
                    self.code_lines(n);
                }
                "ul" | "ol" => {
                    self.close();
                    let start = a("start").parse::<u32>().ok();
                    let abs = usize::from(tag == "ol");
                    self.nums.push((abs, start));
                    let id = self.nums.len();
                    let mut l = list.to_vec();
                    l.push((id, l.len()));
                    let none = a("style").contains("none");
                    for k in kids {
                        if let Node::El { tag, kids: lk, .. } = k {
                            if tag == "li" {
                                let lvl = l.len() - 1;
                                let p = if none {
                                    format!("<w:ind w:left=\"{}\"/>", 360 * (lvl + 1))
                                } else {
                                    format!(
                                        "<w:pStyle w:val=\"ListParagraph\"/><w:numPr><w:ilvl w:val=\"{lvl}\"/><w:numId w:val=\"{id}\"/></w:numPr>"
                                    )
                                };
                                self.close();
                                let (inl, blk): (Vec<&Node>, Vec<&Node>) =
                                    lk.iter().partition(|c| !Self::is_block(c));
                                let inl: Vec<Node> = inl.into_iter().cloned().collect();
                                let first_p = blk.first().and_then(|b| match b {
                                    Node::El { tag, kids, .. } if tag == "p" && inl.iter().all(|t| matches!(t, Node::Text(s) if s.trim().is_empty())) => Some(kids.clone()),
                                    _ => None,
                                });
                                if let Some(pk) = &first_p {
                                    self.inline(pk, &Style::default(), &p);
                                } else {
                                    self.inline(&inl, &Style::default(), &p);
                                }
                                self.open(&p);
                                self.close();
                                let rest: Vec<Node> = blk
                                    .into_iter()
                                    .skip(usize::from(first_p.is_some()))
                                    .cloned()
                                    .collect();
                                let cont = format!("<w:ind w:left=\"{}\"/>", 720 * (lvl + 1));
                                self.blocks(&rest, &cont, &l);
                            }
                        }
                    }
                }
                "table" => {
                    self.close();
                    match a("class") {
                        "code" => {
                            for pre in find_all(kids, "pre") {
                                self.code_lines(pre);
                            }
                        }
                        "quote" | "alert" => {
                            let q = "<w:pStyle w:val=\"Quote\"/>";
                            for td in find_all(kids, "td") {
                                self.blocks(td.kids_of(), q, list);
                                self.close();
                            }
                        }
                        _ => self.table(kids),
                    }
                }
                "div" | "details" | "blockquote" | "li" => {
                    self.close();
                    self.blocks(kids, ppr, list);
                    self.close();
                }
                _ => self.inline(std::slice::from_ref(n), &Style::default(), ppr),
            }
        }
    }

    fn table(&mut self, kids: &[Node]) {
        let rows = find_all(kids, "tr");
        if rows.is_empty() {
            return;
        }
        let cols = rows
            .iter()
            .map(|r| {
                r.kids_of()
                    .iter()
                    .filter(|c| matches!(c.tag_of(), "td" | "th"))
                    .count()
            })
            .max()
            .unwrap_or(1)
            .max(1);
        let w = 9000 / cols;
        let _ = write!(
            self.body,
            "<w:tbl><w:tblPr><w:tblStyle w:val=\"TableGrid\"/><w:tblW w:w=\"0\" w:type=\"auto\"/><w:tblBorders><w:top w:val=\"single\" w:sz=\"4\" w:color=\"BFBFBF\"/><w:left w:val=\"single\" w:sz=\"4\" w:color=\"BFBFBF\"/><w:bottom w:val=\"single\" w:sz=\"4\" w:color=\"BFBFBF\"/><w:right w:val=\"single\" w:sz=\"4\" w:color=\"BFBFBF\"/><w:insideH w:val=\"single\" w:sz=\"4\" w:color=\"BFBFBF\"/><w:insideV w:val=\"single\" w:sz=\"4\" w:color=\"BFBFBF\"/></w:tblBorders></w:tblPr><w:tblGrid>{}</w:tblGrid>",
            (0..cols).map(|_| format!("<w:gridCol w:w=\"{w}\"/>")).collect::<String>()
        );
        for r in rows {
            self.body.push_str("<w:tr>");
            let mut n = 0;
            for c in r.kids_of() {
                let t = c.tag_of();
                if t != "td" && t != "th" {
                    continue;
                }
                n += 1;
                let align = match c.attr_of("align") {
                    "center" => "<w:jc w:val=\"center\"/>",
                    "right" => "<w:jc w:val=\"right\"/>",
                    _ => "",
                };
                let shade = if t == "th" {
                    "<w:shd w:val=\"clear\" w:color=\"auto\" w:fill=\"F2F2F2\"/>"
                } else {
                    ""
                };
                let _ = write!(
                    self.body,
                    "<w:tc><w:tcPr><w:tcW w:w=\"{w}\" w:type=\"dxa\"/>{shade}</w:tcPr>"
                );
                let st = Style {
                    bold: t == "th",
                    ..Default::default()
                };
                let ppr = format!("<w:spacing w:before=\"40\" w:after=\"40\"/>{align}");
                self.inline(c.kids_of(), &st, &ppr);
                self.open(&ppr);
                self.close();
                self.body.push_str("</w:tc>");
            }
            for _ in n..cols {
                let _ = write!(
                    self.body,
                    "<w:tc><w:tcPr><w:tcW w:w=\"{w}\" w:type=\"dxa\"/></w:tcPr><w:p/></w:tc>"
                );
            }
            self.body.push_str("</w:tr>");
        }
        self.body.push_str("</w:tbl><w:p/>");
    }
}

/// A bookmark name Word accepts (letters, digits, `_`; at most 40).
fn bm(s: &str) -> String {
    let mut b: String = s
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { '_' })
        .take(38)
        .collect();
    if !b.starts_with(|c: char| c.is_alphabetic()) {
        b.insert(0, 'h');
    }
    b
}

trait NodeExt {
    fn kids_of(&self) -> &[Node];
    fn tag_of(&self) -> &str;
    fn attr_of(&self, k: &str) -> &str;
}

impl NodeExt for Node {
    fn kids_of(&self) -> &[Node] {
        match self {
            Node::El { kids, .. } => kids,
            _ => &[],
        }
    }
    fn tag_of(&self) -> &str {
        match self {
            Node::El { tag, .. } => tag,
            _ => "",
        }
    }
    fn attr_of(&self, k: &str) -> &str {
        match self {
            Node::El { attrs, .. } => attrs
                .iter()
                .find(|(n, _)| n == k)
                .map(|(_, v)| v.as_str())
                .unwrap_or(""),
            _ => "",
        }
    }
}

/// Elements named `tag` under `nodes` (not inside another match).
fn find_all<'n>(nodes: &'n [Node], tag: &str) -> Vec<&'n Node> {
    let mut out = Vec::new();
    for n in nodes {
        if n.tag_of() == tag {
            out.push(n);
        } else {
            out.extend(find_all(n.kids_of(), tag));
        }
    }
    out
}

fn png_of(img: &crate::canvas::Image) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    {
        let mut e = png::Encoder::new(&mut out, img.w as u32, img.h as u32);
        e.set_color(png::ColorType::Rgba);
        e.set_depth(png::BitDepth::Eight);
        let mut w = e.write_header().ok()?;
        // Un-premultiply.
        let data: Vec<u8> = img
            .data
            .chunks(4)
            .flat_map(|p| {
                let a = p[3] as u32;
                if a == 0 || a == 255 {
                    [p[0], p[1], p[2], p[3]]
                } else {
                    let f = |c: u8| ((c as u32 * 255 + a / 2) / a).min(255) as u8;
                    [f(p[0]), f(p[1]), f(p[2]), p[3]]
                }
            })
            .collect();
        w.write_image_data(&data).ok()?;
    }
    Some(out)
}

const STYLES: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:styles xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:ascii="Calibri" w:hAnsi="Calibri" w:eastAsia="Calibri" w:cs="Calibri"/><w:sz w:val="22"/><w:szCs w:val="22"/><w:lang w:val="sv-SE"/></w:rPr></w:rPrDefault><w:pPrDefault><w:pPr><w:spacing w:after="120" w:line="276" w:lineRule="auto"/></w:pPr></w:pPrDefault></w:docDefaults><w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/><w:qFormat/></w:style><w:style w:type="paragraph" w:styleId="Title"><w:name w:val="Title"/><w:basedOn w:val="Normal"/><w:qFormat/><w:rPr><w:sz w:val="48"/></w:rPr></w:style>HEADINGS<w:style w:type="paragraph" w:styleId="Code"><w:name w:val="Code"/><w:basedOn w:val="Normal"/><w:qFormat/><w:pPr><w:shd w:val="clear" w:color="auto" w:fill="F6F8FA"/><w:spacing w:after="0" w:line="240" w:lineRule="auto"/><w:ind w:left="144" w:right="144"/></w:pPr><w:rPr><w:rFonts w:ascii="Consolas" w:hAnsi="Consolas" w:cs="Consolas"/><w:sz w:val="19"/></w:rPr></w:style><w:style w:type="paragraph" w:styleId="Quote"><w:name w:val="Quote"/><w:basedOn w:val="Normal"/><w:qFormat/><w:pPr><w:pBdr><w:left w:val="single" w:sz="18" w:space="8" w:color="D0D7DE"/></w:pBdr><w:ind w:left="360"/></w:pPr><w:rPr><w:color w:val="57606A"/></w:rPr></w:style><w:style w:type="paragraph" w:styleId="ListParagraph"><w:name w:val="List Paragraph"/><w:basedOn w:val="Normal"/><w:qFormat/><w:pPr><w:spacing w:after="40"/><w:contextualSpacing/></w:pPr></w:style><w:style w:type="character" w:styleId="Hyperlink"><w:name w:val="Hyperlink"/><w:rPr><w:color w:val="0969DA"/><w:u w:val="single"/></w:rPr></w:style><w:style w:type="table" w:styleId="TableGrid"><w:name w:val="Table Grid"/><w:tblPr><w:tblCellMar><w:left w:w="100" w:type="dxa"/><w:right w:w="100" w:type="dxa"/></w:tblCellMar></w:tblPr></w:style></w:styles>"#;

fn numbering(nums: &[(usize, Option<u32>)]) -> String {
    let mut s = String::from(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:numbering xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">"#,
    );
    for (abs, fmt) in [(0, "bullet"), (1, "decimal")] {
        let _ = write!(s, "<w:abstractNum w:abstractNumId=\"{abs}\"><w:multiLevelType w:val=\"hybridMultilevel\"/>");
        for l in 0..6 {
            let (text, font) = if fmt == "bullet" {
                (
                    ["•", "◦", "▪"][l % 3].to_string(),
                    "<w:rPr><w:rFonts w:ascii=\"Calibri\" w:hAnsi=\"Calibri\"/></w:rPr>",
                )
            } else {
                (format!("%{}.", l + 1), "")
            };
            let _ = write!(
                s,
                "<w:lvl w:ilvl=\"{l}\"><w:start w:val=\"1\"/><w:numFmt w:val=\"{fmt}\"/><w:lvlText w:val=\"{text}\"/><w:lvlJc w:val=\"left\"/><w:pPr><w:ind w:left=\"{}\" w:hanging=\"360\"/></w:pPr>{font}</w:lvl>",
                720 * (l + 1)
            );
        }
        s.push_str("</w:abstractNum>");
    }
    for (i, (abs, start)) in nums.iter().enumerate() {
        let _ = write!(
            s,
            "<w:num w:numId=\"{}\"><w:abstractNumId w:val=\"{abs}\"/>",
            i + 1
        );
        if *abs == 1 {
            let _ = write!(
                s,
                "<w:lvlOverride w:ilvl=\"0\"><w:startOverride w:val=\"{}\"/></w:lvlOverride>",
                start.unwrap_or(1)
            );
        }
        s.push_str("</w:num>");
    }
    s.push_str("</w:numbering>");
    s
}

/// The note as a Word document.
pub fn docx(text: &str, base: Option<&Path>, title: &str) -> Vec<u8> {
    let r = markdown::render_markdown(text);
    let nodes = parse_html(&r.html);
    let mut d = Docx {
        base,
        body: String::new(),
        rels: Vec::new(),
        media: Vec::new(),
        nums: Vec::new(),
        para: String::new(),
        para_open: false,
        ppr: String::new(),
        links: HashMap::new(),
    };
    d.blocks(&nodes, "", &[]);
    d.close();
    let document = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing"><w:body>{}<w:sectPr><w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1418" w:right="1418" w:bottom="1418" w:left="1418" w:header="709" w:footer="709" w:gutter="0"/></w:sectPr></w:body></w:document>"#,
        d.body
    );
    let headings: String = (1..=6)
        .map(|l| {
            let size = [36, 30, 26, 24, 22, 22][l - 1];
            format!(
                "<w:style w:type=\"paragraph\" w:styleId=\"Heading{l}\"><w:name w:val=\"heading {l}\"/><w:basedOn w:val=\"Normal\"/><w:next w:val=\"Normal\"/><w:qFormat/><w:pPr><w:keepNext/><w:spacing w:before=\"{}\" w:after=\"80\"/><w:outlineLvl w:val=\"{}\"/></w:pPr><w:rPr><w:b/><w:sz w:val=\"{size}\"/><w:szCs w:val=\"{size}\"/></w:rPr></w:style>",
                if l == 1 { 360 } else { 240 },
                l - 1
            )
        })
        .collect();
    let styles = STYLES.replace("HEADINGS", &headings);
    let mut rels = String::from(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/numbering" Target="numbering.xml"/>"#,
    );
    for (id, kind, target) in &d.rels {
        let _ = write!(
            rels,
            "<Relationship Id=\"{id}\" Type=\"{kind}\" Target=\"{target}\"/>"
        );
    }
    rels.push_str("</Relationships>");
    let types = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Default Extension="png" ContentType="image/png"/><Default Extension="jpeg" ContentType="image/jpeg"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/><Override PartName="/word/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml"/><Override PartName="/word/numbering.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.numbering+xml"/><Override PartName="/docProps/core.xml" ContentType="application/vnd.openxmlformats-package.core-properties+xml"/></Types>"#;
    let root_rels = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties" Target="docProps/core.xml"/></Relationships>"#;
    let core = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><cp:coreProperties xmlns:cp="http://schemas.openxmlformats.org/package/2006/metadata/core-properties" xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:dcterms="http://purl.org/dc/terms/" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance"><dc:title>{}</dc:title><dc:creator>NIRUNOTE</dc:creator><dcterms:created xsi:type="dcterms:W3CDTF">{}</dcterms:created></cp:coreProperties>"#,
        x(title),
        crate::files::local_time("%Y-%m-%dT%H:%M:%SZ")
    );
    let mut files: Vec<(String, Vec<u8>)> = vec![
        ("[Content_Types].xml".into(), types.as_bytes().to_vec()),
        ("_rels/.rels".into(), root_rels.as_bytes().to_vec()),
        ("docProps/core.xml".into(), core.into_bytes()),
        ("word/document.xml".into(), document.into_bytes()),
        ("word/styles.xml".into(), styles.into_bytes()),
        ("word/numbering.xml".into(), numbering(&d.nums).into_bytes()),
        ("word/_rels/document.xml.rels".into(), rels.into_bytes()),
    ];
    for (name, data) in d.media {
        files.push((format!("word/media/{name}"), data));
    }
    let refs: Vec<(&str, Vec<u8>)> = files.iter().map(|(n, d)| (n.as_str(), d.clone())).collect();
    zip(&refs)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crc_and_base64() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        assert_eq!(base64(b"Man"), "TWFu");
        assert_eq!(base64(b"Ma"), "TWE=");
        assert_eq!(base64(b"M"), "TQ==");
    }

    #[test]
    fn html_is_self_contained() {
        let dir = std::env::temp_dir().join(format!("nirunote-export-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.png"), b"\x89PNG\r\n\x1a\nfake").unwrap();
        let h = html(
            "# Title\n\n![x](a.png) and [[Other note#Part|other]]\n",
            Some(&dir),
            "Title",
        );
        assert!(h.contains("<title>Title</title>"));
        assert!(h.contains("src=\"data:image/png;base64,"));
        assert!(h.contains("href=\"Other note.html#part\""), "{h}");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn docx_has_the_parts_and_the_text() {
        let d = docx(
            "# Head\n\nSome **bold** text with [a link](https://example.com).\n\n- one\n- two\n\n1. first\n\n| a | b |\n|---|---|\n| 1 | 2 |\n\n```rust\nfn main() {}\n```\n",
            None,
            "Head",
        );
        assert_eq!(&d[..4], b"PK\x03\x04");
        // The local file names are stored in the clear.
        let s = String::from_utf8_lossy(&d);
        for part in [
            "word/document.xml",
            "word/styles.xml",
            "word/numbering.xml",
            "[Content_Types].xml",
        ] {
            assert!(s.contains(part), "{part}");
        }
        let doc = docx_document("# Head\n\nSome **bold** [a link](https://example.com)\n\n- one\n\n| a | b |\n|---|---|\n| 1 | 2 |\n");
        assert!(doc.contains("Heading1"));
        assert!(doc.contains("<w:b/>"));
        assert!(doc.contains("<w:hyperlink r:id="));
        assert!(doc.contains("<w:numPr>"));
        assert!(doc.contains("<w:tbl>"));
    }

    fn docx_document(text: &str) -> String {
        let r = markdown::render_markdown(text);
        let nodes = parse_html(&r.html);
        let mut d = Docx {
            base: None,
            body: String::new(),
            rels: Vec::new(),
            media: Vec::new(),
            nums: Vec::new(),
            para: String::new(),
            para_open: false,
            ppr: String::new(),
            links: HashMap::new(),
        };
        d.blocks(&nodes, "", &[]);
        d.close();
        d.body
    }
}
