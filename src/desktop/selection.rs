//! Absolute UTF-8 endpoints. Never allocate a document for cursor movement.
use egui::*;
use std::ops::Range;
pub(super) const PAGE: usize = 16384;
#[derive(Default)]
pub(super) struct Selection {
    pub anchor: usize,
    pub caret: usize,
    pub drag: Drag,
}
impl Selection {
    pub fn range(&self) -> Range<usize> {
        self.anchor.min(self.caret)..self.anchor.max(self.caret)
    }
    pub fn set(&mut self, at: usize, extend: bool) {
        self.caret = at;
        if !extend {
            self.anchor = at
        }
    }
    pub fn clamp(&mut self, s: &str) {
        self.caret = s.floor_char_boundary(self.caret.min(s.len()));
        self.anchor = s.floor_char_boundary(self.anchor.min(s.len()));
    }
    pub fn movement(&mut self, s: &str, key: Key, m: Modifiers) -> bool {
        let p = self.caret;
        let next = match key {
            Key::A if m.command => {
                self.anchor = 0;
                self.caret = s.len();
                return true;
            }
            Key::Home if m.command => 0,
            Key::End if m.command => s.len(),
            Key::ArrowLeft | Key::ArrowRight if !m.shift && self.anchor != p => {
                if key == Key::ArrowLeft {
                    self.range().start
                } else {
                    self.range().end
                }
            }
            Key::ArrowLeft => s.floor_char_boundary(p.saturating_sub(1)),
            Key::ArrowRight => s.ceil_char_boundary((p + 1).min(s.len())),
            Key::PageUp => s.floor_char_boundary(p.saturating_sub(PAGE)),
            Key::PageDown => s.ceil_char_boundary((p + PAGE).min(s.len())),
            Key::Home => line_start(s, p),
            Key::End => line_end(s, p),
            Key::ArrowUp | Key::ArrowDown => {
                let a = line_start(s, p);
                let col = s[a..p].chars().count();
                let start = if key == Key::ArrowUp {
                    if a == 0 {
                        self.set(0, m.shift);
                        return true;
                    }
                    line_start(s, a - 1)
                } else {
                    (line_end(s, p) + 1).min(s.len())
                };
                let line = &s[start..line_end(s, start)];
                start + line.char_indices().nth(col).map_or(line.len(), |x| x.0)
            }
            _ => return false,
        };
        self.set(next, m.shift);
        true
    }
}
fn line_start(s: &str, p: usize) -> usize {
    memchr::memrchr(b'\n', &s.as_bytes()[..p]).map_or(0, |v| v + 1)
}
fn line_end(s: &str, p: usize) -> usize {
    memchr::memchr(b'\n', &s.as_bytes()[p..]).map_or(s.len(), |v| v + p)
}
#[derive(Default)]
pub(super) struct Drag {
    pub active: bool,
    pub offset: Option<Vec2>,
}
impl Drag {
    pub fn area(&mut self, area: ScrollArea) -> ScrollArea {
        if let Some(v) = self.offset.take() {
            area.scroll_offset(v)
        } else {
            area
        }
    }
    pub fn pointer(&mut self, ui: &Ui) -> Option<Pos2> {
        if !ui.input(|i| i.pointer.primary_down()) {
            self.active = false
        }
        if self.active {
            ui.input(|i| i.pointer.interact_pos())
        } else {
            None
        }
    }
    /// Return -1/1 when a drag crosses the beginning/end of a loaded page.
    pub fn advance<T>(&mut self, ui: &Ui, area: &egui::scroll_area::ScrollAreaOutput<T>) -> i32 {
        let Some(p) = self.pointer(ui) else { return 0 };
        let rect = area.inner_rect;
        let delta = p - rect.clamp(p);
        if delta == Vec2::ZERO {
            return 0;
        }
        let max = (area.content_size - rect.size()).max(Vec2::ZERO);
        let old = area.state.clamped_offset();
        let next = (old + delta.clamp(Vec2::splat(-48.), Vec2::splat(48.))).clamp(Vec2::ZERO, max);
        if next != old {
            self.offset = Some(next);
            ui.ctx().request_repaint();
            return 0;
        }
        if delta.y < 0. || delta.y == 0. && delta.x < 0. {
            -1
        } else {
            1
        }
    }
    pub fn turn(&mut self, ui: &Ui, dir: i32) {
        self.offset = Some(if dir < 0 {
            Vec2::splat(1e8_f32)
        } else {
            Vec2::ZERO
        });
        ui.ctx().request_repaint()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn keyboard_boundaries() {
        let s = format!("{}😀\r\n{}é", "x".repeat(PAGE - 1), "y".repeat(3 * PAGE));
        let mut a = Selection::default();
        a.set(PAGE - 1, false);
        a.movement(&s, Key::ArrowRight, Modifiers::SHIFT);
        assert_eq!(&s[a.range()], "😀");
        a.movement(&s, Key::End, Modifiers::SHIFT | Modifiers::COMMAND);
        assert!(s[a.range()].ends_with('é'));
        a.movement(&s, Key::Home, Modifiers::SHIFT | Modifiers::COMMAND);
        assert_eq!(a.anchor, PAGE - 1);
        assert_eq!(a.caret, 0)
    }
}
