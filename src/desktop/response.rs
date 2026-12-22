use super::{Tab, style::*};
use egui::*;

impl Tab {
    pub(super) fn result(&mut self, ui: &mut Ui) {
        let c = colors(ui);
        let (bar, _) = ui.allocate_exact_size(vec2(ui.available_width(), 40.), Sense::hover());
        ui.painter().text(
            bar.left_center(),
            Align2::LEFT_CENTER,
            "Response",
            FontId::new(14., FontFamily::Name("heading".into())),
            c.ink,
        );
        rule(ui, bar);
        let Some(reply) = &self.reply else {
            if self.active.is_some()
                && let Some(data) = self.progress.3.get()
            {
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_millis(100));
                ui.weak(format!(
                    "Receiving · {} B · first bytes · Esc to cancel",
                    self.progress.2.load(std::sync::atomic::Ordering::Relaxed)
                ));
                ScrollArea::both().show(ui, |ui| {
                    if let Ok(s) = std::str::from_utf8(data)
                        && !s.contains('\0')
                    {
                        ui.monospace(s);
                    } else {
                        for row in data.chunks(16) {
                            ui.monospace(
                                row.iter().map(|b| format!("{b:02X} ")).collect::<String>(),
                            );
                        }
                    }
                });
                return;
            }
            let area = ui.available_rect_before_wrap();
            let ctr = area.center();
            if area.height() > 100. {
                plane(ui.painter(), ctr - vec2(0., 36.), 30., c.muted);
            }
            let waiting = self.active.is_some();
            ui.painter().text(
                ctr,
                Align2::CENTER_CENTER,
                if waiting {
                    "Waiting for response…"
                } else if self.previous.is_some() {
                    "Opening previous response…"
                } else {
                    "No response yet"
                },
                FontId::new(16., FontFamily::Name("heading".into())),
                c.ink,
            );
            let hint = if waiting {
                {
                    ui.ctx()
                        .request_repaint_after(std::time::Duration::from_millis(100));
                    let received = self.progress.2.load(std::sync::atomic::Ordering::Relaxed);
                    let total = self.progress.1.load(std::sync::atomic::Ordering::Relaxed);
                    if received > 0 {
                        format!("Received {received} B · Esc to cancel")
                    } else if total > 0 {
                        ui.ctx()
                            .request_repaint_after(std::time::Duration::from_millis(100));
                        format!(
                            "Upload {} / {} B · Esc to cancel",
                            self.progress.0.load(std::sync::atomic::Ordering::Relaxed),
                            total
                        )
                    } else {
                        "Press Esc to cancel.".into()
                    }
                }
            } else {
                format!("Enter a URL and press {SEND_KEY} to send.")
            };
            ui.painter().text(
                ctr + vec2(0., 28.),
                Align2::CENTER_CENTER,
                hint,
                FontId::proportional(14.),
                c.muted,
            );
            return;
        };
        let r = match reply {
            Ok(r) => r,
            Err(e) => {
                ui.add_space(12.);
                ui.colored_label(
                    if e == "Cancelled" {
                        c.muted
                    } else {
                        ui.visuals().error_fg_color
                    },
                    e,
                );
                if !self.inspector.trace.snapshots().is_empty() {
                    ui.toggle_value(&mut self.inspector.open, "TLS details");
                    if self.inspector.open {
                        self.inspector.show(ui, None);
                    }
                }
                return;
            }
        };
        let mut meta = ui.new_child(
            UiBuilder::new()
                .max_rect(bar.with_min_x(bar.left() + 86.))
                .layout(Layout::right_to_left(Align::Center)),
        );
        meta.spacing_mut().item_spacing.x = 12.;
        meta.colored_label(c.muted, format!("{} B", r.bytes));
        meta.colored_label(c.muted, format!("{} ms", r.elapsed.as_millis()));
        let status = if r.status.is_success() {
            c.accent
        } else {
            ui.visuals().warn_fg_color
        };
        let full = r.status.to_string();
        let font = FontId::new(14., FontFamily::Name("heading".into()));
        let mut text = meta
            .painter()
            .layout_no_wrap(full.clone(), font.clone(), status);
        if text.size().x + 180. > meta.available_width() {
            text = meta
                .painter()
                .layout_no_wrap(r.status.as_u16().to_string(), font, status);
        }
        let (badge, tip) = meta.allocate_exact_size(vec2(text.size().x + 16., 24.), Sense::hover());
        tip.on_hover_text(full);
        meta.painter().rect_filled(
            badge,
            5.,
            if r.status.is_success() {
                c.selected
            } else {
                c.table
            },
        );
        meta.painter()
            .galley(badge.center() - text.size() / 2., text, status);
        if let Some(t) = &r.tls {
            meta.label(
                t.protocol
                    .map_or_else(|| "TLS unknown".into(), |v| format!("{v:?}")),
            )
            .on_hover_ui(|ui| {
                ui.label(format!(
                    "Cipher {:?}\nGroup {:?}\nPeer certificates {}",
                    t.cipher,
                    t.group,
                    t.chain.len()
                ));
            });
        }
        meta.colored_label(c.muted, format!("{:?}", r.version));
        if let Some(error) = &r.interrupted {
            ui.colored_label(ui.visuals().error_fg_color, error);
        }
        if r.invalid_json {
            ui.colored_label(
                ui.visuals().warn_fg_color,
                "Outgoing JSON was invalid after substitution · sent as entered",
            );
        }
        if r.saved {
            ui.weak("Saved original response to the selected file");
        }
        if r.omitted {
            ui.weak("Previous result · Headers and body omitted for privacy");
            return;
        }
        if r.sensitive {
            ui.weak("Private result · Only status and timing will be restored");
        }
        ui.horizontal_wrapped(|ui| {
            if self.previous.is_some() {
                ui.colored_label(c.accent, "Previous result")
                    .on_hover_text(format!("Received at {} s since Unix epoch", r.timestamp));
            }
            if r.tls.is_some() || r.history.is_some() {
                ui.toggle_value(&mut self.inspector.open, "TLS");
            }
            for (headers, label) in [(false, "Body"), (true, "Headers")] {
                if ui
                    .selectable_label(!self.inspector.open && self.headers == headers, label)
                    .clicked()
                {
                    self.headers = headers;
                    self.inspector.open = false;
                    self.page = 0;
                }
            }
            if r.bytes > r.retained() {
                if r.preview.len() == super::transport::PREVIEW {
                    ui.colored_label(c.muted, "Partial preview · first 512 KiB");
                } else {
                    ui.colored_label(
                        c.muted,
                        format!("Incomplete preview · {} bytes retained", r.preview.len()),
                    );
                }
            }
        });
        if self.inspector.open {
            self.inspector.show(ui, r.history.as_ref());
            return;
        }
        if !self.headers {
            self.viewer.show(ui, r);
            return;
        }
        let bytes = if self.headers {
            r.headers.as_bytes()
        } else {
            &r.preview
        };
        if bytes.is_empty() {
            ui.weak(if !self.headers && r.bytes > 0 {
                "Body preview unavailable"
            } else {
                "Empty response"
            });
            return;
        }
        let pages = bytes.len().div_ceil(8192);
        self.page = self.page.min(pages - 1);
        if pages > 1 {
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(self.page > 0, Button::new("Previous"))
                    .clicked()
                {
                    self.page -= 1;
                }
                ui.label(format!("{} / {pages}", self.page + 1));
                if ui
                    .add_enabled(self.page + 1 < pages, Button::new("Next"))
                    .clicked()
                {
                    self.page += 1;
                }
            });
        }
        ui.add_space(6.);
        ScrollArea::both()
            .id_salt(("preview", self.headers, self.page))
            .show(ui, |ui| {
                let page = String::from_utf8_lossy(
                    &bytes[8192 * self.page..bytes.len().min((self.page + 1) * 8192)],
                );
                ui.add(
                    Label::new(RichText::new(page).monospace())
                        .extend()
                        .selectable(true),
                );
            });
    }
}
