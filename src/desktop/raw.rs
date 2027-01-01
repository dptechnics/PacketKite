//! Page-local scalar boundaries mapped to absolute source offsets.
use super::{body_ui, bytes_ui::GridState};
use egui::*;
pub(super) struct Page {
    pub text: String,
    pub start: usize,
    pub wide: bool,
}
impl Page {
    fn has_next(&self, offsets: &[(usize, usize)], total: usize) -> bool {
        offsets.last().map_or(self.start, |p| p.0) < total
    }
    fn boundaries(&self) -> Vec<(usize, usize)> {
        let mut offset = self.start;
        let mut v = vec![];
        for (i, c) in self.text.char_indices() {
            v.push((offset, i));
            offset += if self.wide {
                c.len_utf16() * 2
            } else {
                c.len_utf8()
            };
        }
        v.push((offset, self.text.len()));
        v
    }
    pub fn show(&self, ui: &mut Ui, g: &mut GridState, total: usize, wrap: bool, lines: bool) {
        let offsets = self.boundaries();
        // The previous page can only target a byte. Complete the selected
        // scalar once the destination page is decoded, including surrogate pairs.
        if let Some(extend) = g.snap.take() {
            let i = offsets.partition_point(|(p, _)| *p <= g.cursor);
            if i > 0 && i < offsets.len() {
                if !extend {
                    g.anchor = offsets[i - 1].0
                }
                g.cursor = if g.cursor < g.anchor {
                    offsets[i - 1].0
                } else {
                    offsets[i].0 - 1
                };
            }
        }
        let selection = g.range(total);
        let local = |p| {
            offsets[offsets
                .partition_point(|(at, _)| *at < p)
                .min(offsets.len() - 1)]
            .1
        };
        let highlight = local(selection.start)..local(selection.end);
        let focus = ui.make_persistent_id("raw-range");
        ui.interact(ui.min_rect(), focus, Sense::focusable_noninteractive());
        if ui.memory(|m| m.has_focus(focus)) {
            let mods = ui.input(|i| i.modifiers);
            if ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::A)) {
                g.mark(0, total)
            }
            if ui.input(|i| i.events.iter().any(|e| matches!(e, Event::Copy))) {
                g.copy = Some(false);
                ui.ctx().request_repaint()
            }
            for key in [
                Key::ArrowRight,
                Key::ArrowLeft,
                Key::ArrowUp,
                Key::ArrowDown,
                Key::PageUp,
                Key::PageDown,
                Key::Home,
                Key::End,
            ] {
                if ui.input_mut(|i| i.consume_key(mods, key)) {
                    let old = g.cursor;
                    let idx = offsets
                        .partition_point(|(at, _)| *at <= old)
                        .saturating_sub(1);
                    let next = match key {
                        Key::Home if mods.command => 0,
                        Key::End if mods.command => total.saturating_sub(1),
                        Key::Home | Key::End | Key::ArrowUp | Key::ArrowDown => {
                            let mut point = super::selection::Selection::default();
                            point.set(offsets[idx].1, false);
                            point.movement(&self.text, key, Modifiers::NONE);
                            let dst = offsets.partition_point(|(_, p)| *p < point.caret);
                            if key == Key::ArrowUp && !self.text[..offsets[idx].1].contains('\n') {
                                self.start.saturating_sub(1)
                            } else if key == Key::End {
                                offsets[dst].0.saturating_sub(1).max(self.start)
                            } else {
                                offsets[dst].0
                            }
                        }
                        Key::PageUp => old.saturating_sub(16384),
                        Key::PageDown => old.saturating_add(16384),
                        Key::ArrowLeft => {
                            if idx == 0 {
                                (self.start / 16384 * 16384).saturating_sub(1)
                            } else {
                                offsets[idx - 1].0
                            }
                        }
                        _ => offsets[(idx + 1).min(offsets.len() - 1)].0,
                    }
                    .min(total.saturating_sub(1));
                    let boundary = offsets.partition_point(|(at, _)| *at <= next);
                    let (begin, end) = if boundary > 0 && boundary < offsets.len() {
                        (offsets[boundary - 1].0, offsets[boundary].0 - 1)
                    } else {
                        g.snap = Some(mods.shift);
                        (next, next)
                    };
                    if !mods.shift {
                        g.anchor = begin
                    }
                    g.cursor = if next < g.anchor { begin } else { end };
                    g.target = Some(g.cursor);
                    ui.ctx().request_repaint();
                }
            }
        }
        let area = g
            .drag
            .area(ScrollArea::new([!wrap, true]).id_salt(("raw", self.start)))
            .show(ui, |ui| {
                ui.horizontal_top(|ui| {
                    if lines {
                        ui.monospace(
                            (1..=self.text.lines().count())
                                .map(|i| format!("{i:3}\n"))
                                .collect::<String>(),
                        );
                    }
                    let galley = body_ui::highlight(
                        ui,
                        &self.text,
                        if wrap {
                            ui.available_width()
                        } else {
                            f32::INFINITY
                        },
                        Some(highlight),
                        &g.hits,
                        None,
                    );
                    let response = ui.add(
                        Label::new(galley.clone())
                            .selectable(false)
                            .sense(Sense::click_and_drag())
                            .extend(),
                    );
                    if g.target.is_some()
                        && g.cursor >= self.start
                        && g.cursor < offsets.last().map_or(0, |v| v.0)
                    {
                        let index = offsets
                            .partition_point(|(p, _)| *p <= g.cursor)
                            .saturating_sub(1);
                        let rect = galley
                            .pos_from_cursor(text::CCursor::new(index))
                            .translate(response.rect.min.to_vec2());
                        ui.scroll_to_rect(rect, None);
                    }
                    if response.drag_started() {
                        g.drag.active = true
                    }
                    if let Some(p) = g.drag.pointer(ui).or_else(|| {
                        response
                            .clicked()
                            .then(|| response.interact_pointer_pos())
                            .flatten()
                    }) {
                        ui.memory_mut(|m| m.request_focus(focus));
                        let pos = |point| {
                            galley
                                .cursor_from_pos(point - response.rect.min)
                                .index
                                .0
                                .min(offsets.len().saturating_sub(2))
                        };
                        if !ui.input(|i| i.modifiers.shift)
                            && (response.clicked() || response.drag_started())
                        {
                            g.anchor =
                                offsets[pos(ui.input(|i| i.pointer.press_origin()).unwrap_or(p))].0;
                        }
                        let at = pos(p);
                        g.cursor = if offsets[at].0 < g.anchor {
                            offsets[at].0
                        } else {
                            offsets.get(at + 1).map_or(0, |v| v.0.saturating_sub(1))
                        };
                    }
                });
            });
        let dir = g.drag.advance(ui, &area);
        if dir < 0 && self.start >= 16384 || dir > 0 && (self.start / 16384 + 1) * 16384 < total {
            g.target = Some(if dir < 0 {
                self.start / 16384 * 16384 - 1
            } else {
                (self.start / 16384 + 1) * 16384
            });
            g.drag.turn(ui, dir)
        }
        if area
            .inner_rect
            .contains(ui.input(|i| i.pointer.hover_pos().unwrap_or_default()))
        {
            let delta = ui.input(|i| i.smooth_scroll_delta.y);
            if delta < 0.
                && area.state.clamped_offset().y + area.inner_rect.height() + 1.
                    >= area.content_size.y
                && self.has_next(&offsets, total)
            {
                g.target = Some((self.start / 16384 + 1) * 16384)
            }
            if delta > 0. && area.state.clamped_offset().y <= 0. && self.start >= 16384 {
                g.target = Some((self.start / 16384 - 1) * 16384)
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn beta3_utf16_page_uses_source_offsets() {
        for (c, total, expected) in [
            ("中", 40000, true),
            ("a", 32768, false),
            ("中", 32768, false),
        ] {
            let p = Page {
                text: c.repeat(8192),
                start: 16384,
                wide: true,
            };
            assert_eq!(p.has_next(&p.boundaries(), total), expected);
        }
    }
    #[test]
    fn scalar_offsets() {
        for wide in [false, true] {
            let p = Page {
                text: "😀\r\né".into(),
                start: 16383,
                wide,
            };
            let offsets = p.boundaries();
            assert_eq!(offsets[1], (16387, 4));
            assert_eq!(offsets[3].0, if wide { 16391 } else { 16389 });
        }
    }
}
