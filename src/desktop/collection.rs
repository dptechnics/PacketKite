use super::{Job, editor::editor, style::*};
use eframe::egui::*;
use packetkite::{
    document::{Document, Edits, Item},
    request::Plan,
};
use std::sync::Arc;

pub(super) struct Collection {
    doc: Arc<Document>,
    pub selected: Option<usize>,
    pub(super) edits: Edits,
    running: Option<Job<Result<Option<Document>, String>>>,
    queued: Option<Edits>,
    failure: Option<String>,
    skip_scripts: bool,
    trail: String,
}
impl Collection {
    pub fn new(doc: Document) -> Self {
        Self {
            doc: Arc::new(doc),
            selected: None,
            edits: Edits::new(),
            running: None,
            queued: None,
            failure: None,
            skip_scripts: false,
            trail: String::new(),
        }
    }
    pub fn select(&mut self, id: Option<usize>) {
        self.selected = id;
        self.skip_scripts = false;
        if let Some(i) = id {
            self.trail = self.doc.name.clone();
            path(&self.doc.tree, i, &mut self.trail);
            self.trail.push_str("   ›   ");
            self.trail.push_str(&self.doc.entries[i].name);
            self.edits
                .entry(i)
                .or_insert_with(|| self.doc.entries[i].draft.clone());
        }
    }
    pub fn plan(&self) -> Result<Plan, String> {
        let id = self.selected.ok_or("Select a request")?;
        let e = &self.doc.entries[id];
        if let Some(reason) = &e.blocked {
            return Err(reason.clone());
        }
        if e.scripts && !self.skip_scripts {
            return Err("Confirm sending without scripts first".into());
        }
        self.edits[&id].plan()
    }
    pub fn saving(&self) -> bool {
        self.running.is_some()
    }
    fn dirty(&self) -> bool {
        self.edits
            .iter()
            .any(|(&i, d)| self.doc.entries[i].draft != *d)
    }
    pub fn pending(&self) -> bool {
        self.saving() || self.dirty()
    }
    pub fn save(&mut self, ctx: &Context) {
        if self.saving() {
            // Coalesce explicit saves to the latest requested snapshot. Include reversions.
            self.queued = Some(self.edits.clone());
        } else if self.dirty() {
            self.start(ctx, self.edits.clone())
        } else {
            self.failure = None;
        }
    }
    fn start(&mut self, ctx: &Context, edits: Edits) {
        let doc = self.doc.clone();
        self.running = Some(Job::spawn(ctx, async move {
            tokio::task::spawn_blocking(move || doc.save(&edits))
                .await
                .map_err(|e| e.to_string())?
        }));
    }
    pub fn poll(&mut self, ctx: &Context) {
        if let Some(done) = self.running.as_ref().and_then(|j| j.result.try_recv().ok()) {
            self.running = None;
            match done {
                Ok(next) => {
                    if let Some(doc) = next {
                        self.doc = Arc::new(doc)
                    }
                    self.failure = None;
                }
                Err(e) => self.failure = Some(e),
            }
            if let Some(next) = self.queued.take() {
                self.start(ctx, next)
            }
        }
    }
    pub fn status(&mut self, ui: &mut Ui) {
        if let Some(error) = &self.failure {
            warning(
                ui,
                if error.contains("changed on disk") {
                    "Not saved · File changed on disk"
                } else {
                    "Not saved"
                },
            )
            .on_hover_text(format!("{}\n{error}", self.doc.path.display()));
            if ui.button("Retry save").clicked() {
                self.save(ui.ctx());
            }
        } else if self.saving() {
            ui.label("Saving…");
        } else if self.dirty() {
            ui.label("Modified");
        }
    }
    pub fn sidebar(&mut self, ui: &mut Ui, available: bool) -> bool {
        ui.set_min_width(ui.available_width());
        ui.label(heading("  Collection"));
        ui.add_space(8.);
        ui.add(Label::new(heading(format!("  {}", self.doc.name))).truncate())
            .on_hover_text(self.doc.path.display().to_string());
        if let Some(error) = &self.failure {
            ui.horizontal(|ui| {
                warning(ui, "Not saved").on_hover_text(error);
            });
        } else if self.dirty() {
            ui.weak("Modified");
        }
        ui.add_space(4.);
        let mut clicked = None;
        ScrollArea::vertical().show(ui, |ui| {
            ui.add_enabled_ui(available, |ui| {
                tree(ui, &self.doc.tree, self, &mut clicked, 0)
            });
        });
        if clicked.is_some() {
            self.select(clicked);
            true
        } else {
            false
        }
    }
    pub fn edit(&mut self, ui: &mut Ui, id: usize, busy: bool) -> bool {
        let entry = &self.doc.entries[id];
        ui.horizontal(|ui| {
            let c = colors(ui);
            let name = &entry.name;
            let reserved = if entry.editable_url() { 0. } else { 165. };
            let available = (ui.available_width() - reserved).max(100.);
            let (r, response) = ui.allocate_exact_size(vec2(available, 20.), Sense::hover());
            let p = ui.painter().with_clip_rect(r);
            let prefix = self.trail.strip_suffix(name).unwrap_or("");
            let w = p
                .text(
                    r.left_center(),
                    Align2::LEFT_CENTER,
                    prefix,
                    FontId::proportional(13.),
                    c.muted,
                )
                .width();
            p.text(
                r.left_center() + vec2(w, 0.),
                Align2::LEFT_CENTER,
                name,
                FontId::new(14., FontFamily::Name("heading".into())),
                c.ink,
            );
            response.on_hover_text(&self.trail);
            if !entry.editable_url() {
                ui.colored_label(c.muted, "Structured URL · read-only")
                    .on_hover_text(
                        "Editing only the raw URL would leave its components out of sync.",
                    );
            }
        });
        ui.add_space(4.);
        if let Some(e) = &entry.blocked {
            ui.colored_label(ui.visuals().warn_fg_color, e);
        }
        if entry.scripts {
            ui.checkbox(
                &mut self.skip_scripts,
                "Send without scripts or tests (preserved, never executed)",
            );
        }

        let Some(draft) = self.edits.get_mut(&id) else {
            return false;
        };
        let (send, save) = ui
            .push_id((&self.doc.path, id), |ui| {
                editor(ui, draft, false, busy, Some(entry))
            })
            .inner;
        if save || ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::S)) {
            self.save(ui.ctx());
        }
        send
    }
}
fn path(items: &[Item], target: usize, trail: &mut String) -> bool {
    for item in items {
        if let Item::Request(id) = item
            && *id == target
        {
            return true;
        }
        if let Item::Folder(name, children) = item {
            let mark = trail.len();
            trail.push_str("   ›   ");
            trail.push_str(name);
            if path(children, target, trail) {
                return true;
            }
            trail.truncate(mark);
        }
    }
    false
}
fn tree(ui: &mut Ui, items: &[Item], file: &Collection, clicked: &mut Option<usize>, depth: usize) {
    let c = colors(ui);
    ui.spacing_mut().item_spacing.y = 0.;
    for (index, item) in items.iter().enumerate() {
        ui.push_id(index, |ui| {
            let (rect, response) =
                ui.allocate_exact_size(vec2(ui.available_width(), 32.), Sense::click());
            let indent = (depth as f32 * 16.).min((rect.width() - 144.).max(0.));
            let x = rect.left() + 8. + indent;
            let center = rect.center().y;
            let selected = matches!(item,Item::Request(id) if file.selected==Some(*id));
            if selected || response.hovered() || response.has_focus() {
                ui.painter()
                    .rect_filled(rect, 5., if selected { c.selected } else { c.line });
            }
            if response.has_focus() {
                ui.painter()
                    .rect_stroke(rect, 5., Stroke::new(1., c.accent), StrokeKind::Inside);
            }
            let label = |offset: f32, name: &str| {
                let p = pos2(x + offset, center);
                let paint = ui.painter().with_clip_rect(rect.shrink(2.));
                paint.text(
                    p,
                    Align2::LEFT_CENTER,
                    name,
                    FontId::proportional(14.),
                    if selected { c.accent } else { c.ink },
                );
            };
            match item {
                Item::Folder(name, children) => {
                    let id = ui.scope_id().with(&file.doc.path);
                    let mut open = ui.data(|d| d.get_temp::<bool>(id)).unwrap_or(true);
                    if response.clicked() {
                        open = !open;
                        ui.data_mut(|d| d.insert_temp(id, open));
                    }
                    let a = pos2(x + 5., center);
                    let d = if open { vec2(4., 0.) } else { vec2(0., 4.) };
                    let b = if open { vec2(0., 2.) } else { vec2(2., 0.) };
                    ui.painter().add(Shape::line(
                        vec![a - d - b, a + b, a + d - b],
                        Stroke::new(1., c.muted),
                    ));
                    folder(ui.painter(), pos2(x + 25., center), c.muted);
                    label(40., name);
                    response.on_hover_text(name);
                    if open {
                        tree(ui, children, file, clicked, depth + 1)
                    }
                }
                Item::Request(id) => {
                    let e = &file.doc.entries[*id];
                    let draft = file.edits.get(id).unwrap_or(&e.draft);
                    let method = &draft.method;
                    let color = match method.as_str() {
                        "POST" | "PATCH" => ui.visuals().warn_fg_color,
                        "DELETE" => ui.visuals().error_fg_color,
                        "PUT" => {
                            if ui.visuals().dark_mode {
                                Color32::LIGHT_BLUE
                            } else {
                                Color32::from_rgb(28, 92, 198)
                            }
                        }
                        _ => c.accent,
                    };
                    ui.painter().with_clip_rect(rect.with_max_x(x + 54.)).text(
                        pos2(x, center),
                        Align2::LEFT_CENTER,
                        method,
                        FontId::new(12., FontFamily::Name("heading".into())),
                        color,
                    );
                    label(56., &e.name);
                    if *draft != e.draft {
                        ui.painter().circle_filled(
                            rect.right_center() - vec2(6., 0.),
                            3.,
                            c.accent,
                        );
                    }
                    if response.clicked() {
                        *clicked = Some(*id);
                    }
                    response.on_hover_ui(|ui| {
                        ui.label(format!("{method}  {}", e.name));
                        ui.label(&draft.url);
                    });
                }
            }
        });
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::desktop::Desktop;
    use std::fs;
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpListener,
        time::{Duration, sleep, timeout},
    };

    #[tokio::test]
    async fn send_during_stalled_write_conflict_then_retry_only_saves() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port().to_string();
        let input = include_str!("../../fixtures/postman/roundtrip.json").replace("18080", &port);
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("copy.json");
        fs::write(&path, &input).unwrap();
        let ctx = Context::default();
        let mut file = Collection::new(Document::open(&path).unwrap());
        file.select(Some(0));
        file.edits.get_mut(&0).unwrap().headers[0].value = "walter-02".into();
        let (release, gate) = tokio::sync::oneshot::channel();
        file.running = Some(Job::spawn(&ctx, async move {
            gate.await.unwrap();
            Ok(None)
        }));
        fs::write(&path, "external").unwrap();
        let mut desktop = Desktop {
            file: Some(file),
            ..Desktop::default()
        };
        desktop.dispatch(&ctx);
        let (mut socket, _) = timeout(Duration::from_secs(3), listener.accept())
            .await
            .unwrap()
            .unwrap();
        let mut data = [0; 2048];
        let n = socket.read(&mut data).await.unwrap();
        let request = String::from_utf8_lossy(&data[..n]).to_lowercase();
        assert!(request.contains("x-device: walter-02"));
        assert!(!request.contains("x-disabled"));
        assert!(request.contains("/devices?tag=a&tag=b"));
        socket
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n")
            .await
            .unwrap();
        let job = desktop.active.take().unwrap();
        timeout(Duration::from_secs(2), async {
            while !job.task.is_finished() {
                sleep(Duration::from_millis(2)).await
            }
        })
        .await
        .unwrap();
        assert_eq!(job.result.try_recv().unwrap().unwrap().status, 200);
        let file = desktop.file.as_mut().unwrap();
        assert!(file.saving());
        release.send(()).unwrap();
        async fn drain(file: &mut Collection, ctx: &Context) {
            timeout(Duration::from_secs(3), async {
                while file.saving() {
                    sleep(Duration::from_millis(3)).await;
                    file.poll(ctx);
                }
            })
            .await
            .unwrap();
        }
        drain(file, &ctx).await;
        assert!(file.failure.is_some() && file.dirty());
        assert_eq!(fs::read_to_string(&path).unwrap(), "external");
        fs::write(&path, &input).unwrap();
        file.save(&ctx);
        file.edits.get_mut(&0).unwrap().headers[0].value = "later".into();
        drain(file, &ctx).await;
        assert!(file.failure.is_none() && file.dirty());
        assert_eq!(
            fs::read_to_string(path).unwrap(),
            include_str!("../../fixtures/postman/expected-after-edit.json").replace("18080", &port)
        );
        assert!(
            timeout(Duration::from_millis(100), listener.accept())
                .await
                .is_err()
        );
    }
}
