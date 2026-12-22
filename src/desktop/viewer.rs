use super::*;
use std::sync::Arc;

pub(super) fn save(
    name: &str,
    write: impl FnOnce(&mut std::fs::File) -> Result<(), String>,
) -> Result<(), String> {
    let path = rfd::FileDialog::new()
        .set_file_name(name)
        .save_file()
        .ok_or("Cancelled")?;
    let mut temp = tempfile::NamedTempFile::new_in(path.parent().ok_or("Invalid folder")?)
        .map_err(|e| e.to_string())?;
    write(temp.as_file_mut())?;
    temp.persist_noclobber(path).map_err(|e| e.to_string())?;
    Ok(())
}

use packetkite::body::data;
use std::{io::Write, ops::Range, sync::atomic::AtomicBool};
const PAGE: usize = 16384;
#[derive(Default)]
pub(super) struct Viewer {
    pub mode: usize,
    base: u64,
    offset: String,
    wrap: bool,
    lines: bool,
    pub search: bool,
    pub key: String,
    case: bool,
    word: bool,
    count: Option<(u64, u64)>,
    focus_find: bool,
    hex: bool,
    hit: Option<(u64, usize)>,
    job: Option<Job<Result<Output, String>>>,
    stop: Arc<AtomicBool>,
    view: Option<View>,
    message: String,
    grid: bytes_ui::GridState,
    texture: Option<egui::TextureHandle>,
    scale: f32,
    charset: usize,
    #[cfg(feature = "review")]
    started: Option<std::time::Instant>,
}
enum Output {
    Display(View),
    Found(u64, usize),
    Counted(u64, usize, u64, u64),
    Clipboard(String),
    Saved,
}
enum View {
    Text(String),
    Raw(raw::Page),
    Tree(String, Vec<Node>),
    Hex(Vec<u8>),
    Inspect(Box<inspect::Inspector>),
    Image(egui::ColorImage),
    Error,
}
struct Node {
    key: String,
    path: String,
    span: Range<usize>,
    depth: usize,
    open: bool,
}
impl Drop for Viewer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed)
    }
}
fn header<'a>(r: &'a Reply, key: &str) -> &'a str {
    r.headers
        .lines()
        .filter_map(|s| s.split_once(':'))
        .find(|(k, _)| k.eq_ignore_ascii_case(key))
        .map_or("", |(_, v)| v.trim())
}
fn file_name(mime: &str) -> &'static str {
    match mime.split(';').next().unwrap_or("") {
        "image/png" => "response.png",
        "image/jpeg" => "response.jpg",
        "image/gif" => "response.gif",
        "image/webp" => "response.webp",
        "application/cbor" => "response.cbor",
        s if s.ends_with("json") => "response.json",
        s if s.ends_with("xml") => "response.xml",
        s if s.starts_with("text/") => "response.txt",
        _ => "response.bin",
    }
}
fn automatic(r: &Reply) -> usize {
    let mime = header(r, "content-type").to_ascii_lowercase();
    let mime = mime.split(';').next().unwrap_or("");
    if r.complete() && r.bytes <= 256 << 10 {
        if matches!(
            mime,
            "image/png" | "image/jpeg" | "image/gif" | "image/webp"
        ) {
            return 5;
        }
        if mime == "application/cbor" || mime == "application/cbor-seq" {
            return 6;
        }
        if mime.ends_with("json")
            || mime.ends_with("xml")
            || mime.is_empty() && r.preview.first().is_some_and(|c| matches!(c, b'{' | b'['))
        {
            return 1;
        }
    }
    let sample = &r.preview[..r.preview.len().min(1024)];
    if sample.starts_with(&[255, 254]) || sample.starts_with(&[254, 255]) {
        return 2;
    }
    if mime == "application/octet-stream"
        || sample.contains(&0)
            && !sample.starts_with(&[255, 254])
            && !sample.starts_with(&[254, 255])
        || std::str::from_utf8(sample).is_err_and(|e| e.error_len().is_some())
            && !mime.starts_with("text/")
    {
        3
    } else {
        2
    }
}
fn decode(
    r: &Reply,
    mode: usize,
    base: u64,
    charset: usize,
    stop: &AtomicBool,
) -> Result<View, String> {
    let mime = header(r, "content-type").to_ascii_lowercase();
    let encoding = header(r, "content-encoding").to_ascii_lowercase();
    if mode == 3 {
        return Ok(View::Hex(r.window(base, PAGE)?));
    }
    if mode == 2 {
        let mut b = r.window(base, PAGE + 3)?;
        let mut start = base as usize;
        let charset = match charset {
            1 => "utf-8",
            2 => "utf-16le",
            3 => "utf-16be",
            _ => mime
                .split("charset=")
                .nth(1)
                .map(|s| s.trim_matches('"'))
                .unwrap_or(if r.preview.starts_with(&[254, 255]) {
                    "utf-16be"
                } else if r.preview.starts_with(&[255, 254]) {
                    "utf-16le"
                } else {
                    "utf-8"
                }),
        };
        if charset.starts_with("utf-16") {
            let word = |a: &[u8]| {
                if charset == "utf-16be" {
                    u16::from_be_bytes([a[0], a[1]])
                } else {
                    u16::from_le_bytes([a[0], a[1]])
                }
            };
            let extra = if b.len() >= PAGE + 2 && (0xd800..=0xdbff).contains(&word(&b[PAGE - 2..]))
            {
                2
            } else {
                0
            };
            b.truncate(PAGE + extra);
            if base > 0 && b.len() >= 2 && (0xdc00..=0xdfff).contains(&word(&b[..2])) {
                b.drain(..2);
                start += 2;
            }
        } else {
            if b.len() > PAGE {
                let mut end = PAGE;
                while b.get(end).is_some_and(|v| v & 192 == 128) && end < PAGE + 3 {
                    end += 1
                }
                b.truncate(end)
            }
            if base > 0 {
                let n = b.iter().take(3).take_while(|v| **v & 192 == 128).count();
                b.drain(..n);
                start += n;
            }
        }
        return Ok(View::Raw(raw::Page {
            text: data::text(&b, charset)?,
            start,
            wide: charset.starts_with("utf-16"),
        }));
    }
    let limit = if mode == 4 && !mime.contains("xml") && encoding.is_empty() {
        16 << 20
    } else {
        data::LIMIT
    };
    if !r.complete() || r.bytes > limit as u64 {
        return Err(
            "Structured views need complete data within the size limit (JSON Tree 16 MiB, other views 4 MiB). Use paged Raw, Hex or Save.".into(),
        );
    }
    let mut bytes = r.window(0, limit)?;
    if !encoding.is_empty() && encoding != "identity" {
        bytes = data::decompress(&bytes[..], &encoding, stop)?
    }
    data::check(stop)?;
    if mode == 6 || mode == 4 && mime.contains("cbor") {
        let rows = packetkite::body::index::cbor(&bytes, mime.contains("cbor-seq"), stop)?;
        return Ok(View::Inspect(Box::new(inspect::Inspector::new(
            bytes, rows, false,
        ))));
    }
    if mode == 8 {
        return data::cbor(&bytes, mime.contains("cbor-seq"), stop).map(View::Text);
    }
    if mode == 5 {
        let mut reader = image::ImageReader::new(std::io::Cursor::new(&bytes))
            .with_guessed_format()
            .map_err(|_| "Unknown image")?;
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(4096);
        limits.max_image_height = Some(4096);
        limits.max_alloc = Some(32 << 20);
        reader.limits(limits);
        use image::ImageDecoder;
        let decoder = reader
            .into_decoder()
            .map_err(|_| "Unsupported image or resource limit")?;
        let (x, y) = decoder.dimensions();
        if u64::from(x) * u64::from(y) > 4_194_304 {
            return Err("Image preview limited to 4 megapixels".into());
        }
        let img = image::DynamicImage::from_decoder(decoder)
            .map_err(|_| "Invalid image")?
            .into_rgba8();
        return Ok(View::Image(egui::ColorImage::from_rgba_unmultiplied(
            [x as usize, y as usize],
            img.as_raw(),
        )));
    }
    if mode == 4
        && let Ok(source) = std::str::from_utf8(&bytes)
        && (mime.contains("xml") || source.trim_start().starts_with('<'))
    {
        let rows = packetkite::body::index::xml(source, stop)?;
        return Ok(View::Inspect(Box::new(inspect::Inspector::new(
            bytes, rows, true,
        ))));
    }
    let charset = mime.split("charset=").nth(1).unwrap_or("");
    let text = if bytes.starts_with(&[255, 254])
        || bytes.starts_with(&[254, 255])
        || charset.starts_with("utf-16")
    {
        data::text(&bytes, charset)?
    } else {
        String::from_utf8(bytes).map_err(|_| "Invalid UTF-8. Use Hex.")?
    };
    let s = text.trim_start_matches('\u{feff}');
    if mode == 7 {
        return Ok(View::Text(text));
    }
    if s.trim_start().starts_with('<') || mime.contains("xml") {
        return data::xml(s, stop).map(View::Text);
    }
    if mode == 4 {
        serde_json::from_str::<&serde_json::value::RawValue>(s)
            .map_err(|e| format!("JSON · {e}"))?;
        let s = s.trim();
        let mut nodes = vec![Node {
            key: "$".into(),
            path: String::new(),
            span: 0..s.len(),
            depth: 0,
            open: false,
        }];
        expand(s, &mut nodes, 0)?;
        let start = s.as_ptr() as usize - text.as_ptr() as usize;
        let len = s.len();
        let mut text = text;
        text.truncate(start + len);
        text.drain(..start);
        Ok(View::Tree(text, nodes))
    } else {
        data::json(s, true, stop).map(View::Text)
    }
}
fn expand(s: &str, nodes: &mut Vec<Node>, i: usize) -> Result<(), String> {
    let n = &nodes[i];
    let depth = n.depth;
    if n.open {
        let count = nodes[i + 1..]
            .iter()
            .take_while(|k| k.depth > depth)
            .count();
        nodes.drain(i + 1..i + 1 + count);
        nodes[i].open = false;
        return Ok(());
    }
    let kids = data::children(s, n.span.clone())?;
    if nodes.len() + kids.len() > 8192
        || kids.iter().any(|(key, _)| key.len() > 1024)
        || n.path.len() > 2048
    {
        return Err("Tree display limit. Use Raw.".into());
    }
    let path = n.path.clone();
    nodes[i].open = true;
    nodes.splice(
        i + 1..i + 1,
        kids.into_iter().map(|(key, span)| Node {
            path: format!("{path}/{}", key.replace('~', "~0").replace('/', "~1")),
            key,
            span,
            depth: depth + 1,
            open: false,
        }),
    );
    Ok(())
}
impl Viewer {
    pub fn inactive(&mut self) {
        if self.job.is_none() {
            self.texture = None;
            self.view = None;
        }
    }
    fn clear(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        self.job = None;
        self.view = None;
        self.texture = None;
        self.message.clear()
    }
    fn run(
        &mut self,
        ui: &Ui,
        job: impl FnOnce(Arc<AtomicBool>) -> Result<Output, String> + Send + 'static,
    ) {
        self.stop.store(true, Ordering::Relaxed);
        self.stop = Default::default();
        let stop = self.stop.clone();
        self.message.clear();
        self.job = Some(Job::blocking(ui.ctx(), move || job(stop)))
    }
    pub fn show(&mut self, ui: &mut Ui, r: &Arc<Reply>) {
        use egui::*;
        #[cfg(feature = "review")]
        if self.started.is_none()
            && std::env::var("KITE_SCENE").is_ok_and(|s| s.starts_with("body-"))
            && std::path::Path::new("disposable.flag").exists()
            && !std::path::Path::new("panel-us.txt").exists()
        {
            self.started = Some(std::time::Instant::now())
        }
        #[cfg(feature = "review")]
        if self.search
            && self.count.is_none()
            && std::env::var("KITE_SCENE").as_deref() == Ok("body-search")
            && let Ok((pos, n, total)) = r.matches(
                self.key.as_bytes(),
                0,
                false,
                false,
                true,
                &Default::default(),
            )
        {
            self.grid.mark(pos as usize, self.key.len());
            self.count = Some((n, total))
        }
        let mime = header(r, "content-type");
        let encoding = header(r, "content-encoding");
        if let Some(res) = done(&mut self.job) {
            match res {
                Ok(Output::Display(v)) => {
                    self.view = Some(v);
                    #[cfg(feature = "review")]
                    if let Some(View::Inspect(t)) = &mut self.view
                        && let Ok(scene) = std::env::var("KITE_SCENE")
                    {
                        t.seed(scene.trim_start_matches("body-"))
                    }
                }
                Ok(Output::Clipboard(s)) => ui.ctx().copy_text(s),
                Ok(Output::Counted(pos, len, n, total)) => {
                    self.clear();
                    self.count = Some((n, total));
                    self.hit = Some((pos, len));
                    self.base = pos / PAGE as u64 * PAGE as u64;
                    self.mode = if self.hex || self.mode == 3 || self.mode == 0 && automatic(r) == 3
                    {
                        3
                    } else {
                        2
                    };
                    self.grid.mark(pos as usize, len)
                }
                Ok(Output::Found(pos, len)) => {
                    self.clear();
                    self.base = pos / PAGE as u64 * PAGE as u64;
                    self.hit = Some((pos, len));
                    self.mode = if self.hex || self.mode == 3 || self.mode == 0 && automatic(r) == 3
                    {
                        3
                    } else {
                        2
                    };
                    self.grid.mark(pos as usize, len)
                }
                Ok(Output::Saved) => self.message = "Saved".into(),
                Err(e) => {
                    self.message = e;
                    self.view.get_or_insert(View::Error);
                }
            }
        }
        if ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::F)) {
            self.focus_find = true;
            self.search = true
        }
        let before = self.mode;
        ui.horizontal_wrapped(|ui| {
            for (i, label) in [
                "Auto", "Pretty", "Raw", "Hex", "Tree", "Image", "CBOR", "Decoded", "Tokens",
            ]
            .iter()
            .enumerate()
            {
                if i == 7 && encoding.is_empty() {
                    continue;
                }
                ui.selectable_value(&mut self.mode, i, *label);
            }
            ui.toggle_value(&mut self.search, "Find");
            if ui
                .add_enabled(
                    r.complete() && self.job.is_none(),
                    Button::new("Save original…"),
                )
                .clicked()
            {
                let r = r.clone();
                self.run(ui, move |stop| {
                    save(file_name(header(&r, "content-type")), |out| {
                        r.export(out, &stop)
                    })?;
                    Ok(Output::Saved)
                })
            }
        });
        if self.mode != before && matches!((before, self.mode), (2, 3) | (3, 2)) {
            self.clear()
        } else if self.mode != before {
            self.base = self
                .hit
                .map_or(0, |(pos, _)| pos / PAGE as u64 * PAGE as u64);
            if self.base >= r.retained() {
                self.base = 0
            }
            self.clear();
            self.grid = Default::default();
            if let Some((pos, len)) = self.hit {
                self.grid.mark(pos as usize, len)
            }
        }
        let mode = if self.mode == 0 {
            automatic(r)
        } else {
            self.mode
        };
        ui.horizontal_wrapped(|ui| {
            ui.add(Label::new(RichText::new(mime).weak()).truncate())
                .on_hover_text(mime);
            if !encoding.is_empty() {
                ui.weak(format!("Content-Encoding · {encoding}"));
            }
            if !r.complete() {
                ui.weak(format!(
                    "{} / {} B retained · {}",
                    r.retained(),
                    r.bytes,
                    if r.saved {
                        "direct download"
                    } else if r.interrupted.is_some() {
                        "interrupted"
                    } else {
                        "partial · Save original unavailable"
                    }
                ));
            } else if r.spool.is_none() {
                ui.weak("Complete · RAM");
            }
            if r.spool.is_some() {
                ui.weak("Temporary file");
            }
            if mode == 2 || mode == 3 {
                if mode == 2 {
                    ui.checkbox(&mut self.wrap, "Wrap");
                    ui.checkbox(&mut self.lines, "Lines");
                    let names = ["Auto charset", "UTF-8", "UTF-16LE", "UTF-16BE"];
                    let old = self.charset;
                    ComboBox::from_id_salt("charset")
                        .width(95.)
                        .selected_text(names[self.charset])
                        .show_ui(ui, |ui| {
                            for (i, name) in names.iter().enumerate() {
                                ui.selectable_value(&mut self.charset, i, *name);
                            }
                        });
                    if old != self.charset {
                        self.clear()
                    }
                }
                if r.retained() > PAGE as u64 {
                    let old = self.base;
                    if ui.small_button("Previous").clicked() {
                        self.base = self.base.saturating_sub(PAGE as u64)
                    }
                    ui.weak(format!(
                        "{} / {}",
                        1 + self.base / PAGE as u64,
                        r.retained().div_ceil(PAGE as u64)
                    ));
                    if ui.small_button("Next").clicked() && self.base + (PAGE as u64) < r.retained()
                    {
                        self.base += PAGE as u64
                    }
                    ui.add(
                        TextEdit::singleline(&mut self.offset)
                            .desired_width(85.)
                            .hint_text("Hex offset"),
                    );
                    if ui.small_button("Go").clicked()
                        && let Ok(pos) = u64::from_str_radix(&self.offset, 16)
                        && pos < r.retained()
                    {
                        self.base = pos / PAGE as u64 * PAGE as u64;
                        self.grid.jump(pos as usize)
                    }
                    if old != self.base {
                        self.clear()
                    }
                }
            }
        });
        if self.search {
            ui.horizontal_wrapped(|ui| {
                let field = ui.add(
                    TextEdit::singleline(&mut self.key)
                        .desired_width(145.)
                        .hint_text("Retained bytes"),
                );
                if std::mem::take(&mut self.focus_find) {
                    field.request_focus()
                }
                let changed = field.changed()
                    | ui.checkbox(&mut self.hex, "Hex").changed()
                    | ui.checkbox(&mut self.case, "Match case").changed()
                    | ui.checkbox(&mut self.word, "Word").changed();
                if changed {
                    self.hit = None;
                    self.count = None;
                    self.clear()
                }
                if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
                    self.search = false
                }
                let field_active = field.has_focus() || field.lost_focus();
                for back in [true, false] {
                    let mods = if back {
                        Modifiers::SHIFT
                    } else {
                        Modifiers::NONE
                    };
                    if ui
                        .small_button(if back { "Previous match" } else { "Next match" })
                        .clicked()
                        || ui.input_mut(|i| {
                            i.consume_key(mods, Key::F3)
                                || field_active && i.consume_key(mods, Key::Enter)
                        })
                    {
                        let needle = if self.hex {
                            data::hex(&self.key)
                        } else {
                            Ok(self.key.as_bytes().to_vec())
                        };
                        let r = r.clone();
                        let case = self.case || self.hex;
                        let word = self.word;
                        let pos = self
                            .hit
                            .map_or(if back { r.retained() } else { 0 }, |(p, _)| {
                                p + u64::from(!back)
                            });
                        self.run(ui, move |stop| {
                            let key = needle?;
                            r.matches(&key, pos, back, case, word, &stop)
                                .map(|(p, n, total)| Output::Counted(p, key.len(), n, total))
                        });
                        self.message = "Counting retained bytes…".into();
                    }
                }
                if let Some((i, n)) = self.count {
                    ui.strong(format!("{i} / {n}"));
                }
                if let Some((pos, _)) = self.hit {
                    ui.weak(format!("Byte {pos}"));
                }
            });
        }
        let mut selected = None;
        if matches!(mode, 2 | 3) {
            let range = self.grid.range(r.retained() as usize);
            ui.horizontal_wrapped(|ui| {
                if ui.small_button("Select all").clicked() {
                    self.grid.mark(0, r.retained() as usize)
                }
                if mode == 2 {
                    if ui
                        .small_button("Start here")
                        .on_hover_text("Start selection at page offset")
                        .clicked()
                    {
                        self.grid.jump(self.base as usize)
                    }
                    if ui.small_button("Through page").clicked() {
                        self.grid.anchor = (self.base as usize + PAGE)
                            .min(r.retained() as usize)
                            .saturating_sub(1)
                    }
                    if ui.small_button("Copy range").clicked() {
                        self.grid.copy = Some(false)
                    }
                    ui.weak(format!("Bytes {}..{}", range.start, range.end));
                }
                if ui.small_button("Save selected bytes…").clicked() {
                    selected = Some(range.clone())
                }
            });
            if let Some(escape) = self.grid.copy.take() {
                let r = r.clone();
                let charset = match self.charset {
                    0 if r.preview.starts_with(&[255, 254]) => 2,
                    0 if r.preview.starts_with(&[254, 255]) => 3,
                    x => x,
                };
                self.run(ui, move |_| {
                    if range.len() > if mode == 2 { 1 << 20 } else { 1 << 18 } {
                        return Err("Clipboard limit · save selected bytes instead".into());
                    }
                    let b = r.window(range.start as u64, range.len())?;
                    Ok(Output::Clipboard(if mode == 2 {
                        data::text(&b, ["", "utf-8", "utf-16le", "utf-16be"][charset])?
                    } else {
                        b.iter()
                            .map(|b| {
                                if escape {
                                    format!("\\x{b:02x}")
                                } else {
                                    format!("{b:02X} ")
                                }
                            })
                            .collect()
                    }))
                })
            }
        }
        if self.view.is_none() && self.job.is_none() {
            let r = r.clone();
            let base = self.base;
            let charset = self.charset;
            self.run(ui, move |stop| {
                decode(&r, mode, base, charset, &stop).map(Output::Display)
            })
        }
        if self.job.is_some() {
            ui.horizontal(|ui| {
                ui.spinner();
                if ui.button("Cancel").clicked() {
                    self.clear();
                    self.view = Some(View::Error);
                    self.message = "Cancelled".into()
                }
            });
        }
        if !self.message.is_empty() {
            ui.label(&self.message);
            if mode == 1
                && let Some(line) = self
                    .message
                    .split("line ")
                    .nth(1)
                    .and_then(|s| s.split_whitespace().next())
                    .and_then(|s| s.parse::<usize>().ok())
                && ui.small_button("Show error in Raw").clicked()
            {
                let r = r.clone();
                self.run(ui, move |stop| {
                    let bytes = r.window(0, data::LIMIT)?;
                    data::check(&stop)?;
                    let pos = if line <= 1 {
                        0
                    } else {
                        memchr::memchr_iter(b'\n', &bytes)
                            .nth(line - 2)
                            .map_or(0, |p| p + 1)
                    };
                    Ok(Output::Found(pos as u64, 1))
                })
            }
        }
        let mut formatted = None;
        match self.view.as_mut() {
            Some(View::Raw(p)) => p.show(
                ui,
                &mut self.grid,
                r.retained() as usize,
                self.wrap,
                self.lines,
            ),
            Some(View::Text(s)) => {
                let mut start = 0;
                ui.horizontal_wrapped(|ui| {
                    if mode != 2 {
                        ui.weak(format!("Display {} B", s.len()));
                        if ui.small_button("Save display…").clicked() {
                            formatted = Some(s.clone())
                        }
                    }
                    if s.len() <= 1 << 20
                        && (mode != 2 || r.complete() && r.bytes <= PAGE as u64)
                        && ui.small_button("Copy text").clicked()
                    {
                        ui.ctx().copy_text(s.clone())
                    }
                    if mode == 1 && s.contains("\"errors\": [") {
                        ui.colored_label(ui.visuals().warn_fg_color, "Check application errors");
                    }
                    if mode != 2 && s.len() > PAGE {
                        let n = s.len().div_ceil(PAGE);
                        let mut p = self.base as usize / PAGE;
                        p = p.min(n - 1);
                        if ui.small_button("‹").clicked() {
                            p = p.saturating_sub(1)
                        }
                        ui.label(format!("{} / {n}", p + 1));
                        if ui.small_button("›").clicked() {
                            p = (p + 1).min(n - 1)
                        }
                        start = p * PAGE;
                        self.base = start as u64
                    }
                });
                let text = if mode == 2 {
                    s.as_str()
                } else {
                    &s[s.floor_char_boundary(start)
                        ..s.floor_char_boundary((start + PAGE).min(s.len()))]
                };
                let mark = self
                    .hit
                    .filter(|(p, _)| mode == 2 && *p >= self.base)
                    .map(|(p, l)| {
                        let i = (p - self.base) as usize;
                        i..i + l
                    });
                ScrollArea::new([!self.wrap, true])
                    .id_salt(("response-source", mode, self.base))
                    .show(ui, |ui| {
                        ui.horizontal_top(|ui| {
                            if self.lines {
                                ui.monospace(
                                    (1..=text.lines().count())
                                        .map(|i| format!("{i:3}\n"))
                                        .collect::<String>(),
                                );
                            }
                            let galley = body_ui::highlight(
                                ui,
                                text,
                                if self.wrap {
                                    ui.available_width()
                                } else {
                                    f32::INFINITY
                                },
                                mark,
                            );
                            ui.add(Label::new(galley).selectable(true).extend());
                        });
                    });
            }
            Some(View::Hex(b)) => {
                self.grid
                    .window(ui, b, self.base as usize, r.retained() as usize)
            }
            Some(View::Inspect(t)) => selected = t.show(ui),
            Some(View::Tree(s, nodes)) => {
                let mut toggle = None;
                ui.horizontal(|ui| {
                    if ui.small_button("Collapse all").clicked() {
                        nodes.truncate(1);
                        nodes[0].open = false
                    }
                    if s.len() < 65536 && ui.small_button("Expand all").clicked() {
                        let mut i = 0;
                        while i < nodes.len() {
                            if !nodes[i].open
                                && s[nodes[i].span.clone()].starts_with(['{', '['])
                                && let Err(e) = expand(s, nodes, i)
                            {
                                self.message = e;
                                break;
                            }
                            i += 1
                        }
                    }
                    ui.weak(format!(
                        "{} visible nodes · Right-click to copy",
                        nodes.len()
                    ));
                });
                ScrollArea::both().show_rows(ui, 20., nodes.len(), |ui, range| {
                    for i in range {
                        let n = &nodes[i];
                        let v = &s[n.span.clone()];
                        let container = v.starts_with(['[', '{']);
                        ui.horizontal(|ui| {
                            ui.add_space(n.depth as f32 * 14.);
                            let sign = if !container {
                                " "
                            } else if n.open {
                                "−"
                            } else {
                                "+"
                            };
                            let label = format!(
                                "{sign}  {}    {}",
                                n.key,
                                if container {
                                    if v.starts_with('[') { "[…]" } else { "{…}" }
                                } else {
                                    &v[..v.floor_char_boundary(v.len().min(120))]
                                }
                            );
                            let resp = ui.selectable_label(false, RichText::new(label).monospace());
                            if resp.clicked() && container {
                                toggle = Some(i)
                            }
                            resp.context_menu(|ui| {
                                if ui.button("Copy JSON Pointer").clicked() {
                                    ui.ctx().copy_text(n.path.clone());
                                    ui.close()
                                }
                                if ui
                                    .add_enabled(v.len() <= 1 << 20, Button::new("Copy value"))
                                    .clicked()
                                {
                                    ui.ctx().copy_text(v.into());
                                    ui.close()
                                }
                            });
                        });
                    }
                });
                if let Some(i) = toggle
                    && let Err(e) = expand(s, nodes, i)
                {
                    self.message = e
                }
            }
            Some(View::Image(img)) => {
                let texture = self.texture.get_or_insert_with(|| {
                    ui.ctx()
                        .load_texture("response", img.clone(), TextureOptions::LINEAR)
                });
                ui.horizontal_wrapped(|ui| {
                    ui.label(format!("{} × {}", img.width(), img.height()));
                    for (k, label) in [(0., "Fit"), (1., "Actual"), (0.5, "−"), (2., "+")] {
                        if ui.small_button(label).clicked() {
                            self.scale = if k == 0. || k == 1. {
                                k
                            } else {
                                (self.scale.max(0.5) * k).min(8.)
                            }
                        }
                    }
                    if ui.small_button("Copy image").clicked() {
                        ui.ctx().copy_image(img.clone())
                    }
                });
                let scale = if self.scale == 0. {
                    (ui.available_size() / texture.resolution_vec2())
                        .min_elem()
                        .clamp(0.01, 1.)
                } else {
                    self.scale
                };
                ScrollArea::both().show(ui, |ui| {
                    ui.image((texture.id(), texture.resolution_vec2() * scale));
                });
            }
            _ => {}
        }
        #[cfg(feature = "review")]
        if self.view.is_some()
            && let Some(start) = self.started.take()
        {
            let _ = std::fs::write("panel-us.txt", start.elapsed().as_micros().to_string());
        }
        if let Some(at) = self.grid.target.take()
            && matches!(mode, 2 | 3)
        {
            let base = at.min((r.retained() as usize).saturating_sub(1)) / PAGE * PAGE;
            if base as u64 != self.base {
                self.base = base as u64;
                self.clear();
                ui.ctx().request_repaint()
            }
        }
        if let Some(range) = selected {
            let r = r.clone();
            if !encoding.is_empty() && matches!(mode, 4 | 6) {
                self.message = "Offsets refer to decoded bytes. Use Hex for original export.".into()
            } else {
                self.run(ui, move |stop| {
                    save("selection.bin", |out| {
                        r.export_range(range.start as u64..range.end as u64, out, &stop)
                    })?;
                    Ok(Output::Saved)
                })
            }
        }
        if let Some(s) = formatted {
            self.run(ui, move |_| {
                save("formatted.txt", |out| {
                    out.write_all(s.as_bytes()).map_err(|e| e.to_string())
                })?;
                Ok(Output::Saved)
            })
        }
    }
}
#[cfg(feature = "review")]
impl Viewer {
    pub(super) fn seed_range(&mut self, cross: bool) {
        self.mode = 3;
        self.grid.mark(
            if cross { 16352 } else { 32 },
            if cross { 96 } else { 50000 },
        );
    }
    pub(super) fn review_hit(&mut self, p: u64, n: usize) {
        self.word = true;
        self.grid.mark(p as usize, n);
        self.hit = Some((p, n))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpListener,
    };
    async fn fetch(bytes: Vec<u8>, headers: &'static str) -> Reply {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let request = Draft {
            url: format!("http://{}/", listener.local_addr().unwrap()),
            ..Default::default()
        };
        let (reply, ()) = tokio::join!(transport::send(request.plan().unwrap()), async {
            let (mut client, _) = listener.accept().await.unwrap();
            let mut head = vec![];
            while !head.ends_with(b"\r\n\r\n") {
                head.push(client.read_u8().await.unwrap())
            }
            client
                .write_all(
                    format!(
                        "HTTP/1.1 200 OK\r\n{headers}\r\nContent-Length: {}\r\n\r\n",
                        bytes.len()
                    )
                    .as_bytes(),
                )
                .await
                .unwrap();
            client.write_all(&bytes).await.unwrap()
        });
        reply.unwrap()
    }
    #[tokio::test]
    async fn lazy_views_are_read_only() {
        let stop = AtomicBool::new(false);
        let bytes = br#"{"x":1,"x":2,"k":[3,4]}"#;
        let mut writer = flate2::write::GzEncoder::new(vec![], flate2::Compression::fast());
        writer.write_all(bytes).unwrap();
        let gzip = writer.finish().unwrap();
        let r = fetch(
            gzip.clone(),
            "Content-Type: application/lab+json\r\nContent-Encoding: gzip",
        )
        .await;
        assert_eq!(automatic(&r), 1);
        let View::Tree(s, mut n) = decode(&r, 4, 0, 0, &stop).unwrap() else {
            panic!()
        };
        assert_eq!(n.len(), 4);
        expand(&s, &mut n, 3).unwrap();
        assert_eq!(n[5].path, "/k/1");
        assert_eq!(r.preview, gzip);
        let r = fetch(vec![0xa1, 1, 2], "Content-Type: application/octet-stream").await;
        assert_eq!(automatic(&r), 3);
        assert!(matches!(decode(&r, 6, 0, 0, &stop), Ok(View::Inspect(_))));
        let r = fetch(
            b"<html><script>window.close()</script></html>".to_vec(),
            "Content-Type: text/html",
        )
        .await;
        assert_eq!(automatic(&r), 2);
        assert!(matches!(decode(&r, 2, 0, 0, &stop), Ok(View::Raw(_))));
    }
    #[tokio::test]
    async fn long_lines_and_binary_windows() {
        let stop = AtomicBool::new(false);
        for (mime, data) in [
            ("Content-Type: text/plain", vec![b'x'; 8 << 20]),
            (
                "Content-Type: application/json",
                format!("[{}0]", "1,".repeat(2 << 20)).into_bytes(),
            ),
        ] {
            let r = fetch(data, mime).await;
            assert_eq!(automatic(&r), 2);
            let View::Raw(t) = decode(&r, 2, 1 << 20, 0, &stop).unwrap() else {
                panic!()
            };
            assert_eq!(t.text.len(), PAGE);
            assert!(decode(&r, 1, 0, 0, &stop).is_err());
            let View::Hex(bytes) = decode(&r, 3, 1 << 20, 0, &stop).unwrap() else {
                panic!()
            };
            assert_eq!(bytes, t.text.as_bytes())
        }
    }
    #[tokio::test]
    async fn extended_tree_and_scalar_boundaries() {
        let stop = AtomicBool::new(false);
        let bytes = format!(r#"{{"k":"{}"}}"#, "x".repeat(5 << 20)).into_bytes();
        let r = fetch(bytes, "Content-Type: application/json").await;
        let View::Tree(_, nodes) = decode(&r, 4, 0, 0, &stop).unwrap() else {
            panic!()
        };
        assert_eq!(nodes.len(), 2);
        for wide in [false, true] {
            let text = format!("{}😀\r\nend", "x".repeat(if wide { 8191 } else { 16383 }));
            let (bytes, header) = if wide {
                (
                    text.encode_utf16().flat_map(u16::to_le_bytes).collect(),
                    "Content-Type: text/plain; charset=utf-16le",
                )
            } else {
                (text.as_bytes().to_vec(), "Content-Type: text/plain")
            };
            let r = fetch(bytes, header).await;
            let View::Raw(a) = decode(&r, 2, 0, 0, &stop).unwrap() else {
                panic!()
            };
            let View::Raw(b) = decode(&r, 2, PAGE as u64, 0, &stop).unwrap() else {
                panic!()
            };
            assert_eq!(a.text + &b.text, text);
        }
    }
    #[tokio::test]
    async fn limited_image_preview() {
        let stop = AtomicBool::new(false);
        for (width, ok) in [(12, true), (4097, false)] {
            let mut out = std::io::Cursor::new(Vec::new());
            image::RgbImage::new(width, 1)
                .write_to(&mut out, image::ImageFormat::Png)
                .unwrap();
            let r = fetch(out.into_inner(), "Content-Type: image/png").await;
            assert_eq!(automatic(&r), 5);
            assert_eq!(decode(&r, 5, 0, 0, &stop).is_ok(), ok);
        }
    }
}
