//! Shared read-only and editable byte grid. Retain bounded edit deltas.
use egui::*;
use packetkite::body::data;
#[derive(Default)]
pub(super) struct GridState {
    pub cursor: usize,
    anchor: usize,
    offset: String,
    input: String,
    overwrite: bool,
    big: bool,
    pub show: bool,
    scroll: bool,
    history: Vec<Change>,
    redo: Vec<Change>,
    pub message: String,
}
struct Change {
    at: usize,
    old: Vec<u8>,
    new: Vec<u8>,
}
impl GridState {
    fn apply(&mut self, bytes: &mut Vec<u8>, data: Vec<u8>, delete: bool) {
        let at = self.cursor.min(self.anchor).min(bytes.len());
        let end = if self.anchor != self.cursor {
            self.anchor.max(self.cursor).saturating_add(1)
        } else if delete {
            at + 1
        } else if self.overwrite {
            at + data.len()
        } else {
            at
        };
        let old = bytes
            .splice(at..end.min(bytes.len()), data.iter().copied())
            .collect();
        self.cursor = at + data.len();
        self.anchor = self.cursor;
        self.redo.clear();
        self.history.push(Change { at, old, new: data });
        while self.history.len() > 128
            || self
                .history
                .iter()
                .map(|c| c.old.len() + c.new.len())
                .sum::<usize>()
                > 1 << 20
        {
            self.history.remove(0);
        }
        self.scroll = true;
    }
    fn undo(&mut self, b: &mut Vec<u8>, redo: bool) -> bool {
        let (src, dst) = if redo {
            (&mut self.redo, &mut self.history)
        } else {
            (&mut self.history, &mut self.redo)
        };
        let Some(c) = src.pop() else { return false };
        let (old, new) = if redo {
            (&c.old, &c.new)
        } else {
            (&c.new, &c.old)
        };
        if b.get(c.at..c.at + old.len()) != Some(old) {
            return false;
        }
        b.splice(c.at..c.at + old.len(), new.iter().copied());
        self.cursor = c.at;
        self.anchor = c.at;
        self.scroll = true;
        dst.push(c);
        true
    }
    pub fn selection(&self, b: &[u8]) -> Vec<u8> {
        let a = self.cursor.min(self.anchor).min(b.len());
        let z = self.cursor.max(self.anchor).saturating_add(1).min(b.len());
        b[a..z].to_vec()
    }
    pub fn mark(&mut self, at: usize, len: usize) {
        self.jump(at);
        self.anchor = at + len.saturating_sub(1)
    }
    pub fn jump(&mut self, at: usize) {
        self.cursor = at;
        self.anchor = at;
        self.scroll = true
    }
    pub fn edit(&mut self, ui: &mut Ui, b: &mut Vec<u8>) -> bool {
        let mut changed = false;
        ui.horizontal_wrapped(|ui| {
            ui.add(
                TextEdit::singleline(&mut self.input)
                    .font(TextStyle::Monospace)
                    .desired_width(140.)
                    .hint_text("01 02 FF"),
            );
            ui.checkbox(&mut self.overwrite, "Overwrite");
            if ui
                .button(if self.overwrite { "Write" } else { "Insert" })
                .clicked()
            {
                match data::hex(&self.input) {
                    Ok(v) if b.len().saturating_add(v.len()) > 16 << 20 => {
                        self.message = "Use Binary File for larger payloads".into()
                    }
                    Ok(v) if !v.is_empty() => {
                        self.apply(b, v, false);
                        changed = true;
                        self.message.clear()
                    }
                    _ => self.message = "Enter complete hexadecimal pairs".into(),
                }
            }
            if ui.button("Delete").clicked() && self.cursor < b.len() {
                self.apply(b, vec![], true);
                changed = true
            }
            if ui.button("Undo").clicked() {
                changed |= self.undo(b, false)
            }
            if ui.button("Redo").clicked() {
                changed |= self.undo(b, true)
            }
            for (title, hex) in [("Find hex", true), ("Find text", false)] {
                if ui.button(title).clicked() {
                    let needle = if hex {
                        data::hex(&self.input)
                    } else {
                        Ok(self.input.as_bytes().to_vec())
                    };
                    match needle {
                        Ok(v) if !v.is_empty() => {
                            let start = (self.cursor + 1).min(b.len());
                            if let Some(i) = memchr::memmem::find(&b[start..], &v)
                                .map(|p| p + start)
                                .or_else(|| memchr::memmem::find(b, &v))
                            {
                                self.jump(i);
                                self.anchor = i + v.len() - 1;
                                self.message.clear()
                            } else {
                                self.message = "No match".into()
                            }
                        }
                        _ => self.message = "Invalid search".into(),
                    }
                }
            }
        });
        self.view(ui, b, 0);
        changed
    }
    pub fn view(&mut self, ui: &mut Ui, b: &[u8], base: usize) {
        self.cursor = self.cursor.min(b.len());
        self.anchor = self.anchor.min(b.len());
        let cols = if ui.available_width() > 660. {
            16
        } else if ui.available_width() > 345. {
            8
        } else {
            4
        };
        ui.horizontal_wrapped(|ui| {
            ui.monospace(format!("{:08X}", base + self.cursor));
            ui.add(
                TextEdit::singleline(&mut self.offset)
                    .desired_width(76.)
                    .hint_text("Hex offset"),
            );
            if ui.button("Go").clicked() {
                if let Ok(pos) = usize::from_str_radix(self.offset.trim_start_matches("0x"), 16)
                    && pos >= base
                    && pos <= base + b.len()
                {
                    self.jump(pos - base)
                } else {
                    self.message = "Offset outside current window".into()
                }
            }
            ui.toggle_value(&mut self.show, "Inspector");
            for (name, escape) in [("Copy hex", false), ("Escaped", true)] {
                if ui.small_button(name).clicked() {
                    let range = self.cursor.min(self.anchor)
                        ..(self.cursor.max(self.anchor) + 1).min(b.len());
                    if range.len() > 262144 {
                        self.message = "Select up to 256 KiB".into()
                    } else {
                        ui.ctx().copy_text(
                            b[range]
                                .iter()
                                .map(|v| {
                                    if escape {
                                        format!("\\x{v:02x}")
                                    } else {
                                        format!("{v:02X} ")
                                    }
                                })
                                .collect(),
                        )
                    }
                }
            }
        });
        if self.show {
            ui.horizontal_wrapped(|ui| {
                ui.checkbox(&mut self.big, "Big endian");
                ui.monospace(data::inspect(&b[self.cursor..], !self.big));
            });
        }
        if !self.message.is_empty() {
            ui.weak(&self.message);
        }
        let mut scroll = ScrollArea::both().id_salt("bytes");
        if std::mem::take(&mut self.scroll) {
            scroll = scroll.vertical_scroll_offset((self.cursor / cols) as f32 * 21.)
        }
        ui.spacing_mut().item_spacing = vec2(0., 2.);
        scroll.show_rows(ui, 19., 1 + b.len() / cols, |ui, range| {
            for row in range {
                let at = row * cols;
                ui.horizontal(|ui| {
                    ui.add_sized(
                        [85., 19.],
                        Label::new(
                            RichText::new(format!("{:08X}", base + at))
                                .weak()
                                .monospace(),
                        ),
                    );
                    for ascii in [false, true] {
                        for i in at..at + cols {
                            let w = if ascii { 10. } else { 24. };
                            let (rect, resp) = ui.allocate_exact_size(vec2(w, 19.), Sense::click());
                            if i > b.len() {
                                continue;
                            }
                            if resp.clicked() {
                                resp.request_focus();
                                self.cursor = i;
                                if !ui.input(|s| s.modifiers.shift) {
                                    self.anchor = i
                                }
                            }
                            if resp.has_focus() {
                                for (k, step) in [
                                    (Key::ArrowLeft, -1),
                                    (Key::ArrowRight, 1),
                                    (Key::ArrowUp, -(cols as isize)),
                                    (Key::ArrowDown, cols as isize),
                                ] {
                                    if ui.input_mut(|s| s.consume_key(Modifiers::NONE, k)) {
                                        self.jump(
                                            self.cursor.saturating_add_signed(step).min(b.len()),
                                        )
                                    }
                                }
                            }
                            if (self.cursor.min(self.anchor)..=self.cursor.max(self.anchor))
                                .contains(&i)
                            {
                                ui.painter()
                                    .rect_filled(rect, 2., ui.visuals().selection.bg_fill);
                            }
                            if let Some(v) = b.get(i) {
                                let label = if !ascii {
                                    format!("{v:02X}")
                                } else if v.is_ascii_graphic() {
                                    char::from(*v).to_string()
                                } else {
                                    ".".into()
                                };
                                ui.painter().text(
                                    rect.center(),
                                    Align2::CENTER_CENTER,
                                    label,
                                    FontId::monospace(13.),
                                    ui.visuals().text_color(),
                                );
                            }
                        }
                        ui.add_space(8.);
                    }
                });
            }
        });
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn byte_changes() {
        let mut g = GridState::default();
        let mut b = vec![0, 255];
        g.jump(1);
        g.apply(&mut b, vec![42], false);
        assert_eq!(b, [0, 42, 255]);
        assert!(g.undo(&mut b, false));
        assert!(g.undo(&mut b, true));
        g.overwrite = true;
        g.apply(&mut b, vec![3], false);
        assert_eq!(b, [0, 3, 255]);
        g.jump(1);
        g.apply(&mut b, vec![], true);
        assert_eq!(b, [0, 255]);
    }
}
