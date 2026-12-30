use super::{Tab, style::*};
use egui::*;

#[derive(Default, PartialEq, Eq, Clone, Copy)]
pub(super) enum View {
    #[default]
    Body,
    Headers,
    Cookies,
    Timing,
}

fn received_at(timestamp: u64) -> String {
    i64::try_from(timestamp)
        .ok()
        .and_then(|n| time::OffsetDateTime::from_unix_timestamp(n).ok())
        .map_or_else(
            || "Time unavailable".into(),
            |t| {
                format!(
                    "{} {:02}:{:02}:{:02} UTC",
                    t.date(),
                    t.hour(),
                    t.minute(),
                    t.second()
                )
            },
        )
}

fn timing(ui: &mut Ui, r: &packetkite::transport::Reply) {
    let ms = |t: std::time::Duration| format!("{:.2} ms", t.as_secs_f64() * 1000.);
    ScrollArea::vertical().id_salt("timing").show(ui, |ui| {
        ui.label(format!(
            "Response headers received at {}",
            received_at(r.timestamp)
        ));
        if let Some(details) = &r.details {
            ui.label(format!(
                "Time to final headers   {}",
                ms(details.headers_after)
            ))
            .on_hover_text(
                "Includes connection setup, uploads, authentication challenges and redirects.",
            );
            ui.label(format!(
                "After headers   {}",
                ms(r.elapsed.saturating_sub(details.headers_after))
            ))
            .on_hover_text("Includes reading the response body and finishing any file writes.");
            if r.redirects > 0 {
                ui.label(format!("Redirects followed   {}", r.redirects));
            }
        } else {
            ui.weak("Only total time is saved between sessions.");
        }
        ui.strong(format!("Total   {}", ms(r.elapsed)));
    });
}

fn cookies(ui: &mut Ui, r: &packetkite::transport::Reply, collection: bool) {
    let Some(d) = &r.details else {
        ui.weak("Cookie details are not saved between sessions.");
        return;
    };
    if d.cookie_count == 0 {
        ui.weak("The final response contained no Set-Cookie headers.");
        return;
    }
    ScrollArea::vertical().id_salt("response-cookies").show(ui,|ui|{
        if collection {
            ui.weak("Values are hidden. See Collection settings → Cookies for stored cookies.");
        }else{
            ui.weak("Values are hidden. Temporary requests do not store cookies.");
        }
        for cookie in &d.cookies{
            ui.horizontal_wrapped(|ui|{
                ui.monospace(&cookie.name);
                if cookie.secure {ui.weak("Secure");}
                if cookie.http_only {ui.weak("HttpOnly");}
            });
        }
        if d.cookies.len()!=d.cookie_count {
            ui.weak(format!(
                "Showing {} of {} Set-Cookie headers. Up to 64 cookies of 4 KiB each can be displayed.",
                d.cookies.len(),d.cookie_count
            ));
        }
    });
}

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
            } else if self.previous.is_some() {
                "Loading the saved preview without sending a request.".into()
            } else if self.key.is_some() || !self.draft.url.trim().is_empty() {
                format!("Click Send or press {SEND_KEY}.")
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
        if bar.width() < 460. {
            ui.horizontal_wrapped(|ui| {
                ui.strong(r.status.to_string());
                ui.label(format!("{:?}", r.version));
                ui.label(format!("{} ms", r.elapsed.as_millis()));
                ui.label(format!("{} B", r.bytes));
            });
        } else {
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
            let (badge, tip) =
                meta.allocate_exact_size(vec2(text.size().x + 16., 24.), Sense::hover());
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
        }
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
            timing(ui, r);
            return;
        }
        if r.sensitive {
            ui.weak("Private result · Only status and timing will be restored");
        }
        ui.horizontal_wrapped(|ui| {
            if self.previous.is_some() {
                ui.colored_label(c.accent, "Previous result")
                    .on_hover_text(received_at(r.timestamp));
            }
            for (view, label) in [
                (View::Body, "Body"),
                (View::Headers, "Headers"),
                (View::Cookies, "Cookies"),
                (View::Timing, "Timing"),
            ] {
                if ui
                    .selectable_label(!self.inspector.open && self.response_view == view, label)
                    .clicked()
                {
                    self.response_view = view;
                    self.inspector.open = false;
                    self.page = 0;
                }
            }
            if (r.tls.is_some() || r.history.is_some())
                && ui.selectable_label(self.inspector.open, "TLS").clicked()
            {
                self.inspector.open = true;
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
        match self.response_view {
            View::Body => return self.viewer.show(ui, r),
            View::Cookies => return cookies(ui, r, self.key.is_some()),
            View::Timing => return timing(ui, r),
            View::Headers => {}
        }
        let bytes = r.headers.as_bytes();
        if bytes.is_empty() {
            ui.weak("No response headers.");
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
            .id_salt(("response-headers", self.page))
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
