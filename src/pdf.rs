//! PDF export without an office suite or a browser: the note is laid out by
//! the Preview's own layout (light theme, A4, 11 pt) and written as PDF
//! text with the fonts the Preview uses embedded as subsets, so the text
//! can be searched and copied. Links stay links, headings become the
//! document outline, pages are numbered and images are embedded.
use crate::canvas::Image;
use crate::fonts::{Fonts, SANS};
use crate::images::{Images, Slot};
use crate::preview::{Ctx, Item, Layout};
use ab_glyph::{Font, FontRef};
use std::collections::{BTreeMap, HashMap};
use std::fmt::Write as _;
use std::path::Path;

/// Points per layout pixel (96 dpi).
const K: f32 = 0.75;
const PAGE_W: f32 = 595.28;
const PAGE_H: f32 = 841.89;
const MARGIN: f32 = 56.0;
const FOOTER: f32 = 22.0;
/// 11 pt text.
const TEXT_PX: f32 = 11.0 / K;

fn content_w() -> i32 {
    ((PAGE_W - 2.0 * MARGIN) / K) as i32
}

fn content_h() -> i32 {
    ((PAGE_H - 2.0 * MARGIN - FOOTER) / K) as i32
}

// ------------------------------------------------------------ fonts

struct FontUse {
    font: FontRef<'static>,
    /// glyph -> (character, advance in font units)
    glyphs: BTreeMap<u16, (char, f32)>,
}

fn key_of(f: &FontRef<'static>) -> usize {
    f.font_data().as_ptr() as usize
}

fn be16(d: &[u8], o: usize) -> u16 {
    u16::from_be_bytes([d[o], d[o + 1]])
}
fn be32(d: &[u8], o: usize) -> u32 {
    u32::from_be_bytes([d[o], d[o + 1], d[o + 2], d[o + 3]])
}

fn tables(d: &[u8]) -> Option<HashMap<[u8; 4], (usize, usize)>> {
    if d.len() < 12 {
        return None;
    }
    let n = be16(d, 4) as usize;
    let mut t = HashMap::new();
    for i in 0..n {
        let r = 12 + i * 16;
        if r + 16 > d.len() {
            return None;
        }
        let tag = [d[r], d[r + 1], d[r + 2], d[r + 3]];
        let off = be32(d, r + 8) as usize;
        let len = be32(d, r + 12) as usize;
        if off + len > d.len() {
            return None;
        }
        t.insert(tag, (off, len));
    }
    Some(t)
}

fn checksum(d: &[u8]) -> u32 {
    let mut s = 0u32;
    for c in d.chunks(4) {
        let mut b = [0u8; 4];
        b[..c.len()].copy_from_slice(c);
        s = s.wrapping_add(u32::from_be_bytes(b));
    }
    s
}

/// A TrueType font with only the glyphs in `keep` (and the parts of
/// composite glyphs they use); None for CFF fonts and collections.
pub fn subset(d: &[u8], keep: &[u16]) -> Option<Vec<u8>> {
    if d.starts_with(b"ttcf") || d.starts_with(b"OTTO") {
        return None;
    }
    let t = tables(d)?;
    let (head_o, head_l) = *t.get(b"head")?;
    let (loca_o, _) = *t.get(b"loca")?;
    let (glyf_o, glyf_l) = *t.get(b"glyf")?;
    let (maxp_o, _) = *t.get(b"maxp")?;
    let long = be16(d, head_o + 50) == 1;
    let n = be16(d, maxp_o + 4) as usize;
    let loc = |g: usize| -> (usize, usize) {
        if long {
            (
                be32(d, loca_o + g * 4) as usize,
                be32(d, loca_o + g * 4 + 4) as usize,
            )
        } else {
            (
                be16(d, loca_o + g * 2) as usize * 2,
                be16(d, loca_o + g * 2 + 2) as usize * 2,
            )
        }
    };
    let mut want = vec![false; n];
    let mut stack: Vec<usize> = keep
        .iter()
        .map(|g| *g as usize)
        .filter(|g| *g < n)
        .collect();
    stack.push(0);
    while let Some(g) = stack.pop() {
        if want[g] {
            continue;
        }
        want[g] = true;
        let (a, b) = loc(g);
        if b <= a || b > glyf_l {
            continue;
        }
        let gd = &d[glyf_o + a..glyf_o + b];
        if gd.len() >= 10 && (be16(gd, 0) as i16) < 0 {
            let mut o = 10;
            loop {
                if o + 4 > gd.len() {
                    break;
                }
                let flags = be16(gd, o);
                let comp = be16(gd, o + 2) as usize;
                if comp < n {
                    stack.push(comp);
                }
                o += 4 + if flags & 1 != 0 { 4 } else { 2 };
                if flags & 8 != 0 {
                    o += 2;
                } else if flags & 0x40 != 0 {
                    o += 4;
                } else if flags & 0x80 != 0 {
                    o += 8;
                }
                if flags & 0x20 == 0 {
                    break;
                }
            }
        }
    }
    let mut glyf = Vec::new();
    let mut loca = Vec::with_capacity((n + 1) * 4);
    for (g, w) in want.iter().enumerate() {
        loca.extend((glyf.len() as u32).to_be_bytes());
        if *w {
            let (a, b) = loc(g);
            if b > a && b <= glyf_l {
                glyf.extend_from_slice(&d[glyf_o + a..glyf_o + b]);
                while glyf.len() % 4 != 0 {
                    glyf.push(0);
                }
            }
        }
    }
    loca.extend((glyf.len() as u32).to_be_bytes());
    let mut head = d[head_o..head_o + head_l].to_vec();
    head[8..12].copy_from_slice(&[0; 4]);
    head[50..52].copy_from_slice(&1u16.to_be_bytes());
    let mut out_tables: Vec<([u8; 4], Vec<u8>)> = Vec::new();
    for tag in [
        b"OS/2", b"cmap", b"cvt ", b"fpgm", b"glyf", b"head", b"hhea", b"hmtx", b"loca", b"maxp",
        b"name", b"post", b"prep",
    ] {
        let data = match tag {
            b"glyf" => glyf.clone(),
            b"loca" => loca.clone(),
            b"head" => head.clone(),
            _ => match t.get(tag) {
                Some((o, l)) => d[*o..*o + *l].to_vec(),
                None => continue,
            },
        };
        out_tables.push((*tag, data));
    }
    let nt = out_tables.len() as u16;
    let mut es = 0u16;
    while (1u16 << (es + 1)) <= nt {
        es += 1;
    }
    let sr = (1u16 << es) * 16;
    let mut out = Vec::new();
    out.extend(0x0001_0000u32.to_be_bytes());
    out.extend(nt.to_be_bytes());
    out.extend(sr.to_be_bytes());
    out.extend(es.to_be_bytes());
    out.extend((nt * 16 - sr).to_be_bytes());
    let mut off = 12 + 16 * out_tables.len();
    let mut dir = Vec::new();
    let mut body = Vec::new();
    let mut head_at = 0;
    for (tag, data) in &out_tables {
        if tag == b"head" {
            head_at = off;
        }
        dir.extend(tag);
        dir.extend(checksum(data).to_be_bytes());
        dir.extend((off as u32).to_be_bytes());
        dir.extend((data.len() as u32).to_be_bytes());
        body.extend(data);
        while body.len() % 4 != 0 {
            body.push(0);
        }
        off = 12 + 16 * out_tables.len() + body.len();
    }
    out.extend(dir);
    out.extend(body);
    let adj = 0xB1B0_AFBAu32.wrapping_sub(checksum(&out));
    out[head_at + 8..head_at + 12].copy_from_slice(&adj.to_be_bytes());
    Some(out)
}

// ------------------------------------------------------------ writer

struct W {
    objs: Vec<Vec<u8>>,
}

impl W {
    fn alloc(&mut self) -> usize {
        self.objs.push(Vec::new());
        self.objs.len()
    }
    fn set(&mut self, id: usize, body: impl Into<Vec<u8>>) {
        self.objs[id - 1] = body.into();
    }
    fn add(&mut self, body: impl Into<Vec<u8>>) -> usize {
        let id = self.alloc();
        self.set(id, body);
        id
    }
    fn finish(&self, root: usize, info: usize) -> Vec<u8> {
        let mut out = b"%PDF-1.7\n%\xe2\xe3\xcf\xd3\n".to_vec();
        let mut offs = Vec::new();
        for (i, o) in self.objs.iter().enumerate() {
            offs.push(out.len());
            out.extend(format!("{} 0 obj\n", i + 1).bytes());
            out.extend(o);
            out.extend(b"\nendobj\n");
        }
        let x = out.len();
        out.extend(format!("xref\n0 {}\n0000000000 65535 f \n", self.objs.len() + 1).bytes());
        for o in offs {
            out.extend(format!("{o:010} 00000 n \n").bytes());
        }
        out.extend(
            format!(
                "trailer\n<< /Size {} /Root {root} 0 R /Info {info} 0 R >>\nstartxref\n{x}\n%%EOF\n",
                self.objs.len() + 1
            )
            .bytes(),
        );
        out
    }
}

fn stream(dict: &str, data: &[u8]) -> Vec<u8> {
    let z = miniz_oxide::deflate::compress_to_vec_zlib(data, 6);
    let mut v = format!(
        "<< {dict} /Length {} /Filter /FlateDecode >>\nstream\n",
        z.len()
    )
    .into_bytes();
    v.extend(z);
    v.extend(b"\nendstream");
    v
}

fn utf16_hex(s: &str) -> String {
    let mut h = String::from("<FEFF");
    for u in s.encode_utf16() {
        let _ = write!(h, "{u:04X}");
    }
    h.push('>');
    h
}

fn rgb(c: u32) -> String {
    format!(
        "{:.3} {:.3} {:.3}",
        ((c >> 16) & 0xff) as f32 / 255.0,
        ((c >> 8) & 0xff) as f32 / 255.0,
        (c & 0xff) as f32 / 255.0
    )
}

// ------------------------------------------------------------ pages

enum Annot {
    Uri([f32; 4], String),
    Goto([f32; 4], usize, f32),
}

struct Page {
    ops: String,
    annots: Vec<Annot>,
}

struct Painter<'a> {
    fonts: &'a mut Fonts,
    used: Vec<FontUse>,
    index: HashMap<usize, usize>,
    images: Vec<(String, Image)>,
    image_index: HashMap<String, usize>,
}

impl Painter<'_> {
    /// Text at (x, baseline) in layout pixels of the page; `top` is the
    /// page's first layout row.
    #[allow(clippy::too_many_arguments)]
    fn text(
        &mut self,
        ops: &mut String,
        face: u8,
        px: f32,
        x: f32,
        base: f32,
        s: &[char],
        color: u32,
    ) {
        let _ = writeln!(ops, "{} rg", rgb(color));
        let mut pen = x;
        let mut seg: Option<(usize, f32, bool, String)> = None;
        let flush = |ops: &mut String,
                     seg: &mut Option<(usize, f32, bool, String)>,
                     used: &Vec<FontUse>| {
            if let Some((fi, sx, slant, hex)) = seg.take() {
                if hex.is_empty() {
                    return;
                }
                let f = &used[fi].font;
                let upem = f.units_per_em().unwrap_or(1000.0);
                let size = px * K * upem / f.height_unscaled().max(1.0);
                let tx = MARGIN + sx * K;
                let ty = PAGE_H - MARGIN - base * K;
                let _ = writeln!(
                    ops,
                    "BT /F{fi} {size:.3} Tf 1 0 {} 1 {tx:.2} {ty:.2} Tm <{hex}> Tj ET",
                    if slant { "0.2" } else { "0" }
                );
            }
        };
        for &c in s {
            let adv = self.fonts.advance(face, px, c);
            if c.is_control() {
                pen += adv;
                continue;
            }
            let Some((font, gid, mapped, slant)) = self.fonts.glyph_for(face, c) else {
                pen += adv;
                continue;
            };
            let data = font.font_data();
            if data.starts_with(b"ttcf") {
                pen += adv;
                continue;
            }
            let k = key_of(&font);
            let fi = match self.index.get(&k) {
                Some(i) => *i,
                None => {
                    self.used.push(FontUse {
                        font: font.clone(),
                        glyphs: BTreeMap::new(),
                    });
                    self.index.insert(k, self.used.len() - 1);
                    self.used.len() - 1
                }
            };
            let units = font.h_advance_unscaled(ab_glyph::GlyphId(gid));
            self.used[fi].glyphs.entry(gid).or_insert((mapped, units));
            let same = seg.as_ref().is_some_and(|s| s.0 == fi && s.2 == slant);
            if !same {
                flush(ops, &mut seg, &self.used);
                seg = Some((fi, pen, slant, String::new()));
            }
            if let Some(s) = &mut seg {
                let _ = write!(s.3, "{gid:04X}");
            }
            pen += adv;
        }
        flush(ops, &mut seg, &self.used);
    }

    fn image_id(&mut self, key: &str, img: &Image, w: i32) -> usize {
        if let Some(i) = self.image_index.get(key) {
            return *i;
        }
        // At most twice the shown size (192 dpi on paper).
        let img = if img.w > w * 2 && w > 0 {
            let nw = w * 2;
            let nh = ((img.h as i64 * nw as i64) / img.w.max(1) as i64).max(1) as i32;
            crate::images::resize(img, nw, nh)
        } else {
            Image {
                w: img.w,
                h: img.h,
                data: img.data.clone(),
            }
        };
        self.images.push((key.to_string(), img));
        self.image_index
            .insert(key.to_string(), self.images.len() - 1);
        self.images.len() - 1
    }
}

/// Rows where a page may end: not inside a line of text or an image.
fn break_at(blocks: &[(i32, i32)], start: i32, limit: i32) -> i32 {
    // `blocks` is sorted and merged.
    match blocks.iter().find(|(a, b)| *a < limit && *b > limit) {
        Some((a, _)) if *a > start => *a,
        _ => limit,
    }
}

fn merged(mut v: Vec<(i32, i32)>) -> Vec<(i32, i32)> {
    v.sort();
    let mut out: Vec<(i32, i32)> = Vec::new();
    for (a, b) in v {
        match out.last_mut() {
            Some(l) if a < l.1 => l.1 = l.1.max(b),
            _ => out.push((a, b)),
        }
    }
    out
}

fn extent(it: &Item) -> Option<(i32, i32)> {
    match it {
        Item::Text(r) => Some((r.top, r.top + r.h)),
        Item::Image { r, .. } | Item::Placeholder { r, .. } => Some((r.y, r.y + r.h)),
        Item::Marker { base, px, .. } => Some((base - *px as i32, base + (*px * 0.3) as i32)),
        Item::Fill(..) => None,
    }
}

fn top_of(it: &Item) -> i32 {
    match it {
        Item::Text(r) => r.top,
        Item::Image { r, .. } | Item::Placeholder { r, .. } | Item::Fill(r, _) => r.y,
        Item::Marker { base, px, .. } => base - *px as i32,
    }
}

fn wait_for_images(images: &mut Images, keys: &[String], base: Option<&Path>) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(12);
    loop {
        images.collect();
        let pending = keys
            .iter()
            .any(|k| matches!(images.get(k, base), Slot::Pending));
        if !pending || std::time::Instant::now() > deadline {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(40));
    }
}

/// The note as a PDF.
pub fn pdf(text: &str, base: Option<&Path>, title: &str) -> Result<Vec<u8>, String> {
    let r = crate::markdown::render_markdown(text);
    let mut fonts = Fonts::new();
    let pal = crate::theme::palette_for("light");
    let wake = unsafe { libc::eventfd(0, libc::EFD_NONBLOCK | libc::EFD_CLOEXEC) };
    let mut images = Images::new(wake, true);
    let keys: Vec<String> = r.images.keys().cloned().collect();
    wait_for_images(&mut images, &keys, base);
    let cw = content_w();
    let layout: Layout = {
        let mut ctx = Ctx {
            fonts: &mut fonts,
            pal: &pal,
            images: &mut images,
            base_dir: base,
            px: TEXT_PX,
            scale: 1.0,
            max_img_w: cw,
        };
        crate::preview::layout(&r.html, &mut ctx, cw)
    };
    if wake >= 0 {
        unsafe { libc::close(wake) };
    }
    // Page ranges.
    let blocks = merged(layout.items.iter().filter_map(extent).collect());
    let ch = content_h();
    let mut ranges = Vec::new();
    let mut s = 0;
    let total = layout.height.max(1);
    while s < total {
        let limit = s + ch;
        let e = if limit >= total {
            total
        } else {
            break_at(&blocks, s, limit)
        };
        ranges.push((s, e.max(s + 1)));
        s = e.max(s + 1);
    }
    let page_of = |y: i32| -> (usize, i32) {
        let i = ranges
            .iter()
            .position(|(a, b)| y >= *a && y < *b)
            .unwrap_or(ranges.len() - 1);
        (i, ranges[i].0)
    };
    let mut p = Painter {
        fonts: &mut fonts,
        used: Vec::new(),
        index: HashMap::new(),
        images: Vec::new(),
        image_index: HashMap::new(),
    };
    let mut pages: Vec<Page> = ranges
        .iter()
        .map(|_| Page {
            ops: String::new(),
            annots: Vec::new(),
        })
        .collect();
    let n_pages = pages.len();
    for (pi, (a, b)) in ranges.iter().enumerate() {
        let mut ops = String::new();
        let _ = writeln!(
            ops,
            "q {:.2} {:.2} {:.2} {:.2} re W n",
            MARGIN - 4.0,
            MARGIN + FOOTER,
            PAGE_W - 2.0 * MARGIN + 8.0,
            PAGE_H - 2.0 * MARGIN - FOOTER
        );
        let y = |v: i32| PAGE_H - MARGIN - (v - a) as f32 * K;
        let mut annots = Vec::new();
        for it in &layout.items {
            let t = top_of(it);
            let on_page = match it {
                Item::Fill(r, _) => r.y < *b && r.y + r.h > *a,
                _ => t >= *a && t < *b,
            };
            if !on_page {
                continue;
            }
            match it {
                Item::Fill(r, c) => {
                    let top = r.y.max(*a);
                    let bot = (r.y + r.h).min(*b);
                    let _ = writeln!(
                        ops,
                        "{} rg {:.2} {:.2} {:.2} {:.2} re f",
                        rgb(*c),
                        MARGIN + r.x as f32 * K,
                        y(bot),
                        r.w as f32 * K,
                        (bot - top) as f32 * K
                    );
                }
                Item::Text(r) => {
                    if let Some(bg) = r.bg {
                        let _ = writeln!(
                            ops,
                            "{} rg {:.2} {:.2} {:.2} {:.2} re f",
                            rgb(bg),
                            MARGIN + r.x * K,
                            y(r.top + r.h - 1),
                            r.w * K,
                            (r.h - 2) as f32 * K
                        );
                    }
                    let chars: Vec<char> = layout.flat[r.flat..r.flat + r.chars].to_vec();
                    p.text(
                        &mut ops,
                        r.face,
                        r.px,
                        r.x,
                        (r.base - a) as f32,
                        &chars,
                        r.color,
                    );
                    if r.under || r.strike {
                        let m = p.fonts.metrics(r.face, r.px);
                        let ly = if r.under {
                            r.base + 2
                        } else {
                            r.base - m.ascent / 3
                        };
                        let _ = writeln!(
                            ops,
                            "{} rg {:.2} {:.2} {:.2} {:.2} re f",
                            rgb(r.color),
                            MARGIN + r.x * K,
                            y(ly + 1),
                            r.w * K,
                            0.75
                        );
                    }
                    if let Some(li) = r.link {
                        if let Some(target) = layout.links.get(li) {
                            let rect = [
                                MARGIN + r.x * K,
                                y(r.top + r.h),
                                MARGIN + (r.x + r.w) * K,
                                y(r.top),
                            ];
                            if let Some(anchor) = target.strip_prefix('#') {
                                if let Some(ay) = layout.anchors.get(anchor) {
                                    let (tp, ta) = page_of(*ay);
                                    annots.push(Annot::Goto(
                                        rect,
                                        tp,
                                        PAGE_H - MARGIN - (*ay - ta) as f32 * K + 12.0,
                                    ));
                                }
                            } else if crate::markdown::safe_link(target) {
                                annots.push(Annot::Uri(rect, target.clone()));
                            }
                        }
                    }
                }
                Item::Marker {
                    x,
                    base,
                    text,
                    face,
                    px,
                    color,
                } => {
                    let chars: Vec<char> = text.chars().collect();
                    p.text(&mut ops, *face, *px, *x, (*base - a) as f32, &chars, *color);
                }
                Item::Image { r, key } => {
                    let img = match images.get(key, base) {
                        Slot::Ready(i) => Some(i.clone()),
                        _ => None,
                    };
                    if let Some(img) = img {
                        let id = p.image_id(key, &img, r.w);
                        let _ = writeln!(
                            ops,
                            "q {:.2} 0 0 {:.2} {:.2} {:.2} cm /Im{id} Do Q",
                            r.w as f32 * K,
                            r.h as f32 * K,
                            MARGIN + r.x as f32 * K,
                            y(r.y + r.h)
                        );
                    }
                }
                Item::Placeholder { r, label } => {
                    let _ = writeln!(
                        ops,
                        "{} RG 0.75 w {:.2} {:.2} {:.2} {:.2} re S",
                        rgb(pal.border),
                        MARGIN + r.x as f32 * K,
                        y(r.y + r.h),
                        r.w as f32 * K,
                        r.h as f32 * K
                    );
                    let lpx = ((r.h as f32 - 10.0).max(8.0) * 0.8).min(TEXT_PX);
                    let m = p.fonts.metrics(SANS, lpx);
                    let bl = r.y + (r.h - m.ascent - m.descent) / 2 + m.ascent;
                    let chars: Vec<char> = label.chars().collect();
                    p.text(
                        &mut ops,
                        SANS,
                        lpx,
                        (r.x + 10) as f32,
                        (bl - a) as f32,
                        &chars,
                        pal.muted,
                    );
                }
            }
        }
        ops.push_str("Q\n");
        // Page number.
        if n_pages > 1 {
            let label: Vec<char> = format!("{} / {n_pages}", pi + 1).chars().collect();
            let fpx = 9.0 / K;
            let w: f32 = label.iter().map(|c| p.fonts.advance(SANS, fpx, *c)).sum();
            let x = (cw as f32 - w) / 2.0;
            let base_px = (PAGE_H - 2.0 * MARGIN - 4.0) / K;
            p.text(&mut ops, SANS, fpx, x, base_px, &label, pal.muted);
        }
        pages[pi].ops = ops;
        pages[pi].annots = annots;
    }

    // Objects.
    let mut w = W { objs: Vec::new() };
    let catalog = w.alloc();
    let pages_id = w.alloc();
    let info = w.add(format!(
        "<< /Title {} /Producer (NIRUNOTE {}) /Creator (NIRUNOTE) >>",
        utf16_hex(title),
        crate::app::VERSION
    ));
    let mut font_ids = Vec::new();
    for (fi, u) in p.used.iter().enumerate() {
        let f = &u.font;
        let data = f.font_data();
        let upem = f.units_per_em().unwrap_or(1000.0);
        let scale = 1000.0 / upem;
        let gids: Vec<u16> = u.glyphs.keys().copied().collect();
        let t = tables(data);
        let head = t.as_ref().and_then(|t| t.get(b"head").copied());
        let hhea = t.as_ref().and_then(|t| t.get(b"hhea").copied());
        let (bbox, asc, desc) = match (head, hhea) {
            (Some((h, _)), Some((hh, _))) => (
                [
                    be16(data, h + 36) as i16 as f32 * scale,
                    be16(data, h + 38) as i16 as f32 * scale,
                    be16(data, h + 40) as i16 as f32 * scale,
                    be16(data, h + 42) as i16 as f32 * scale,
                ],
                be16(data, hh + 4) as i16 as f32 * scale,
                be16(data, hh + 6) as i16 as f32 * scale,
            ),
            _ => ([0.0, -200.0, 1000.0, 900.0], 800.0, -200.0),
        };
        let (file_id, cid_type) = match subset(data, &gids) {
            Some(sub) => (
                w.add(stream(&format!("/Length1 {}", sub.len()), &sub)),
                ("CIDFontType2", "FontFile2"),
            ),
            None => (
                w.add(stream("/Subtype /OpenType", data)),
                ("CIDFontType0", "FontFile3"),
            ),
        };
        let name = format!("NRNT{fi:02}+Font{fi}");
        let desc_id = w.add(format!(
            "<< /Type /FontDescriptor /FontName /{name} /Flags 32 /FontBBox [{:.0} {:.0} {:.0} {:.0}] /ItalicAngle 0 /Ascent {asc:.0} /Descent {desc:.0} /CapHeight {asc:.0} /StemV 80 /{} {file_id} 0 R >>",
            bbox[0], bbox[1], bbox[2], bbox[3], cid_type.1
        ));
        let mut widths = String::new();
        for (g, (_, adv)) in &u.glyphs {
            let _ = write!(widths, "{g} [{:.0}] ", adv * scale);
        }
        let cid = w.add(format!(
            "<< /Type /Font /Subtype /{} /BaseFont /{name} /CIDSystemInfo << /Registry (Adobe) /Ordering (Identity) /Supplement 0 >> /FontDescriptor {desc_id} 0 R /W [{widths}]{} >>",
            cid_type.0,
            if cid_type.0 == "CIDFontType2" { " /CIDToGIDMap /Identity" } else { "" }
        ));
        let mut cmap = String::from("/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n/CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def\n/CMapName /Adobe-Identity-UCS def\n/CMapType 2 def\n1 begincodespacerange\n<0000> <FFFF>\nendcodespacerange\n");
        let entries: Vec<(&u16, &(char, f32))> = u.glyphs.iter().collect();
        for chunk in entries.chunks(100) {
            let _ = writeln!(cmap, "{} beginbfchar", chunk.len());
            for (g, (c, _)) in chunk {
                let mut hex = String::new();
                for unit in c.to_string().encode_utf16() {
                    let _ = write!(hex, "{unit:04X}");
                }
                let _ = writeln!(cmap, "<{g:04X}> <{hex}>");
            }
            cmap.push_str("endbfchar\n");
        }
        cmap.push_str("endcmap\nCMapName currentdict /CMap defineresource pop\nend\nend\n");
        let tu = w.add(stream("", cmap.as_bytes()));
        let type0 = w.add(format!(
            "<< /Type /Font /Subtype /Type0 /BaseFont /{name} /Encoding /Identity-H /DescendantFonts [{cid} 0 R] /ToUnicode {tu} 0 R >>"
        ));
        font_ids.push(type0);
    }
    let mut image_ids = Vec::new();
    for (_, img) in &p.images {
        let mut rgb_data = Vec::with_capacity((img.w * img.h * 3) as usize);
        let mut alpha = Vec::with_capacity((img.w * img.h) as usize);
        let mut any_alpha = false;
        for px in img.data.chunks(4) {
            let a = px[3] as u32;
            let un = |c: u8| {
                if a == 0 {
                    255
                } else if a == 255 {
                    c
                } else {
                    ((c as u32 * 255 + a / 2) / a).min(255) as u8
                }
            };
            rgb_data.extend([un(px[0]), un(px[1]), un(px[2])]);
            alpha.push(px[3]);
            any_alpha |= px[3] != 255;
        }
        let smask = if any_alpha {
            format!(
                " /SMask {} 0 R",
                w.add(stream(
                    &format!(
                        "/Type /XObject /Subtype /Image /Width {} /Height {} /ColorSpace /DeviceGray /BitsPerComponent 8",
                        img.w, img.h
                    ),
                    &alpha
                ))
            )
        } else {
            String::new()
        };
        image_ids.push(w.add(stream(
            &format!(
                "/Type /XObject /Subtype /Image /Width {} /Height {} /ColorSpace /DeviceRGB /BitsPerComponent 8{smask}",
                img.w, img.h
            ),
            &rgb_data,
        )));
    }
    let mut res = String::from("<< /Font <<");
    for (i, id) in font_ids.iter().enumerate() {
        let _ = write!(res, " /F{i} {id} 0 R");
    }
    res.push_str(" >> /XObject <<");
    for (i, id) in image_ids.iter().enumerate() {
        let _ = write!(res, " /Im{i} {id} 0 R");
    }
    res.push_str(" >> >>");
    let page_ids: Vec<usize> = pages.iter().map(|_| w.alloc()).collect();
    for (i, pg) in pages.iter().enumerate() {
        let content = w.add(stream("", pg.ops.as_bytes()));
        let mut annots = String::new();
        for a in &pg.annots {
            let (r, action) = match a {
                Annot::Uri(r, u) => (r, format!("/A << /S /URI /URI ({}) >>", pdf_str(u))),
                Annot::Goto(r, page, y) => (
                    r,
                    format!("/Dest [{} 0 R /XYZ 0 {y:.1} null]", page_ids[*page]),
                ),
            };
            let id = w.add(format!(
                "<< /Type /Annot /Subtype /Link /Rect [{:.2} {:.2} {:.2} {:.2}] /Border [0 0 0] {action} >>",
                r[0], r[1], r[2], r[3]
            ));
            let _ = write!(annots, "{id} 0 R ");
        }
        w.set(
            page_ids[i],
            format!(
                "<< /Type /Page /Parent {pages_id} 0 R /MediaBox [0 0 {PAGE_W} {PAGE_H}] /Resources {res} /Contents {content} 0 R{} >>",
                if annots.is_empty() { String::new() } else { format!(" /Annots [{annots}]") }
            ),
        );
    }
    w.set(
        pages_id,
        format!(
            "<< /Type /Pages /Kids [{}] /Count {} >>",
            page_ids
                .iter()
                .map(|i| format!("{i} 0 R"))
                .collect::<Vec<_>>()
                .join(" "),
            page_ids.len()
        ),
    );
    // Outline: the headings.
    let heads: Vec<(String, usize, f32)> = r
        .headings
        .iter()
        .filter_map(|(_, _, t, anchor)| {
            let ay = *layout.anchors.get(anchor)?;
            let (pg, top) = page_of(ay);
            Some((
                t.clone(),
                pg,
                PAGE_H - MARGIN - (ay - top) as f32 * K + 12.0,
            ))
        })
        .collect();
    let outlines = if heads.is_empty() {
        String::new()
    } else {
        let root = w.alloc();
        let ids: Vec<usize> = heads.iter().map(|_| w.alloc()).collect();
        for (i, (t, pg, y)) in heads.iter().enumerate() {
            let mut s = format!(
                "<< /Title {} /Parent {root} 0 R /Dest [{} 0 R /XYZ 0 {y:.1} null]",
                utf16_hex(t),
                page_ids[*pg]
            );
            if i > 0 {
                let _ = write!(s, " /Prev {} 0 R", ids[i - 1]);
            }
            if i + 1 < ids.len() {
                let _ = write!(s, " /Next {} 0 R", ids[i + 1]);
            }
            s.push_str(" >>");
            w.set(ids[i], s);
        }
        w.set(
            root,
            format!(
                "<< /Type /Outlines /First {} 0 R /Last {} 0 R /Count {} >>",
                ids[0],
                ids[ids.len() - 1],
                ids.len()
            ),
        );
        format!(" /Outlines {root} 0 R /PageMode /UseOutlines")
    };
    w.set(
        catalog,
        format!("<< /Type /Catalog /Pages {pages_id} 0 R{outlines} >>"),
    );
    Ok(w.finish(catalog, info))
}

fn pdf_str(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_ascii() && !c.is_control())
        .map(|c| match c {
            '(' | ')' | '\\' => format!("\\{c}"),
            _ => c.to_string(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn breaks_fall_between_lines() {
        let b = merged(vec![(0, 20), (20, 40), (35, 60), (100, 120)]);
        assert_eq!(b, vec![(0, 20), (20, 60), (100, 120)]);
        assert_eq!(break_at(&b, 0, 50), 20);
        assert_eq!(break_at(&b, 0, 80), 80);
        assert_eq!(
            break_at(&b, 20, 50),
            50,
            "a block taller than the page is cut"
        );
    }

    #[test]
    fn a_pdf_has_pages_fonts_and_an_outline() {
        let text = "# Title\n\nHello **world**, [link](https://example.com) and [down](#part-two).\n\n## Part two\n\n- one\n- two\n";
        let out = pdf(text, None, "Title").unwrap();
        let s = String::from_utf8_lossy(&out);
        assert!(s.starts_with("%PDF-1.7"));
        assert!(s.contains("/Type /Page "));
        assert!(s.contains("/Outlines"));
        assert!(s.contains("/URI (https://example.com)"));
        assert!(s.contains("/Dest ["));
        assert!(s.trim_end().ends_with("%%EOF"));
        // Long text makes more pages, numbered.
        let long = "Line of text that goes on.\n\n".repeat(400);
        let out = pdf(&long, None, "Long").unwrap();
        let s = String::from_utf8_lossy(&out);
        assert!(s.matches("/Type /Page ").count() > 3);
    }
}
