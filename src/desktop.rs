use eframe::egui::{self, *};
pub mod appearance;
mod editor;
mod response;
pub mod style;
use packetkite::{
    request::Draft,
    transport::{self, Reply},
};
use std::sync::mpsc::{Receiver, sync_channel};
use style::{PAD, colors, heading};
use tokio::task::JoinHandle;

mod collection;
#[cfg(feature = "review")]
pub mod review;
use collection::Collection;
use packetkite::document::Document;

/// A single-use mailbox. Dropping it invalidates stale completions.
struct Job<T> {
    result: Receiver<T>,
    task: JoinHandle<()>,
}
impl<T: Send + 'static> Job<T> {
    fn spawn(ctx: &egui::Context, work: impl Future<Output = T> + Send + 'static) -> Self {
        let ctx = ctx.clone();
        let (tx, result) = sync_channel(1);
        let task = tokio::spawn(async move {
            let _ = tx.send(work.await);
            ctx.request_repaint();
        });
        Self { result, task }
    }
}
impl<T> Drop for Job<T> {
    fn drop(&mut self) {
        self.task.abort()
    }
}

#[derive(Default)]
pub struct Desktop {
    draft: Draft,
    file: Option<Collection>,
    opening: Option<Job<Result<Option<Document>, String>>>,
    message: Option<String>,
    hidden: bool,
    confirm_close: bool,
    closing: bool,
    active: Option<Job<Result<Reply, String>>>,
    reply: Option<Result<Reply, String>>,
    headers: bool,
    page: usize,
    started: bool,

    pub(crate) appearance: appearance::Appearance,
    about: bool,
}

impl Desktop {
    fn dispatch(&mut self, ctx: &egui::Context) {
        self.reply = None;
        self.page = 0;
        self.headers = false;
        let plan = match self.file.as_ref().filter(|f| f.selected.is_some()) {
            Some(f) => f.plan(),
            None => self.draft.plan(),
        };
        match plan {
            Ok(plan) => {
                self.active = Some(Job::spawn(ctx, transport::send(plan)));
                if let Some(f) = &mut self.file
                    && f.selected.is_some()
                {
                    f.save(ctx);
                }
            }
            Err(e) => self.reply = Some(Err(e)),
        }
    }
}
impl eframe::App for Desktop {
    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        self.draw(ui);
    }
}
#[cfg(test)]
mod tests;

impl Desktop {
    fn draw(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        if let Some(message) = self.appearance.poll(&ctx) {
            self.message = Some(message);
        }
        let popup_open = Popup::is_any_open(&ctx);
        if let Some(r) = self
            .active
            .as_ref()
            .and_then(|job| job.result.try_recv().ok())
        {
            self.active = None;
            self.reply = Some(r);
        }
        if let Some(f) = &mut self.file {
            f.poll(&ctx);
        }
        if let Some(opened) = self
            .opening
            .as_ref()
            .and_then(|job| job.result.try_recv().ok())
        {
            self.opening = None;
            match opened {
                Ok(Some(doc)) if self.file.as_ref().is_none_or(|f| !f.pending()) => {
                    self.file = Some(Collection::new(doc));
                    self.hidden = false;
                    self.message = None;
                }
                Ok(Some(_)) => {
                    self.message = Some("Save current edits before opening another file".into())
                }
                Err(e) => self.message = Some(e),
                _ => {}
            }
        }
        let pending = self.file.as_ref().is_some_and(Collection::pending);
        if ctx.input(|i| i.viewport().close_requested()) && pending && !self.closing {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.confirm_close = true;
        }
        if self.confirm_close {
            egui::Window::new("Close PacketKite?")
                .collapsible(false)
                .show(&ctx, |ui| {
                    if !pending {
                        ui.label("Save finished.");
                    } else {
                        ui.label("Unsaved collection changes will be lost.");
                    }
                    if ui.button("Cancel").clicked() {
                        self.confirm_close = false;
                    }
                    if ui
                        .add_enabled(
                            !self.file.as_ref().is_some_and(Collection::saving),
                            egui::Button::new(if pending {
                                "Discard changes and quit"
                            } else {
                                "Quit"
                            }),
                        )
                        .clicked()
                    {
                        self.closing = true;
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                });
        }
        let shortcut = ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Enter));
        let c = colors(ui);
        Panel::top("bar")
            .frame(style::frame(c.chrome, PAD, 0))
            .exact_size(40.)
            .show(ui, |ui| {
                ui.horizontal_centered(|ui| {
                    ui.spacing_mut().item_spacing.x = 16.;
                    let icon = ui.next_widget_position() + vec2(10., 0.);
                    style::folder(ui.painter(), icon, c.ink);
                    let can_open = !pending && self.opening.is_none() && self.active.is_none();
                    if ui
                        .add(Button::new("      Open collection…").frame(false))
                        .on_hover_text("Open Postman v2.1 JSON")
                        .clicked()
                        || ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::O))
                    {
                        if can_open {
                            self.opening = Some(Job::spawn(&ctx, async {
                                let Some(handle) = rfd::AsyncFileDialog::new()
                                    .add_filter("Postman JSON", &["json"])
                                    .pick_file()
                                    .await
                                else {
                                    return Ok(None);
                                };
                                tokio::task::spawn_blocking(move || Document::open(handle.path()))
                                    .await
                                    .map_err(|e| e.to_string())?
                                    .map(Some)
                            }));
                        } else {
                            self.message =
                                Some("Finish sending and save edits before opening a file.".into())
                        }
                    }
                    if self.opening.is_some() {
                        ui.label("Opening…");
                    }
                    if let Some(f) = &mut self.file {
                        if ui
                            .add(
                                Button::new(if self.hidden {
                                    "Show tree"
                                } else {
                                    "Hide tree"
                                })
                                .frame(false),
                            )
                            .clicked()
                        {
                            self.hidden = !self.hidden;
                        }
                        if ui
                            .add_enabled(
                                self.active.is_none(),
                                Button::new("Temporary request").frame(false),
                            )
                            .clicked()
                        {
                            f.select(None);
                            self.reply = None;
                        }
                        f.status(ui);
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let about = ui.add(Button::new("      About").frame(false));
                        let icon = about.rect.left_center() + vec2(8., 0.);
                        ui.painter()
                            .circle_stroke(icon, 6.5, Stroke::new(1.1, c.ink));
                        ui.painter().text(
                            icon,
                            Align2::CENTER_CENTER,
                            "i",
                            FontId::proportional(12.),
                            c.ink,
                        );
                        if about.clicked() {
                            self.about = true;
                        }
                        self.appearance.button(ui);
                    });
                });
            });
        if self.about {
            egui::Window::new("About PacketKite").open(&mut self.about).show(&ctx,|ui|{
                ui.label("PacketKite 0.1.0 · © 2026 DPTechnics\nGPL-3.0-only · No warranty. Redistribution permitted under GPLv3.");
                ScrollArea::vertical().max_height(280.).show(ui,|ui|{ui.label(include_str!("../LICENSE"));});
            });
        }
        Panel::bottom("status")
            .frame(style::frame(c.chrome, PAD, 0))
            .exact_size(28.)
            .show(ui, |ui| {
                ui.horizontal_centered(|ui| {
                    let (dot, _) = ui.allocate_exact_size(vec2(8., 8.), Sense::hover());
                    ui.painter().circle_filled(dot.center(), 3.5, c.accent);
                    ui.colored_label(
                        c.muted,
                        if self.active.is_some() {
                            "Sending…"
                        } else {
                            "Ready"
                        },
                    );
                    ui.separator();
                    ui.colored_label(c.muted, "Direct connection");
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.colored_label(c.muted, "Redirects off");
                    });
                });
            });
        if let Some(message) = &self.message {
            let mut dismiss = false;
            Panel::top("error").show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.colored_label(ui.visuals().error_fg_color, message);
                    dismiss = ui.button("Dismiss").clicked();
                });
            });
            if dismiss {
                self.message = None
            }
        }
        if let Some(f) = &mut self.file
            && !self.hidden
        {
            Panel::left("tree")
                .frame(style::frame(c.chrome, 8, 8))
                .default_size(260.)
                .size_range(190.0..=(ui.available_width() - 570.).clamp(190., 390.))
                .show(ui, |ui| {
                    if f.sidebar(ui, self.active.is_none()) {
                        self.reply = None;
                    }
                });
        }
        let populated = self.file.as_ref().is_some_and(|f| f.selected.is_some());
        let limit = (ui.available_height() - 170.).max(204.);
        let panel = Panel::top(if populated {
            "collection-editor"
        } else {
            "editor"
        })
        .frame(style::frame(c.paper, PAD, 8))
        .default_size(if populated { 286. } else { 222. })
        .size_range(200.0..=limit)
        .resizable(true)
        .show(ui, |ui| {
            ui.set_min_height(ui.available_height());
            let busy = self.active.is_some();
            let send = if let Some(f) = &mut self.file
                && let Some(id) = f.selected
            {
                f.edit(ui, id, busy)
            } else {
                ui.label(heading("New request"));
                ui.add_space(4.);
                editor::editor(ui, &mut self.draft, !self.started, busy, None).0
            };
            if !self.started {
                ctx.request_repaint();
            }
            self.started = true;
            if self.active.is_some() {
                if send || (!popup_open && ctx.input(|i| i.key_pressed(Key::Escape))) {
                    self.active = None;
                    self.reply = Some(Err("Cancelled".into()));
                }
            } else if send || shortcut {
                self.dispatch(&ctx)
            }
        });
        let grip = Rect::from_center_size(panel.response.rect.center_bottom(), vec2(34., 4.));

        egui::CentralPanel::default()
            .frame(style::frame(c.paper, PAD, 2))
            .show(ui, |ui| self.result(ui));
        ui.painter().rect_filled(grip, 2., c.border);
    }
}
