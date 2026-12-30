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
pub(super) fn visible(
    s: &str,
    page: std::ops::Range<usize>,
    key: &str,
    exact: bool,
    word: bool,
    enabled: bool,
) -> Vec<std::ops::Range<usize>> {
    let mut hits = vec![];
    if enabled && !key.is_empty() && key.len() <= 8192 {
        let overlap = key.len() * 4 + 4;
        let base = s.floor_char_boundary(page.start.saturating_sub(overlap));
        let end = s.ceil_char_boundary((page.end + overlap).min(s.len()));
        let _ = packetkite::body::search::scan(
            end - base,
            key.as_bytes(),
            exact,
            word,
            |r| Ok(s.as_bytes()[base + r.start..base + r.end].to_vec()),
            |r| {
                if base + r.end > page.start && base + r.start < page.end {
                    hits.push(
                        (base + r.start).saturating_sub(page.start)..base + r.end - page.start,
                    )
                }
            },
        );
    }
    hits
}
pub(super) fn highlight(
    ui: &Ui,
    s: &str,
    width: f32,
    mark: Option<std::ops::Range<usize>>,
    hits: &[std::ops::Range<usize>],
    active: Option<usize>,
) -> Arc<Galley> {
    #[cfg(test)]
    let started = std::time::Instant::now();
    let mut job = text::LayoutJob::default();
    job.wrap.max_width = width;
    let mut start = 0;
    let mut quote = false;
    let mut escape = false;
    let mut last = None;
    let dark = ui.visuals().dark_mode;
    let mut index = 0;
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
        // Long, highly fragmented lines dominate shaping. Bound syntax sections,
        // keeping text, selection and editing independent from token density.
        let color = if job.sections.len() >= 384 {
            ui.visuals().text_color()
        } else {
            color
        };
        while index < hits.len() && hits[index].end <= i {
            index += 1
        }
        let hit = hits.get(index).filter(|r| r.contains(&i));
        let fmt = TextFormat {
            font_id: FontId::monospace(13.),
            color,
            background: if mark.as_ref().is_some_and(|r| r.contains(&i)) {
                ui.visuals().selection.bg_fill
            } else if let Some(h) = hit {
                if active == Some(h.start) {
                    ui.visuals().selection.bg_fill
                } else if dark {
                    Color32::from_rgb(89, 66, 8)
                } else {
                    Color32::from_rgb(255, 230, 142)
                }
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
    #[cfg(test)]
    let profile = (started.elapsed(), job.sections.len());
    let galley = ui.fonts_mut(|f| f.layout_job(job));
    #[cfg(test)]
    if s.len() == 16384 && std::env::var_os("KITE_PROFILE").is_some() {
        println!(
            "layout,{},{},{}",
            profile.1,
            profile.0.as_micros(),
            (started.elapsed() - profile.0).as_micros()
        );
    }
    galley
}
#[derive(Default)]
pub(super) struct Editor {
    #[cfg(feature = "review")]
    probe: usize,
    history: History,
    selection: super::selection::Selection,
    inspector: Option<Box<super::inspect::Inspector>>,
    sequence: bool,
    exact: bool,
    word: bool,
    focus_search: bool,
    cache: Option<(Arc<Body>, Option<Body>)>,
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
    Tree(Vec<packetkite::body::index::Item>),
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
            self.history = History::default();
            self.selection = Default::default();
            self.jump = None;
            self.grid = Default::default();
            self.inspector = None;
            self.diagnostic.clear();
            self.page = 0;
            self.pending = None;
            self.cache = d.body.clone().map(|b| (b, Some(Body::default())));
            if let Some(src) = d.body.clone() {
                if src.lazy.is_some() {
                    self.run(ui, move |_| src.open().map(Action::Opened))
                } else {
                    self.cache = Some((src, None))
                }
            }
        }
        // Drop the editor identity reference before testing uniqueness.
        let working = self.cache.take().and_then(|(_, b)| b);
        let mut b = if let Some(b) = working {
            b
        } else if let Some(src) = d.body.as_mut() {
            if let Some(unique) = Arc::get_mut(src) {
                std::mem::take(unique)
            } else {
                (**src).clone()
            }
        } else {
            Body::default()
        };
        if let Some(result) = done(&mut self.job) {
            match result {
                Err(e) => self.message = e,
                Ok(Action::Report(s)) => self.message = s,
                Ok(Action::Opened(v)) => b = v,
                Ok(Action::Replace(v)) => {
                    self.history = History::default();
                    self.selection = Default::default();
                    self.jump = None;
                    b = v;
                    changed = true;
                    self.grid = Default::default();
                    self.inspector = None;
                    self.diagnostic.clear();
                    self.page = 0
                }
                Ok(Action::Tree(rows)) => {
                    self.inspector = Some(Box::new(super::inspect::Inspector::new(
                        vec![],
                        rows,
                        false,
                    )))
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
            self.publish(d, b, false);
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
                let mut include = !b.disabled;
                if ui
                    .checkbox(&mut include, "Send body")
                    .on_hover_text("Turn off to keep this draft without sending its contents.")
                    .changed()
                {
                    b.disabled = !include;
                    changed = true;
                }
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
                    self.history = History::default();
                    self.selection = Default::default();
                    self.jump = None;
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
                self.inspector = None;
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
            self.inspector = None;
            self.diagnostic.clear();
        }
        self.publish(d, b, changed);
        changed
    }
    fn publish(&mut self, d: &mut Draft, b: Body, changed: bool) {
        if changed {
            d.body = (b.mode != Mode::None).then(|| Arc::new(b));
            self.cache = d.body.clone().map(|src| (src, None));
        } else if let Some(src) = d.body.as_mut() {
            if src.lazy.is_none()
                && let Some(unique) = Arc::get_mut(src)
            {
                *unique = b;
                self.cache = Some((src.clone(), None));
            } else {
                self.cache = Some((src.clone(), Some(b)));
            }
        }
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
                            if ui
                                .checkbox(&mut on, "")
                                .on_hover_text("Include this field in the request body")
                                .changed()
                            {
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
        if let Some(tree) = self.inspector.as_mut() {
            if ui.button("Back to byte editor").clicked() {
                self.inspector = None;
                return false;
            }
            // Lend the editable allocation to the read-only inspector for this frame.
            let save = tree.borrow_view(ui, &mut b.bytes);
            if let Some(range) = save {
                let bytes = b.bytes[range].to_vec();
                self.run(ui, move |_| {
                    super::viewer::save("selection.bin", |out| {
                        use std::io::Write;
                        out.write_all(&bytes).map_err(|e| e.to_string())
                    })?;
                    Ok(Action::Report("Saved".into()))
                })
            }
            return false;
        }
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
            if b.mode == Mode::Cbor {
                ui.checkbox(&mut self.sequence, "Sequence");
                if ui.button("Tree").clicked() {
                    let sequence = self.sequence;
                    let bytes = b.bytes.clone();
                    self.run(ui, move |stop| {
                        packetkite::body::index::cbor(&bytes, sequence, &stop).map(Action::Tree)
                    })
                }
            }
            if b.mode == Mode::Cbor && ui.button("Decode").clicked() {
                let sequence = self.sequence;
                let bytes = b.bytes.clone();
                self.run(ui, move |stop| {
                    data::cbor(&bytes, sequence, &stop).map(Action::Inspect)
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
                    ui.weak("Re-encoding can change widths and wire bytes.");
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
            self.focus_search = true;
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
                            if action == "Validate"
                                && snapshot.mode != Mode::Xml
                                && !input.trim().is_empty()
                            {
                                serde_json::from_str::<&serde_json::value::RawValue>(input)
                                    .map_err(|e| format!("JSON · {e}"))?;
                                return Ok(Action::Report("Valid syntax".into()));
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
            if ui.small_button("Export text…").clicked() {
                let text = b.text.clone();
                self.run(ui, move |_| {
                    super::viewer::save("request.txt", |f| {
                        use std::io::Write;
                        f.write_all(text.as_bytes()).map_err(|e| e.to_string())
                    })?;
                    Ok(Action::Report(
                        "Exported text. Request remains unsaved.".into(),
                    ))
                })
            }
            ui.toggle_value(&mut self.search, "Find");
            ui.checkbox(&mut self.wrap, "Wrap");
            ui.weak(&self.position);
        });
        if self.search {
            ui.horizontal_wrapped(|ui| {
                let field=ui.add(TextEdit::singleline(&mut self.find).desired_width(105.).hint_text("Find"));
                if std::mem::take(&mut self.focus_search){field.request_focus()}
                if field.changed()|ui.checkbox(&mut self.exact,"Match case").changed()|ui.checkbox(&mut self.word,"Word").changed(){self.found=None}
                let active=field.has_focus()||field.lost_focus();
                ui.add(TextEdit::singleline(&mut self.replace).desired_width(105.).hint_text("Replace"));
                if active&&ui.input_mut(|i|i.consume_key(Modifiers::NONE,Key::Escape)){self.search=false}
                if !self.find.is_empty(){
                  for reverse in [true,false]{
                    let mods=if reverse{Modifiers::SHIFT}else{Modifiers::NONE};
                    if ui.small_button(if reverse{"Previous"}else{"Next"}).clicked()||ui.input_mut(|i|i.consume_key(mods,Key::F3)||active&&i.consume_key(mods,Key::Enter)){
                       let m=search_text(&b.text,&self.find,self.exact,self.word,self.found,reverse);
                       self.found=m.map(|v|v.0);self.jump=self.found;
                       self.message=m.map_or_else(||"No match".into(),|(_,i,n)|format!("{i} / {n} matches"));
                    }
                  }
                    if ui.button("Replace all exact").on_hover_text("Replace every literal case-sensitive occurrence, regardless of search filters").clicked() {
                        let n = b.text.matches(&self.find).count();
                        if b.text
                            .len()
                            .saturating_add(n.saturating_mul(self.replace.len()))
                            <= 16 << 20
                        {
                            self.history = History::default();self.selection=Default::default();self.jump=None;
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
    fn range_input(&mut self, ui: &Ui, s: &mut String) -> bool {
        let mut changed = false;
        let mut events = ui.input_mut(|i| std::mem::take(&mut i.events));
        events.retain(|e| {
            let span = self.selection.range();
            let mut replacement = None;
            match e {
                Event::Key {
                    key,
                    modifiers,
                    pressed: true,
                    ..
                } if self.selection.movement(s, *key, *modifiers) => {
                    self.jump = Some(self.selection.caret);
                    return false;
                }
                Event::Copy | Event::Cut if !span.is_empty() => {
                    if span.len() > 4 << 20 {
                        self.message =
                            "Selection exceeds clipboard limit. Export text instead.".into();
                        return false;
                    }
                    ui.ctx().copy_text(s[span.clone()].to_owned());
                    if matches!(e, Event::Cut) {
                        replacement = Some("")
                    } else {
                        return false;
                    }
                }
                Event::Paste(v) | Event::Text(v) if !span.is_empty() => {
                    replacement = Some(v.as_str())
                }
                Event::Key {
                    key: Key::Enter,
                    pressed: true,
                    ..
                } if !span.is_empty() => replacement = Some("\n"),
                Event::Key {
                    key: Key::Delete | Key::Backspace,
                    pressed: true,
                    ..
                } if !span.is_empty() => replacement = Some(""),
                Event::Key {
                    key: Key::Backspace,
                    pressed: true,
                    ..
                } if self.selection.caret > 0
                    && self.selection.caret == s.floor_char_boundary(self.page * 16384) =>
                {
                    self.selection.anchor = s.floor_char_boundary(span.start - 1);
                    replacement = Some("")
                }
                Event::Key {
                    key: Key::Delete,
                    pressed: true,
                    ..
                } if span.start < s.len()
                    && span.start == s.floor_char_boundary((self.page + 1) * 16384) =>
                {
                    self.selection.anchor = s.ceil_char_boundary(span.start + 1);
                    replacement = Some("")
                }
                _ => {}
            }
            if let Some(text) = replacement {
                let span = self.selection.range();
                if !self.history.record(span.start, &s[span.clone()], text) {
                    self.message = "Large replacement exceeds the 4 MiB undo budget".into()
                }
                let at = span.start + text.len();
                s.replace_range(span, text);
                self.selection.set(at, false);
                self.jump = Some(at);
                changed = true;
                return false;
            }
            true
        });
        ui.input_mut(|i| i.events = events);
        changed
    }
    fn text_area(&mut self, ui: &mut Ui, s: &mut String) -> bool {
        const PAGE: usize = 16384;
        let id = ui.make_persistent_id("source");
        // A scroll container may take focus when the drag leaves the page.
        // Restore the text owner through release before handling the next key.
        if self.selection.drag.active && ui.is_enabled() {
            ui.memory_mut(|m| m.request_focus(id));
        }
        let focused = ui.memory(|m| m.has_focus(id));
        self.selection.clamp(s);
        let mut applied = false;
        ui.horizontal(|ui| {
            for (redo, name, key) in [(false, "Undo", Key::Z), (true, "Redo", Key::Y)] {
                if (ui.small_button(name).clicked()
                    || focused
                        && ui.input_mut(|i| {
                            i.consume_key(Modifiers::COMMAND, key)
                                || redo
                                    && i.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z)
                        }))
                    && let Some(at) = self.history.step(s, redo)
                {
                    self.jump = Some(at);
                    self.selection.set(at, false);
                    applied = true
                }
            }
        });
        if focused {
            applied |= self.range_input(ui, s)
        }
        if let Some(at) = self.jump {
            self.page = at / PAGE
        }
        self.page = self.page.min(s.len().saturating_sub(1) / PAGE);
        if !self.selection.range().is_empty() {
            ui.weak(format!(
                "Selected {} bytes · {} to {}",
                self.selection.range().len(),
                self.selection.anchor,
                self.selection.caret
            ));
        }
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
        #[cfg(feature = "review")]
        let edit_probe = std::env::var("KITE_SCENE").is_ok_and(|v| v.starts_with("body-edit-"))
            && std::path::Path::new("disposable.flag").exists()
            && self.probe < 25;
        #[cfg(feature = "review")]
        let timer = std::time::Instant::now();
        #[cfg(feature = "review")]
        if edit_probe
            && self.probe > 0
            && let Some(i) = if self.probe == 3 {
                t.rfind(['x', 'y', '0', '1'])
            } else {
                t.find(['x', 'y', '0', '1'])
            }
        {
            t.replace_range(
                i..i + 1,
                match t.as_bytes()[i] {
                    b'x' => "y",
                    b'0' => "1",
                    b'1' => "0",
                    _ => "x",
                },
            );
        }

        if let Some(at) = self.jump.take() {
            if at != self.selection.caret {
                self.selection.set(at, false)
            }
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
        #[cfg(feature = "review")]
        if std::env::var("KITE_SCENE").as_deref() == Ok("body-request-range") && s.len() > 50000 {
            self.selection.anchor = 12;
            self.selection.caret = 49000;
        }
        let span = self.selection.range();
        let hits = visible(s, a..z, &self.find, self.exact, self.word, self.search);
        let area = self
            .selection
            .drag
            .area(ScrollArea::new([!self.wrap, true]).id_salt(("source-scroll", self.page)))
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
                            Some(span.start.saturating_sub(a)..span.end.saturating_sub(a)),
                            &hits,
                            self.found.and_then(|v| v.checked_sub(a)),
                        )
                    };
                    let out = TextEdit::multiline(&mut t)
                        .id(id)
                        .code_editor()
                        .desired_rows(1)
                        .desired_width(ui.available_width().max(180.))
                        .layouter(&mut lay)
                        .show(ui);
                    let to_byte =
                        |idx: usize| t.char_indices().nth(idx).map_or(t.len(), |x| x.0) + a;
                    let pointer = ui.input(|i| i.pointer.primary_pressed());
                    if pointer
                        && ui.input(|i| i.pointer.press_origin()).is_some_and(|p| {
                            out.response.rect.intersect(ui.clip_rect()).contains(p)
                        })
                    {
                        self.selection.drag.active = true;
                        if let Some(p) = ui.input(|i| i.pointer.press_origin()) {
                            let i = out.galley.cursor_from_pos(p - out.galley_pos).index.0;
                            self.selection
                                .set(to_byte(i), ui.input(|i| i.modifiers.shift));
                        }
                    }
                    if self.selection.drag.active {
                        out.response.request_focus()
                    }
                    if let Some(p) = self.selection.drag.pointer(ui) {
                        self.selection.caret =
                            to_byte(out.galley.cursor_from_pos(p - out.galley_pos).index.0);
                    } else if let Some(cur) = out.cursor_range
                        && (out.response.changed()
                            || out.response.double_clicked()
                            || out.response.triple_clicked())
                    {
                        self.selection.anchor = to_byte(cur.secondary.index.0);
                        self.selection.caret = to_byte(cur.primary.index.0);
                    }
                    let mut state = out.state;
                    state.clear_undoer();
                    state.store(ui.ctx(), id);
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
        let dir = self.selection.drag.advance(ui, &area);
        let wheel = ui.input(|i| {
            if area
                .inner_rect
                .contains(i.pointer.hover_pos().unwrap_or_default())
            {
                i.smooth_scroll_delta.y
            } else {
                0.
            }
        });
        let y = area.state.clamped_offset().y;
        let dir = if dir != 0 {
            dir
        } else if wheel < 0. && y + area.inner_rect.height() + 1. >= area.content_size.y {
            1
        } else if wheel > 0. && y <= 0. {
            -1
        } else {
            0
        };
        if dir < 0 && a > 0 || dir > 0 && z < s.len() {
            self.page = self.page.saturating_add_signed(dir as isize);
            self.selection.drag.turn(ui, dir);
        }
        #[cfg(feature = "review")]
        if edit_probe {
            changed |= self.probe > 0;
        }
        if changed {
            if !self.history.record(a, &s[a..z], &t) {
                self.message = "Large replacement exceeds the 4 MiB undo budget".into()
            }
            s.replace_range(a..z, &t);
            if self.selection.caret > z || self.selection.caret < a {
                self.jump = Some(self.selection.caret)
            }
        }
        #[cfg(feature = "review")]
        if edit_probe {
            use std::io::Write;
            let elapsed = timer.elapsed().as_micros();
            if let Ok(mut f) = std::fs::OpenOptions::new()
                .append(true)
                .create(true)
                .open("edits.csv")
            {
                let _ = writeln!(f, "{},{a},{elapsed}", self.probe);
            }
            self.probe += 1;
            self.page = match self.probe {
                1 => 0,
                2 => s.len() / 2 / PAGE,
                3 => s.len().saturating_sub(16) / PAGE,
                _ => 0,
            };
            ui.ctx().request_repaint();
        }
        changed || applied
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

#[derive(Default)]
struct History {
    past: Vec<Delta>,
    future: Vec<Delta>,
}
struct Delta {
    at: usize,
    old: String,
    new: String,
}
impl History {
    fn record(&mut self, base: usize, old: &str, new: &str) -> bool {
        if old == new {
            return true;
        }
        let start = old.floor_char_boundary(
            old.bytes()
                .zip(new.bytes())
                .take_while(|(a, b)| a == b)
                .count(),
        );
        let mut tail = old[start..]
            .bytes()
            .rev()
            .zip(new[start..].bytes().rev())
            .take_while(|(a, b)| a == b)
            .count();
        while !old.is_char_boundary(old.len() - tail) || !new.is_char_boundary(new.len() - tail) {
            tail -= 1
        }
        let before = &old[start..old.len() - tail];
        let after = &new[start..new.len() - tail];
        self.future.clear();
        if before.len() + after.len() > 4 << 20 {
            self.past.clear();
            return false;
        }
        self.past.push(Delta {
            at: base + start,
            old: before.into(),
            new: after.into(),
        });
        while self.past.len() > 256
            || self
                .past
                .iter()
                .map(|d| d.old.len() + d.new.len())
                .sum::<usize>()
                > 4 << 20
        {
            self.past.remove(0);
        }
        true
    }
    fn step(&mut self, text: &mut String, redo: bool) -> Option<usize> {
        let (from, to) = if redo {
            (&mut self.future, &mut self.past)
        } else {
            (&mut self.past, &mut self.future)
        };
        let d = from.pop()?;
        let (old, new) = if redo {
            (&d.old, &d.new)
        } else {
            (&d.new, &d.old)
        };
        let span = d.at..d.at + old.len();
        if text.get(span.clone()) != Some(old) {
            return None;
        }
        text.replace_range(span, new);
        let cursor = d.at + new.len();
        to.push(d);
        Some(cursor)
    }
}
fn search_text(
    s: &str,
    key: &str,
    exact: bool,
    word: bool,
    previous: Option<usize>,
    back: bool,
) -> Option<(usize, usize, usize)> {
    if key.is_empty() || key.len() > 8192 {
        return None;
    }
    let mut first = None;
    let mut last = None;
    let mut selected = None;
    let mut n = 0;
    packetkite::body::search::scan(
        s.len(),
        key.as_bytes(),
        exact,
        word,
        |r| Ok(s.as_bytes()[r].to_vec()),
        |r| {
            let at = r.start;
            n += 1;
            first.get_or_insert((at, n));
            last = Some((at, n));
            if back && previous.is_none_or(|i| at < i)
                || !back && selected.is_none() && previous.is_none_or(|i| at > i)
            {
                selected = last
            }
        },
    )
    .ok()?;
    selected
        .or(if back { last } else { first })
        .map(|(i, k)| (i, k, n))
}

#[cfg(test)]
mod history_tests {
    use super::*;
    #[test]
    fn viewport_drag() {
        let ctx = Context::default();
        let mut editor = Editor::default();
        let mut source = "x".repeat(56000);
        let before = source.clone();
        let mut start = Pos2::ZERO;
        let end = pos2(130., 340.);
        let press = |pos, pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        for step in 0..28 {
            let events = match step {
                0 => vec![Event::PointerMoved(start)],
                1 => vec![press(start, true)],
                2..=24 => vec![Event::PointerMoved(end)],
                25 => vec![press(end, false)],
                26 => vec![Event::Text("!".into())],
                _ => vec![],
            };
            let mut out = ctx.run_ui(
                RawInput {
                    focused: true,
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(800., 180.))),
                    events,
                    ..Default::default()
                },
                |ui| {
                    let id = ui.make_persistent_id("source");
                    editor.text_area(ui, &mut source);
                    if step == 0 {
                        let rect = ui.ctx().read_response(id).expect("source editor").rect;
                        start = pos2(rect.left() + 40., rect.center().y);
                    }
                },
            );
            out.textures_delta.clear();
            if step == 24 {
                assert!(
                    editor.selection.range().len() > 32768,
                    "page {} range {:?}",
                    editor.page,
                    editor.selection.range()
                )
            }
        }
        assert!(
            source.len() < 24000,
            "{} {:?}",
            source.len(),
            editor.selection.range()
        );
        assert!(editor.history.step(&mut source, false).is_some());
        assert_eq!(source, before)
    }
    #[test]
    fn range_events() {
        let ctx = Context::default();
        let mut e = Editor::default();
        let mut text = format!("x{}z", "😀\r\n".repeat(9000));
        let before = text.clone();
        e.selection.set(text.len() - 1, false);
        e.selection.set(1, true);
        let mut output = ctx.run_ui(
            RawInput {
                events: vec![Event::Cut],
                ..Default::default()
            },
            |ui| {
                e.range_input(ui, &mut text);
            },
        );
        output.textures_delta.clear();
        assert_eq!(text, "xz");
        assert_eq!(e.history.step(&mut text, false), Some(before.len() - 1));
        assert_eq!(text, before);
        assert_eq!(e.history.step(&mut text, true), Some(1));
        e.selection.set(0, false);
        e.selection.set(2, true);
        let mut output = ctx.run_ui(
            RawInput {
                events: vec![Event::Paste(before.clone())],
                ..Default::default()
            },
            |ui| {
                e.range_input(ui, &mut text);
            },
        );
        output.textures_delta.clear();
        assert_eq!(text, before);
        let hits = visible(
            &format!("{}été", " ".repeat(16383)),
            16384..16388,
            "ÉTÉ",
            false,
            true,
            true,
        );
        assert_eq!(hits.first(), Some(&(0..4)));
    }
    #[test]
    #[ignore = "opt-in layout timing"]
    fn profile_layout() {
        if std::env::var_os("KITE_PROFILE").is_none() {
            return;
        }
        let ctx = Context::default();
        for pattern in [
            "x",
            "0,",
            r#""a":1,"#,
            "[{",
            "1,\n",
            r#""a\\\"b","#,
            r#""{{field}}","#,
            r#""élève","#,
        ] {
            println!("pattern {:?}", pattern);
            for i in 0..22 {
                let mut s = pattern.repeat(16384 / pattern.len());
                s.push_str(&" ".repeat(16384 - s.len()));
                s.replace_range(..1, &format!("{}", (i as u8 + b'A') as char));
                let mut output = ctx.run_ui(Default::default(), |ui| {
                    super::highlight(ui, &s, 740., None, &[], None);
                });
                output.textures_delta.clear();
            }
        }
    }
    #[test]
    fn search_counts() {
        let s = format!("{}test Tester TEST", " ".repeat(65534));
        assert_eq!(
            search_text(&s, "Test", false, true, None, false),
            Some((65534, 1, 2))
        );
        assert_eq!(
            search_text(&s, "Test", false, true, Some(65534), true),
            Some((65546, 2, 2))
        );
        assert_eq!(search_text(&s, "Test", true, true, None, false), None)
    }
    #[test]
    fn publishing_preserves_snapshot() {
        let mut editor = Editor::default();
        let mut draft = Draft::default();
        let mut b = Body {
            mode: Mode::Json,
            text: "1".repeat(1 << 20),
            ..Default::default()
        };
        let ptr = b.text.as_ptr();
        editor.publish(&mut draft, b, true);
        assert_eq!(draft.body.as_ref().unwrap().text.as_ptr(), ptr);
        let snapshot = draft.clone();
        b = draft.body.as_ref().unwrap().open().unwrap();
        b.text.replace_range(0..1, "2");
        editor.publish(&mut draft, b, true);
        assert!(snapshot.body.unwrap().text.starts_with('1'));
        assert!(draft.body.unwrap().text.starts_with('2'))
    }
    #[test]
    fn ranges() {
        let mut s = "x".repeat(16383);
        s.push_str("😀z");
        let mut h = History::default();
        for _ in 0..400 {
            h.record(16383, "😀z", "😁z");
            s.replace_range(16383.., "😁z");
            h.step(&mut s, false).unwrap();
            assert!(s.ends_with("😀z"));
            h.step(&mut s, true).unwrap();
            assert!(s.ends_with("😁z"));
            h.step(&mut s, false).unwrap();
        }
        let paste = "a".repeat(1 << 20);
        h.record(0, "", &paste);
        s.insert_str(0, &paste);
        h.step(&mut s, false).unwrap();
        assert_eq!(s.len(), 16388);
    }
}
