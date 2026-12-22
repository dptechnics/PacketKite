//! Per-view controls. Only deliberate edits replace the shared unresolved body.
use super::{Job, bytes_ui::GridState, done, tls_ui};
use egui::*;
use packetkite::{
    body::{Body, Field, Mode, data},
    request::Draft,
};
use std::{
    collections::BTreeMap,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};
pub(super) fn highlight(
    ui: &Ui,
    s: &str,
    width: f32,
    mark: Option<std::ops::Range<usize>>,
) -> Arc<Galley> {
    let mut job = text::LayoutJob::default();
    job.wrap.max_width = width;
    let mut start = 0;
    let mut quote = false;
    let mut escape = false;
    let mut last = None;
    let dark = ui.visuals().dark_mode;
    for (i, c) in s.char_indices() {
        let quoted = quote || c == '"';
        if escape {
            escape = false
        } else if quote && c == '\\' {
            escape = true
        } else if c == '"' {
            quote = !quote
        }
        let color = if quoted {
            if dark {
                Color32::from_rgb(125, 215, 177)
            } else {
                Color32::from_rgb(16, 123, 95)
            }
        } else if c.is_ascii_digit() {
            ui.visuals().hyperlink_color
        } else if "{}[]<>:=$".contains(c) {
            if dark {
                Color32::from_rgb(203, 169, 255)
            } else {
                Color32::from_rgb(118, 62, 162)
            }
        } else {
            ui.visuals().text_color()
        };
        let fmt = TextFormat {
            font_id: FontId::monospace(13.),
            color,
            background: if mark.as_ref().is_some_and(|r| r.contains(&i)) {
                ui.visuals().selection.bg_fill
            } else {
                Color32::TRANSPARENT
            },
            ..Default::default()
        };
        if last.as_ref() != Some(&fmt) {
            if let Some(prev) = last.take() {
                job.append(&s[start..i], 0., prev)
            }
            start = i;
            last = Some(fmt)
        }
    }
    if let Some(fmt) = last {
        job.append(&s[start..], 0., fmt)
    }
    ui.fonts_mut(|f| f.layout_job(job))
}
#[derive(Default)]
pub(super) struct Editor {
    cache: Option<(Arc<Body>, Body)>,
    job: Option<Job<Result<Action, String>>>,
    stop: Arc<AtomicBool>,
    pending: Option<Mode>,
    pub message: String,
    pub labels: BTreeMap<String, String>,
    found: Option<usize>,
    find: String,
    replace: String,
    search: bool,
    wrap: bool,
    page: usize,
    pub grid: GridState,
    diagnostic: String,
    diag_page: usize,
    jump: Option<usize>,
    position: String,
    pub compose: String,
    pub kind: u8,
}
enum Action {
    Opened(Body),
    Replace(Body),
    Report(String),
    Bind(usize, String, String),
    Inspect(String),
}
impl Drop for Editor {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed)
    }
}
impl Editor {
    fn run(
        &mut self,
        ui: &Ui,
        job: impl FnOnce(Arc<AtomicBool>) -> Result<Action, String> + Send + 'static,
    ) {
        self.stop.store(true, Ordering::Relaxed);
        self.stop = Default::default();
        let stop = self.stop.clone();
        self.job = Some(Job::blocking(ui.ctx(), move || job(stop)));
        self.message.clear()
    }
    fn pick(&mut self, ui: &Ui, owner: &Path, i: usize) {
        let owner = owner.to_owned();
        self.run(ui, move |_| {
            let file = rfd::FileDialog::new()
                .pick_file()
                .ok_or("Selection cancelled")?;
            let m = file.metadata().map_err(|_| "Cannot inspect file")?;
            if !m.is_file() {
                return Err("Select a regular file".into());
            }
            let token = tls_ui::save_binding(&owner, "Upload", &file)?;
            Ok(Action::Bind(
                i,
                token,
                format!("{} · {} B", file.display(), m.len()),
            ))
        })
    }
    pub fn show(&mut self, ui: &mut Ui, d: &mut Draft, owner: &Path) -> bool {
        let mut changed = false;
        if !match (&self.cache, &d.body) {
            (Some((src, _)), Some(b)) => Arc::ptr_eq(src, b),
            (None, None) => true,
            _ => false,
        } {
            self.stop.store(true, Ordering::Relaxed);
            self.job = None;
            self.grid = Default::default();
            self.diagnostic.clear();
            self.page = 0;
            self.pending = None;
            self.cache = d.body.clone().map(|b| (b, Body::default()));
            if let Some(src) = d.body.clone() {
                if src.lazy.is_some() {
                    self.run(ui, move |_| src.open().map(Action::Opened))
                } else {
                    self.cache = Some((src.clone(), (*src).clone()))
                }
            }
        }
        let mut b = self.cache.take().map(|(_, b)| b).unwrap_or_default();
        if let Some(result) = done(&mut self.job) {
            match result {
                Err(e) => self.message = e,
                Ok(Action::Report(s)) => self.message = s,
                Ok(Action::Opened(v)) => b = v,
                Ok(Action::Replace(v)) => {
                    b = v;
                    changed = true;
                    self.grid = Default::default();
                    self.diagnostic.clear();
                    self.page = 0
                }
                Ok(Action::Inspect(s)) => {
                    self.diagnostic = s;
                    self.diag_page = 0
                }
                Ok(Action::Bind(i, t, label)) => {
                    if let Some(row) = b.rows.get_mut(i) {
                        row.token = t.clone();
                        row.file = true;
                        self.labels.insert(t, label);
                        changed = true
                    }
                }
            }
        }
        if self.job.is_some() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.weak("Preparing body…");
                if b.mode != Mode::None && ui.button("Cancel").clicked() {
                    self.stop.store(true, Ordering::Relaxed);
                    self.job = None;
                }
            });
            self.cache = d.body.clone().map(|src| (src, b));
            return false;
        }
        let mut next = b.mode;
        ui.horizontal_wrapped(|ui| {
            ComboBox::from_id_salt("body-mode")
                .width(134.)
                .selected_text(next.name())
                .show_ui(ui, |ui| {
                    for m in Mode::ALL {
                        ui.selectable_value(&mut next, m, m.name());
                    }
                });
            if b.mode != Mode::None {
                let manual = d
                    .headers
                    .iter()
                    .find(|h| !h.disabled && h.key.eq_ignore_ascii_case("content-type"));
                if let Some(h) = manual {
                    let label = format!("Manual · {}", h.value);
                    if b.mode == Mode::Multipart
                        || !h
                            .value
                            .split(';')
                            .next()
                            .is_some_and(|t| t.trim().eq_ignore_ascii_case(b.mode.mime()))
                    {
                        ui.colored_label(ui.visuals().warn_fg_color, format!("Conflict · {label}"));
                    } else {
                        ui.weak(label);
                    }
                } else {
                    ui.weak(format!("Auto · {}", b.mode.mime()));
                }
                let size = match b.mode {
                    Mode::Hex | Mode::Cbor => b.bytes.len(),
                    _ => b.text.len() + b.variables.len(),
                };
                if !matches!(b.mode, Mode::File | Mode::Form | Mode::Multipart) {
                    ui.weak(format!("{size} B template"));
                }
                changed |= ui.checkbox(&mut b.disabled, "Disabled").changed();
            }
        });
        if next != b.mode {
            self.pending = Some(next)
        }
        if let Some(m) = self.pending {
            let mut ok = b.mode == Mode::None || b.mode.compatible(m);
            if !ok {
                ui.horizontal_wrapped(|ui| {
                    ui.label(format!("Replace this body with {}?", m.name()));
                    ok = ui.button("Replace").clicked();
                    if ui.button("Keep current").clicked() {
                        self.pending = None
                    }
                });
            }
            if ok {
                if !b.mode.compatible(m) {
                    b = Body::default();
                    if m == Mode::File {
                        b.rows.push(Field {
                            file: true,
                            ..Default::default()
                        })
                    }
                }
                b.mode = m;
                self.pending = None;
                changed = true;
                self.page = 0;
                self.grid = Default::default();
                self.message.clear();
                self.diagnostic.clear();
            }
        }
        if !self.message.is_empty() {
            ui.horizontal_wrapped(|ui| {
                ui.label(&self.message);
                if let Some(n) = self
                    .message
                    .split("line ")
                    .nth(1)
                    .and_then(|s| s.split_whitespace().next())
                    .and_then(|s| s.parse::<usize>().ok())
                    && ui.button("Jump to error").clicked()
                {
                    self.jump = Some(
                        b.text
                            .split_inclusive('\n')
                            .take(n.saturating_sub(1))
                            .map(str::len)
                            .sum(),
                    )
                }
            });
        }
        match b.mode {
            Mode::None => {
                ui.weak("No request body");
            }
            Mode::Unsupported => {
                ui.label("Unsupported or ambiguous body · preserved unchanged. Choose another mode to replace it.");
            }
            Mode::Form | Mode::Multipart | Mode::File => changed |= self.rows(ui, &mut b, owner),
            Mode::Hex | Mode::Cbor => changed |= self.binary(ui, &mut b),
            _ => changed |= self.source(ui, &mut b),
        }
        if changed {
            d.body = (b.mode != Mode::None).then(|| Arc::new(b.clone()));
            self.diagnostic.clear();
        }
        self.cache = d.body.clone().map(|src| (src, b));
        changed
    }
    fn rows(&mut self, ui: &mut Ui, b: &mut Body, owner: &Path) -> bool {
        let mut changed = false;
        let single = b.mode == Mode::File;
        let multi = b.mode == Mode::Multipart;
        if !single {
            ui.horizontal(|ui| {
                if ui.button("+ Field").clicked() {
                    b.rows.push(Field::default());
                    changed = true
                }
                if multi && ui.button("+ File").clicked() {
                    b.rows.push(Field {
                        file: true,
                        ..Default::default()
                    });
                    changed = true
                }
                ui.weak(format!("{} fields", b.rows.len()));
            });
        }
        let mut action = None;
        let h = if multi {
            65.
        } else if single {
            55.
        } else {
            30.
        };
        ScrollArea::both().show_rows(ui, h, b.rows.len(), |ui, range| {
            for i in range {
                let row = &mut b.rows[i];
                ui.push_id(i, |ui| {
                    ui.horizontal(|ui| {
                        if !single {
                            let mut on = !row.disabled;
                            if ui.checkbox(&mut on, "").changed() {
                                row.disabled = !on;
                                changed = true
                            }
                            changed |= ui
                                .add(
                                    TextEdit::singleline(&mut row.key)
                                        .desired_width(125.)
                                        .hint_text("Name"),
                                )
                                .changed();
                        }
                        if row.file {
                            if ui.button("Choose file…").clicked() {
                                self.pick(ui, owner, i)
                            }
                            if single && ui.button("Remove").clicked() {
                                row.token.clear();
                                row.meta = Default::default();
                                b.meta = Default::default();
                                changed = true
                            }
                        } else {
                            changed |= ui
                                .add(
                                    TextEdit::singleline(&mut row.value)
                                        .desired_width((ui.available_width() - 100.).max(105.))
                                        .hint_text("Value"),
                                )
                                .changed()
                        }
                        if !single {
                            for (k, label) in [(0, "↑"), (1, "↓"), (2, "×")] {
                                if ui.small_button(label).clicked() {
                                    action = Some((i, k))
                                }
                            }
                        }
                    });
                    if row.file {
                        let msg = self.labels.get(&row.token).map(String::as_str).unwrap_or(
                            if row.token.is_empty() {
                                "Select a local file before sending"
                            } else {
                                "Local reference · review path on Send"
                            },
                        );
                        ui.add(Label::new(msg).truncate()).on_hover_text(msg);
                    }
                    if multi {
                        ui.horizontal(|ui| {
                            if row.file {
                                changed |= ui
                                    .add(
                                        TextEdit::singleline(&mut row.filename)
                                            .desired_width(140.)
                                            .hint_text("Filename override"),
                                    )
                                    .changed();
                            }
                            changed |= ui
                                .add(
                                    TextEdit::singleline(&mut row.mime)
                                        .desired_width(170.)
                                        .hint_text("Part Content-Type"),
                                )
                                .changed();
                        });
                    }
                });
            }
        });
        if let Some((i, k)) = action {
            match k {
                0 if i > 0 => b.rows.swap(i, i - 1),
                1 if i + 1 < b.rows.len() => b.rows.swap(i, i + 1),
                2 => {
                    b.rows.remove(i);
                }
                _ => return changed,
            }
            changed = true
        }
        changed
    }
    fn binary(&mut self, ui: &mut Ui, b: &mut Body) -> bool {
        ui.horizontal_wrapped(|ui| {
            ui.weak("Embedded");
            if ui
                .button("Load…")
                .on_hover_text("Replace embedded bytes from file")
                .clicked()
            {
                let mode = b.mode;
                let meta = b.meta.clone();
                let disabled = b.disabled;
                self.run(ui, move |_| {
                    use std::io::Read;
                    let path = rfd::FileDialog::new().pick_file().ok_or("Cancelled")?;
                    let mut bytes = vec![];
                    std::fs::File::open(path)
                        .and_then(|f| f.take((data::LIMIT + 1) as u64).read_to_end(&mut bytes))
                        .map_err(|_| "Cannot read file")?;
                    if bytes.len() > data::LIMIT {
                        return Err("Embed limit 4 MiB. Use Binary File to stream.".into());
                    }
                    Ok(Action::Replace(Body {
                        mode,
                        meta,
                        disabled,
                        bytes,
                        ..Default::default()
                    }))
                })
            }
            if ui.button("Save bytes…").clicked() {
                let bytes = b.bytes.clone();
                self.run(ui, move |_| {
                    super::viewer::save("body.bin", |f| {
                        use std::io::Write;
                        f.write_all(&bytes).map_err(|e| e.to_string())
                    })?;
                    Ok(Action::Report("Saved".into()))
                })
            }
            if b.mode == Mode::Cbor && ui.button("Decode").clicked() {
                let bytes = b.bytes.clone();
                self.run(ui, move |stop| {
                    data::cbor(&bytes, false, &stop).map(Action::Inspect)
                })
            }
        });
        let mut encoded = false;
        if b.mode == Mode::Cbor {
            encoded = ui
                .horizontal_wrapped(|ui| {
                    let kinds = [
                        "Text",
                        "Integer",
                        "Bytes",
                        "Float",
                        "Bool",
                        "Null",
                        "Undefined",
                        "Diagnostic",
                    ];
                    ComboBox::from_id_salt("type")
                        .selected_text(kinds[self.kind as usize])
                        .show_ui(ui, |ui| {
                            for (i, name) in kinds.iter().enumerate() {
                                ui.selectable_value(&mut self.kind, i as u8, *name);
                            }
                        });
                    ui.add(
                        TextEdit::singleline(&mut self.compose).desired_width(if self.kind == 7 {
                            250.
                        } else {
                            110.
                        }),
                    )
                    .on_hover_text("Diagnostic subset · {1: h'00ff', 2: [true, null], 3: 42(5)}");
                    if ui.button("Encode & replace").clicked() {
                        match encode(self.kind, &self.compose) {
                            Ok(bytes) => {
                                b.bytes = bytes;
                                self.grid = Default::default();
                                return true;
                            }
                            Err(e) => self.message = e,
                        }
                    }
                    false
                })
                .inner;
            if !self.diagnostic.is_empty() {
                ScrollArea::both().max_height(90.).show(ui, |ui| {
                    let n = self.diagnostic.len().div_ceil(4096);
                    if n > 1 {
                        ui.horizontal(|ui| {
                            if ui.small_button("Previous").clicked() {
                                self.diag_page = self.diag_page.saturating_sub(1)
                            }
                            ui.weak(format!("{} / {n}", self.diag_page + 1));
                            if ui.small_button("Next").clicked() {
                                self.diag_page = (self.diag_page + 1).min(n - 1)
                            }
                        });
                    }
                    let a = self.diagnostic.floor_char_boundary(self.diag_page * 4096);
                    let z = self.diagnostic.floor_char_boundary(
                        ((self.diag_page + 1) * 4096).min(self.diagnostic.len()),
                    );
                    ui.monospace(&self.diagnostic[a..z]);
                });
            }
        }
        self.grid.edit(ui, &mut b.bytes) || encoded
    }
    fn source(&mut self, ui: &mut Ui, b: &mut Body) -> bool {
        let mut changed = false;
        let gql = b.mode == Mode::Graphql;
        if gql {
            ui.horizontal(|ui| {
                ui.label("Operation");
                changed |= ui
                    .add(
                        TextEdit::singleline(&mut b.operation)
                            .desired_width(130.)
                            .hint_text("Optional"),
                    )
                    .changed();
                ui.label("Variables");
                changed |= ui
                    .add(
                        TextEdit::multiline(&mut b.variables)
                            .font(TextStyle::Monospace)
                            .desired_rows(2)
                            .desired_width(ui.available_width()),
                    )
                    .changed();
            });
        }
        if ui.rect_contains_pointer(ui.max_rect())
            && ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::F))
        {
            self.search = true
        }
        ui.horizontal_wrapped(|ui| {
            if b.mode != Mode::Text {
                for action in ["Validate", "Format", "Minify"] {
                    if (action == "Minify" && b.mode == Mode::Xml) || gql && action != "Validate" {
                        continue;
                    }
                    if ui.small_button(action).clicked() {
                        let mut snapshot = b.clone();
                        self.run(ui, move |stop| {
                            let input = if gql {
                                &snapshot.variables
                            } else {
                                &snapshot.text
                            };
                            if input.contains("{{") {
                                if snapshot.mode != Mode::Xml {
                                    data::check_template(input)?;
                                }
                                return Ok(Action::Report(
                                    "Template · validate after substitution. No secrets requested."
                                        .into(),
                                ));
                            }
                            let out = if snapshot.mode == Mode::Xml {
                                data::xml(input, &stop)?
                            } else if gql && input.trim().is_empty() {
                                return Ok(Action::Report("Variables omitted".into()));
                            } else {
                                data::json(input, action != "Minify", &stop)?
                            };
                            if action == "Validate" {
                                return Ok(Action::Report(
                                    if gql {
                                        "Valid JSON variables"
                                    } else {
                                        "Valid syntax"
                                    }
                                    .into(),
                                ));
                            }
                            snapshot.text = out;
                            Ok(Action::Replace(snapshot))
                        })
                    }
                }
            }
            ui.toggle_value(&mut self.search, "Find");
            ui.checkbox(&mut self.wrap, "Wrap");
            ui.weak(&self.position);
        });
        if self.search {
            ui.horizontal_wrapped(|ui| {
                ui.add(
                    TextEdit::singleline(&mut self.find)
                        .desired_width(105.)
                        .hint_text("Find"),
                );
                ui.add(
                    TextEdit::singleline(&mut self.replace)
                        .desired_width(105.)
                        .hint_text("Replace"),
                );
                if !self.find.is_empty() {
                    if ui.button("Find").clicked() {
                        let from = self
                            .found
                            .map_or(0, |p| b.text.ceil_char_boundary((p + 1).min(b.text.len())));
                        self.found = b.text[from..]
                            .find(&self.find)
                            .map(|p| p + from)
                            .or_else(|| b.text.find(&self.find));
                        self.jump = self.found;
                        self.message = if self.found.is_none() {
                            "No match".into()
                        } else {
                            String::new()
                        }
                    }
                    if ui.button("Replace all").clicked() {
                        let n = b.text.matches(&self.find).count();
                        if b.text
                            .len()
                            .saturating_add(n.saturating_mul(self.replace.len()))
                            <= 16 << 20
                        {
                            b.text = b.text.replace(&self.find, &self.replace);
                            changed = true
                        } else {
                            self.message = "Replacement exceeds edit limit".into()
                        }
                    }
                }
            });
        }
        changed |= self.text_area(ui, &mut b.text);
        changed
    }
    fn text_area(&mut self, ui: &mut Ui, s: &mut String) -> bool {
        const PAGE: usize = 16384;
        if let Some(at) = self.jump {
            self.page = at / PAGE
        }
        self.page = self.page.min(s.len().saturating_sub(1) / PAGE);
        if s.len() > PAGE {
            ui.horizontal(|ui| {
                if ui.small_button("Previous").clicked() {
                    self.page = self.page.saturating_sub(1)
                }
                ui.weak(format!(
                    "Page {} / {}",
                    self.page + 1,
                    s.len().div_ceil(PAGE)
                ));
                if ui.small_button("Next").clicked() {
                    self.page = (self.page + 1).min((s.len() - 1) / PAGE)
                }
            });
        }
        let a = s.floor_char_boundary(self.page * PAGE);
        let z = s.floor_char_boundary(((self.page + 1) * PAGE).min(s.len()));
        let mut t = s[a..z].to_owned();
        let id = ui.make_persistent_id(("source", self.page));
        if let Some(at) = self.jump.take() {
            let mut state = TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
            let index = t[..t.floor_char_boundary(at.saturating_sub(a).min(t.len()))]
                .chars()
                .count();
            state
                .cursor
                .set_char_range(Some(text::CCursorRange::one(text::CCursor::new(index))));
            state.store(ui.ctx(), id);
            ui.memory_mut(|m| m.request_focus(id))
        }
        let start = 1 + memchr::memchr_iter(b'\n', &s.as_bytes()[..a]).count();
        let mut changed = false;
        ScrollArea::new([!self.wrap, true])
            .id_salt(("source-scroll", self.page))
            .show(ui, |ui| {
                ui.horizontal_top(|ui| {
                    if !self.wrap {
                        let lines = t.lines().count().max(1);
                        ui.label(
                            RichText::new(
                                (start..start + lines)
                                    .map(|i| format!("{i:>3}\n"))
                                    .collect::<String>(),
                            )
                            .monospace()
                            .weak(),
                        );
                    }
                    let mut lay = |ui: &Ui, buf: &dyn TextBuffer, width: f32| {
                        highlight(
                            ui,
                            buf.as_str(),
                            if self.wrap { width } else { f32::INFINITY },
                            self.found
                                .filter(|i| self.search && *i >= a)
                                .map(|i| i - a..i - a + self.find.len()),
                        )
                    };
                    let out = TextEdit::multiline(&mut t)
                        .id(id)
                        .code_editor()
                        .desired_rows(5)
                        .desired_width(ui.available_width().max(180.))
                        .layouter(&mut lay)
                        .show(ui);
                    changed = out.response.changed();
                    if let Some(cur) = out.cursor_range {
                        let pos = t
                            .char_indices()
                            .nth(cur.primary.index.0)
                            .map_or(t.len(), |(i, _)| i);
                        let prefix = &t[..pos];
                        let line = prefix.rsplit('\n').next().unwrap_or("");
                        self.position = format!(
                            "Ln {}  Col {}",
                            start + prefix.matches('\n').count(),
                            line.chars().count() + 1
                        );
                        if let Some(hint) = pair_hint(prefix, &t[pos..]) {
                            self.position.push_str(&hint)
                        }
                        if changed
                            && prefix.ends_with('\n')
                            && ui.input(|i| i.key_pressed(Key::Enter))
                        {
                            let prev = prefix[..prefix.len() - 1].rsplit('\n').next().unwrap_or("");
                            let mut pad = prev[..prev.len() - prev.trim_start().len()].to_owned();
                            if prev.trim_end().ends_with(['{', '[', '>']) {
                                pad.push_str("  ")
                            }
                            t.insert_str(pos, &pad);
                            self.jump = Some(a + pos + pad.len());
                        }
                    }
                });
            });
        if changed {
            s.replace_range(a..z, &t)
        }
        changed
    }
}
fn encode(kind: u8, s: &str) -> Result<Vec<u8>, String> {
    if kind == 7 {
        return packetkite::body::compose::encode(s);
    }
    let mut e = minicbor::Encoder::new(vec![]);
    match kind {
        0 => e.str(s),
        1 => e.i64(s.parse().map_err(|_| "Invalid integer")?),
        2 => e.bytes(&data::hex(s)?),
        3 => e.f64(s.parse().map_err(|_| "Invalid float")?),
        4 => e.bool(s.parse().map_err(|_| "Use true or false")?),
        5 => e.null(),
        _ => e.undefined(),
    }
    .map_err(|_| "Encoding failed")?;
    Ok(e.into_writer())
}

/// A local cursor hint, scoped to the current source page.
fn pair_hint(prefix: &str, tail: &str) -> Option<String> {
    let last = prefix.chars().next_back()?;
    if last == '>' {
        let tag = prefix.rsplit_once('<')?.1.split([' ', '>', '/']).next()?;
        if tag.is_empty() || tag.starts_with(['!', '?']) || prefix.ends_with("/>") {
            return None;
        }
        return Some(if tail.contains(&format!("</{tag}>")) {
            format!("   </{tag}>")
        } else {
            "   No closing tag on page".into()
        });
    }
    let close = match last {
        '{' => '}',
        '[' => ']',
        '(' => ')',
        _ => return None,
    };
    let mut string = false;
    let mut escape = false;
    let mut depth = 1;
    for (pos, c) in tail.chars().enumerate() {
        if escape {
            escape = false;
            continue;
        }
        if c == '\\' && string {
            escape = true;
            continue;
        }
        if c == '"' {
            string = !string
        }
        if !string {
            if c == last {
                depth += 1
            }
            if c == close {
                depth -= 1;
                if depth == 0 {
                    return Some(format!("  {close} +{}", pos + 1));
                }
            }
        }
    }
    Some("  No pair on page".into())
}
