//! Page-local scalar boundaries mapped to absolute source offsets.
use super::{body_ui, bytes_ui::GridState};
use egui::*;
pub(super) struct Page {
    pub text: String,
    pub start: usize,
    pub wide: bool,
}
impl Page {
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
                        Key::Home => self.start,
                        Key::End => offsets.last().map_or(0, |p| p.0.saturating_sub(1)),
                        Key::PageUp => old.saturating_sub(16384),
                        Key::PageDown => old.saturating_add(16384),
                        Key::ArrowUp | Key::ArrowLeft => {
                            if idx == 0 {
                                self.start.saturating_sub(1)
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
                        (next, next)
                    };
                    if !mods.shift {
                        g.anchor = begin
                    }
                    g.cursor = if next < g.anchor { begin } else { end };
                    g.target = Some(g.cursor);
                }
            }
        }
        let area = ScrollArea::new([!wrap, true])
            .id_salt(("raw", self.start))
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
                    );
                    let response = ui.add(
                        Label::new(galley.clone())
                            .selectable(false)
                            .sense(Sense::click_and_drag())
                            .extend(),
                    );
                    if (response.clicked() || response.dragged() || response.drag_started())
                        && let Some(p) = response.interact_pointer_pos()
                    {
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
        if area
            .inner_rect
            .contains(ui.input(|i| i.pointer.hover_pos().unwrap_or_default()))
        {
            let delta = ui.input(|i| i.smooth_scroll_delta.y);
            if delta < 0.
                && area.state.clamped_offset().y + area.inner_rect.height() + 1.
                    >= area.content_size.y
                && self.start + self.text.len() < total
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
