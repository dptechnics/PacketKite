//! Shared read-only and editable byte grid. Retain bounded edit deltas.
use egui::*;
use packetkite::body::data;
#[derive(Default)]
pub(super) struct GridState {
    pub snap: Option<bool>,
    pub drag: super::selection::Drag,
    pub hits: Vec<std::ops::Range<usize>>,
    needle: Vec<u8>,
    pub cursor: usize,
    pub anchor: usize,
    pub target: Option<usize>,
    pub copy: Option<bool>,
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
            if self.history.is_empty() {
                self.message = "Change exceeds 1 MiB undo budget".into()
            }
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
                        self.message.clear();
                        self.apply(b, v, false);
                        changed = true;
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
                            self.needle = v.clone();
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
        if ui.memory(|m| m.has_focus(ui.make_persistent_id("byte-focus"))) {
            if ui.input(|i| i.events.iter().any(|e| matches!(e, Event::Cut))) {
                let span = self.range(b.len());
                if span.len() > 262144 {
                    self.message = "Cut exceeds 256 KiB clipboard limit".into()
                } else if !span.is_empty() {
                    ui.ctx()
                        .copy_text(b[span].iter().map(|v| format!("{v:02X} ")).collect());
                    self.apply(b, vec![], true);
                    changed = true
                }
            }
            if let Some(text) = ui.input(|i| {
                i.events.iter().find_map(|e| {
                    if let Event::Paste(v) = e {
                        Some(v.clone())
                    } else {
                        None
                    }
                })
            }) {
                match data::hex(&text) {
                    Ok(bytes) if !bytes.is_empty() && bytes.len() + b.len() <= 16 << 20 => {
                        self.apply(b, bytes, false);
                        changed = true
                    }
                    _ => self.message = "Paste hexadecimal pairs within the edit limit".into(),
                }
            }
            if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Backspace))
                && (self.cursor > 0 || self.cursor != self.anchor)
            {
                if self.cursor == self.anchor {
                    self.jump(self.cursor - 1)
                }
                self.apply(b, vec![], true);
                changed = true
            }
            if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Delete))
                && self.cursor < b.len()
            {
                self.apply(b, vec![], true);
                changed = true
            }
            for (key, redo) in [(Key::Z, false), (Key::Y, true)] {
                if ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, key)) {
                    changed |= self.undo(b, redo)
                }
            }
        }
        if changed {
            self.needle.clear()
        }
        self.view(ui, b, 0);
        changed
    }
    pub fn range(&self, n: usize) -> std::ops::Range<usize> {
        self.cursor.min(self.anchor).min(n)..self.cursor.max(self.anchor).saturating_add(1).min(n)
    }
    pub fn view(&mut self, ui: &mut Ui, b: &[u8], base: usize) {
        self.window(ui, b, base, b.len())
    }
    pub fn window(&mut self, ui: &mut Ui, b: &[u8], base: usize, total: usize) {
        self.cursor = self.cursor.min(total);
        self.anchor = self.anchor.min(total);
        let cols = if ui.available_width() > 660. {
            16
        } else if ui.available_width() > 345. {
            8
        } else {
            4
        };
        let grid_id = ui.make_persistent_id("byte-focus");
        ui.interact(ui.min_rect(), grid_id, Sense::focusable_noninteractive());
        if ui.memory(|m| m.has_focus(grid_id)) {
            let mods = ui.input(|i| i.modifiers);
            if ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::A)) {
                self.mark(0, total)
            }
            let old = self.cursor;
            for (k, step) in [
                (Key::ArrowLeft, -1),
                (Key::ArrowRight, 1),
                (Key::ArrowUp, -(cols as isize)),
                (Key::ArrowDown, cols as isize),
                (Key::PageDown, 16384),
                (Key::PageUp, -16384),
                (Key::Home, -((old % cols) as isize)),
                (Key::End, (cols - 1 - old % cols) as isize),
            ] {
                if ui.input_mut(|i| i.consume_key(mods, k)) {
                    self.cursor = match k {
                        Key::Home if mods.command => 0,
                        Key::End if mods.command => total.saturating_sub(1),
                        _ => old.saturating_add_signed(step).min(total),
                    };
                    if !mods.shift {
                        self.anchor = self.cursor
                    }
                    self.scroll = true;
                    self.target = Some(self.cursor);
                }
            }
        }
        let keyboard_copy = ui.memory(|m| m.has_focus(grid_id))
            && ui.input(|i| i.events.iter().any(|e| matches!(e, Event::Copy)));
        ui.horizontal_wrapped(|ui| {
            ui.weak(format!("{} B", self.range(total).len()));
            ui.monospace(format!("{:08X}", self.cursor));
            ui.add(
                TextEdit::singleline(&mut self.offset)
                    .desired_width(76.)
                    .hint_text("Hex offset"),
            );
            if ui.button("Go").clicked() {
                if let Ok(pos) = usize::from_str_radix(self.offset.trim_start_matches("0x"), 16)
                    && pos <= total
                {
                    self.jump(pos);
                    self.target = Some(pos)
                } else {
                    self.message = "Offset outside body".into()
                }
            }
            ui.toggle_value(&mut self.show, "Inspector");
            for (name, escape) in [("Copy hex", false), ("Escaped", true)] {
                if ui.small_button(name).clicked() || keyboard_copy && !escape {
                    let absolute = self.range(total);
                    if absolute.start < base || absolute.end > base + b.len() {
                        self.copy = Some(escape);
                        ui.ctx().request_repaint();
                        continue;
                    }
                    let range = absolute.start - base..absolute.end - base;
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
                ui.monospace(data::inspect(
                    &b[self.cursor.saturating_sub(base).min(b.len())..],
                    !self.big,
                ));
            });
        }
        if !self.message.is_empty() {
            ui.weak(&self.message);
        }
        let mut scroll = ScrollArea::both().id_salt("bytes");
        if std::mem::take(&mut self.scroll) {
            scroll = scroll
                .vertical_scroll_offset((self.cursor.saturating_sub(base) / cols) as f32 * 21.)
        }
        ui.spacing_mut().item_spacing = vec2(0., 2.);
        let area = self
            .drag
            .area(scroll)
            .show_rows(ui, 19., 1 + b.len() / cols, |ui, range| {
                if !self.needle.is_empty() {
                    self.hits.clear();
                    let start = (range.start * cols).saturating_sub(self.needle.len());
                    let end = (range.end * cols + self.needle.len()).min(b.len());
                    for hit in memchr::memmem::find_iter(&b[start..end], &self.needle) {
                        self.hits.push(start + hit..start + hit + self.needle.len())
                    }
                }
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
                                let (rect, resp) =
                                    ui.allocate_exact_size(vec2(w, 19.), Sense::click());
                                if i > b.len() {
                                    continue;
                                }
                                if resp.contains_pointer()
                                    && ui.input(|i| i.pointer.primary_pressed())
                                {
                                    self.drag.active = true;
                                    if !ui.input(|i| i.modifiers.shift) {
                                        self.anchor = base + i
                                    }
                                }
                                if resp.clicked()
                                    || (self.drag.active
                                        && resp.contains_pointer()
                                        && ui.input(|s| s.pointer.primary_down()))
                                {
                                    ui.memory_mut(|m| m.request_focus(grid_id));
                                    self.cursor = base + i;
                                    if !ui.input(|s| s.modifiers.shift)
                                        && (resp.clicked()
                                            || ui.input(|s| s.pointer.primary_pressed()))
                                    {
                                        self.anchor = self.cursor
                                    }
                                }
                                if (self.cursor.min(self.anchor)..=self.cursor.max(self.anchor))
                                    .contains(&(base + i))
                                {
                                    ui.painter().rect_filled(
                                        rect,
                                        2.,
                                        ui.visuals().selection.bg_fill,
                                    );
                                } else if self
                                    .hits
                                    .get(self.hits.partition_point(|r| r.end <= i))
                                    .is_some_and(|r| r.contains(&i))
                                {
                                    ui.painter().rect_filled(
                                        rect,
                                        1.,
                                        if ui.visuals().dark_mode {
                                            Color32::from_rgb(90, 65, 0)
                                        } else {
                                            Color32::LIGHT_YELLOW
                                        },
                                    );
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
        let dir = self.drag.advance(ui, &area);
        if let Some(p) = self.drag.pointer(ui)
            && !area.inner_rect.contains(p)
        {
            let xy = area.inner_rect.clamp(p) - area.inner_rect.min + area.state.clamped_offset();
            let col = (((xy.x - 85.).max(0.) / 24.) as usize).min(cols - 1);
            self.cursor = (base + (xy.y / 21.) as usize * cols + col).min(total.saturating_sub(1));
            if dir < 0 && base > 0 || dir > 0 && base + b.len() < total {
                self.target = Some(if dir < 0 { base - 1 } else { base + b.len() });
                self.drag.turn(ui, dir);
            }
        }
        if b.len() < total
            && area
                .inner_rect
                .contains(ui.input(|i| i.pointer.hover_pos().unwrap_or_default()))
        {
            let delta = ui.input(|i| i.smooth_scroll_delta.y);
            let y = area.state.clamped_offset().y;
            if delta < 0.
                && y + area.inner_rect.height() + 1. >= area.content_size.y
                && base + b.len() < total
            {
                self.target = Some(base + b.len());
                self.scroll = true
            }
            if delta > 0. && y <= 0. && base > 0 {
                self.target = Some(base - 1)
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn across_pages() {
        let mut g = GridState::default();
        let mut b = vec![42; 65536];
        g.mark(16380, 32768);
        g.apply(&mut b, vec![0, 255], false);
        assert_eq!(&b[16379..16383], &[42, 0, 255, 42]);
        assert!(g.undo(&mut b, false));
        assert_eq!(b, vec![42; 65536]);
        assert!(g.undo(&mut b, true));
    }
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
