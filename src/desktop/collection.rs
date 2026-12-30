use super::{Job, editor::editor, style::*};
use egui::*;
use packetkite::{
    access::{Pending, SharedJar},
    document::{Document, Edits, Item},
};
use std::sync::Arc;

/// Informational only. Postman events are retained as source, never executed.
pub(super) fn script_notice(ui: &mut Ui) {
    ui.horizontal_wrapped(|ui| {
        let color = ui.visuals().warn_fg_color;
        let (icon, _) = ui.allocate_exact_size(vec2(14., 16.), Sense::hover());
        let center = icon.center();
        let stroke = Stroke::new(1.3, color);
        ui.painter().add(Shape::closed_line(vec![
            center + vec2(0., -6.5),
            center + vec2(6.5, 5.5),
            center + vec2(-6.5, 5.5),
        ], stroke));
        ui.painter().line_segment([center - vec2(0., 2.), center + vec2(0., 1.5)], stroke);
        ui.painter().circle_filled(center + vec2(0., 3.5), 0.8, color);
        ui.colored_label(color, "Postman scripts and tests won’t run.");
        let link = ui.link("Learn more");
        Popup::menu(&link).width(310.).show(|ui| {
            ui.style_mut().wrap_mode=Some(TextWrapMode::Wrap);
            ui.strong("What changes in PacketKite?");
            ui.label("PacketKite preserves Postman scripts in the file but never runs them, including scripts inherited from a folder or collection.");
            ui.label("If a script normally sets a token, header or variable, supply it yourself before sending. Postman tests won’t check the response.");
        });
    });
}

type Saved = Result<Option<(Document, Edits)>, String>;

pub(super) struct Collection {
    pub(super) pool: packetkite::transport::Pool,
    pub(super) jar: SharedJar,
    pub(super) vault: super::vault::Vault,
    pub rows: Vec<super::sidebar::Row>,
    pub doc: Arc<Document>,
    pub generation: u64,
    pub(super) edits: Edits,
    running: Option<Job<Saved>>,
    queued: Option<Edits>,
    pub structural_error: bool,
    pub reserved: bool,
    pub deferred: bool,
    pub disk: Option<packetkite::document::structure::Disk>,
    pub failure: Option<String>,
}
impl Collection {
    pub fn new(doc: Document) -> Self {
        Self::from_arc(Arc::new(doc))
    }
    pub fn from_arc(doc: Arc<Document>) -> Self {
        Self {
            pool: Default::default(),
            jar: Default::default(),
            vault: Default::default(),
            structural_error: false,
            reserved: false,
            deferred: false,
            disk: None,
            rows: super::sidebar::rows(&doc.tree),
            doc,
            generation: 0,
            edits: Edits::new(),
            running: None,
            queued: None,
            failure: None,
        }
    }
    pub fn trail(&self, id: usize) -> String {
        let mut trail = self.doc.name.clone();
        path(&self.doc.tree, id, &mut trail);
        trail.push_str("   /   ");
        trail.push_str(&self.doc.entries[id].name);
        trail
    }
    pub fn select(&mut self, id: usize) {
        self.edits
            .entry(id)
            .or_insert_with(|| self.doc.entries[id].draft.clone());
    }
    pub fn changed(&self, id: usize) -> bool {
        self.edits
            .get(&id)
            .is_some_and(|d| *d != self.doc.entries[id].draft)
    }
    pub fn count(&self) -> usize {
        self.edits.keys().filter(|&&id| self.changed(id)).count()
    }
    pub fn discard(&mut self, id: usize) {
        if self.saving() {
            return;
        }
        self.edits.insert(id, self.doc.entries[id].draft.clone());
        self.generation += 1;
        if !self.dirty() && self.disk.is_none() && !self.structural_error {
            self.failure = None;
        }
    }
    pub fn plan(&self, id: usize) -> Result<Pending, String> {
        let e = &self.doc.entries[id];
        if let Some(reason) = &e.blocked {
            return Err(reason.clone());
        }
        if e.inconsistent && !self.edits[&id].reconcile {
            return Err("Choose raw URL or components before sending".into());
        }
        let d = &self.edits[&id];
        if e.required_body
            && d.body.as_ref().is_none_or(|b| {
                b.disabled || b.text.is_empty() && b.lazy.is_none() && b.bytes.is_empty()
            })
        {
            return Err("Supply the required request body".into());
        }
        let handshake;
        let head = if let Some(c) = &d.socket {
            handshake = c.handshake(d)?;
            &handshake
        } else {
            d
        };
        Pending::capture(
            head,
            self.edits.profile.as_deref().unwrap_or(&self.doc.profile),
            &e.folder,
        )
    }
    pub fn saving(&self) -> bool {
        self.reserved || self.writing()
    }
    pub fn writing(&self) -> bool {
        self.running.is_some()
    }
    pub fn profile_dirty(&self) -> bool {
        self.edits
            .profile
            .as_deref()
            .is_some_and(|p| p != &self.doc.profile)
    }
    pub fn dirty(&self) -> bool {
        self.profile_dirty()
            || self
                .edits
                .iter()
                .any(|(&i, d)| self.doc.entries[i].draft != *d)
    }

    pub fn save(&mut self, ctx: &Context) {
        self.generation += 1;
        if self.disk.is_some() {
            return;
        }
        if self.reserved {
            self.deferred = true;
            return;
        }
        if self.saving() {
            // Coalesce explicit saves to the latest requested snapshot. Include reversions.
            self.queued = Some(self.edits.clone());
        } else if self.dirty() {
            self.start(ctx, self.edits.clone())
        } else if !self.structural_error {
            self.failure = None;
        }
    }
    fn start(&mut self, ctx: &Context, edits: Edits) {
        let doc = self.doc.clone();
        self.running = Some(Job::spawn(ctx, async move {
            tokio::task::spawn_blocking(move || {
                doc.save(&edits)
                    .map(|result| result.map(|doc| (doc, edits)))
            })
            .await
            .map_err(|e| e.to_string())?
        }));
    }
    pub fn poll(&mut self, ctx: &Context) {
        if let Some(done) = self.running.as_ref().and_then(|j| j.result.try_recv().ok()) {
            self.generation += 1;
            self.running = None;
            match done {
                Ok(next) => {
                    if let Some((doc, written)) = next {
                        // A queued Send can include the same settings snapshot. Once saved,
                        // its variable ordinals refer to the previous file revision.
                        if let Some(next) = self.queued.as_mut()
                            && next.profile == written.profile
                        {
                            next.profile = None;
                        }
                        if written.profile == self.edits.profile {
                            self.edits.profile = None;
                        }
                        for (i, d) in self.edits.iter_mut() {
                            // Refresh row metadata and escaped delimiters only for the revision we saved.
                            if written.get(i) == Some(d) {
                                d.clone_from(&doc.entries[*i].draft)
                            } else if !doc.entries[*i].inconsistent {
                                d.reconcile = false
                            }
                        }
                        self.doc = Arc::new(doc)
                    }
                    if !self.structural_error {
                        self.failure = None;
                    }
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
            if self.disk.is_none() && !self.structural_error && ui.button("Retry save").clicked() {
                self.save(ui.ctx());
            }
        } else if self.saving() {
            ui.label("Saving…");
        } else if self.dirty() {
            ui.label("Modified");
        }
    }
    pub fn edit(
        &mut self,
        ui: &mut Ui,
        id: usize,
        busy: bool,
        trail: &str,
        controls: &mut super::tls_ui::Controls,
    ) -> bool {
        let entry = &self.doc.entries[id];
        ui.horizontal(|ui| {
            let c = colors(ui);
            let name = &entry.name;
            let reserved = if entry.editable_url() { 0. } else { 165. };
            let available = (ui.available_width() - reserved).max(100.);
            let (r, response) = ui.allocate_exact_size(vec2(available, 20.), Sense::hover());
            let p = ui.painter().with_clip_rect(r);
            let name_galley = p.layout_no_wrap(
                name.clone(),
                FontId::new(14., FontFamily::Name("heading".into())),
                c.ink,
            );
            let prefix = trail.strip_suffix(name).unwrap_or("");
            let path = p.layout_no_wrap(prefix.into(), FontId::proportional(13.), c.muted);
            let shown = if path.size().x + name_galley.size().x <= available {
                path
            } else if available - name_galley.size().x >= 42. {
                p.layout_no_wrap("…  /  ".into(), FontId::proportional(13.), c.muted)
            } else {
                p.layout_no_wrap(String::new(), FontId::proportional(13.), c.muted)
            };
            let left = r.left_center();
            let w = shown.size().x;
            p.galley(left - vec2(0., shown.size().y / 2.), shown, c.muted);
            p.galley(
                left + vec2(w, -name_galley.size().y / 2.),
                name_galley,
                c.ink,
            );
            response.on_hover_text(trail);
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
        if entry.orphan {
            return false;
        }
        if entry.scripts {
            script_notice(ui);
        }

        let profile = self.edits.profile.as_deref().unwrap_or(&self.doc.profile);
        let Some(draft) = self.edits.requests.get_mut(&id) else {
            return false;
        };
        if let Some(doc) = &entry.documentation {
            ui.push_id((&self.doc.path, id, "details"), |ui| {
                ui.collapsing("Operation details", |ui| {
                    ScrollArea::vertical()
                        .id_salt("operation-options")
                        .max_height((ui.available_height() * 0.4).max(64.))
                        .show(ui, |ui| {
                            if !doc.is_empty() {
                                ui.label(doc);
                            }
                            if let Some(c) = &entry.choices {
                                ui.horizontal_wrapped(|ui| {
                                    ui.label("Server");
                                    for base in &c.servers {
                                        if ui.button(base).clicked() {
                                            c.server(draft, base);
                                            self.generation += 1;
                                        }
                                    }
                                });
                                if !c.bodies.is_empty() {
                                    ui.horizontal_wrapped(|ui| {
                                        ui.label("Replace body and Content-Type");
                                        for (i, (media, name, text)) in c.bodies.iter().enumerate()
                                        {
                                            if ui
                                                .button(format!("{media} · {name}"))
                                                .on_hover_text(
                                                    text.chars().take(512).collect::<String>(),
                                                )
                                                .clicked()
                                            {
                                                c.body(draft, i);
                                                self.generation += 1;
                                            }
                                        }
                                    });
                                }
                                if !c.security.is_empty() {
                                    ui.horizontal_wrapped(|ui| {
                                        ui.label("Authentication");
                                        for (name, auth) in &c.security {
                                            if ui
                                                .button(format!("{name} · {}", auth.label()))
                                                .clicked()
                                            {
                                                draft.auth = Some(Box::new(auth.clone()));
                                                self.generation += 1;
                                            }
                                        }
                                    });
                                }
                            }
                        });
                })
            });
        }
        if entry.inconsistent && !draft.reconcile {
            ui.horizontal_wrapped(|ui| {
                ui.colored_label(ui.visuals().warn_fg_color, "URL components disagree.");
                if ui.button("Use raw URL").clicked() {
                    draft.parse_url();
                    draft.reconcile = true;
                    self.generation += 1;
                }
                if let Some(assembled) = &entry.assembled
                    && ui
                        .button("Use components")
                        .on_hover_text(assembled)
                        .clicked()
                {
                    draft.url = assembled.clone();
                    draft.params.clone_from(&entry.draft.params);
                    draft.reconcile = true;
                    self.generation += 1;
                }
            });
        }
        let (send, save, changed) = ui
            .push_id((&self.doc.path, id), |ui| {
                controls.owner.clone_from(&self.doc.path);
                controls.vault = Some(self.vault.clone());
                editor(ui, draft, false, busy, Some(entry), Some(profile), controls)
            })
            .inner;
        if changed {
            self.generation += 1;
        }
        if save
            || (!ui.ctx().memory(|m| m.top_modal_layer().is_some())
                && ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::S)))
        {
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
#[cfg(test)]
mod tests {
    use super::*;
    use crate::desktop::Tab;
    use std::fs;
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpListener,
        time::{Duration, sleep, timeout},
    };

    #[test]
    fn local_and_inherited_scripts_are_advisory_and_preserved() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("mixed.json");
        let mut source: serde_json::Value =
            serde_json::from_str(include_str!("../../fixtures/postman/mixed.json")).unwrap();
        let event = serde_json::json!([{"listen":"prerequest","script":{"exec":["throw new Error('never run')"]}}]);
        source["item"][0]["event"] = event.clone();
        fs::write(&path, source.to_string()).unwrap();
        let mut file = Collection::new(Document::open(&path).unwrap());
        assert!(file.doc.entries[0].scripts);
        assert!(!file.doc.entries[1].scripts);
        file.select(0);
        assert!(matches!(file.plan(0),Err(e) if e.contains("{{host}}")));
        file.edits.get_mut(&0).unwrap().url = "http://127.0.0.1:18080/login".into();
        file.plan(0).unwrap();
        source["event"] = event.clone();
        fs::write(&path, source.to_string()).unwrap();
        let mut file = Collection::new(Document::open(&path).unwrap());
        assert!(file.doc.entries[1].scripts);
        file.select(1);
        file.edits.get_mut(&1).unwrap().url = "ws://127.0.0.1:18080/events".into();
        file.plan(1).unwrap();
        file.doc.save(&file.edits).unwrap().unwrap();
        let saved: serde_json::Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
        assert_eq!(saved["event"], event);
        assert_eq!(saved["item"][0]["event"], event);
    }

    #[tokio::test]
    async fn queued_save_keeps_metadata_after_variable_deletion() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("copy.json");
        let mut source: serde_json::Value =
            serde_json::from_str(include_str!("../../fixtures/postman/roundtrip.json")).unwrap();
        source["variable"] = serde_json::json!([{"key":"delete","value":"1"},{"key":"keep","value":"2","opaque":77}]);
        fs::write(&path, source.to_string()).unwrap();
        let ctx = Context::default();
        let mut file = Collection::new(Document::open(&path).unwrap());
        file.select(0);
        let mut p = file.doc.profile.clone();
        p.variables.remove(0);
        p.variables.push(packetkite::document::profile::Variable {
            name: "private".into(),
            ask: true,
            ..Default::default()
        });
        file.edits.get_mut(&0).unwrap().headers[0].value = "{{private}}".into();
        file.edits.profile = Some(Box::new(p));
        let answers =
            packetkite::access::Answers::from([("private".into(), "queued-canary-6342".into())]);
        let _plan = file
            .plan(0)
            .unwrap()
            .prepare()
            .unwrap()
            .finish(&answers, None)
            .unwrap();
        file.save(&ctx);
        file.edits.get_mut(&0).unwrap().headers[0].value = "queued".into();
        file.save(&ctx);
        timeout(Duration::from_secs(3), async {
            while file.saving() {
                sleep(Duration::from_millis(3)).await;
                file.poll(&ctx);
            }
        })
        .await
        .unwrap();
        assert!(file.failure.is_none() && !file.dirty());
        let saved: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        file.edits.get_mut(&0).unwrap().headers[0].value = "{{private}}".into();
        let _plan = file
            .plan(0)
            .unwrap()
            .prepare()
            .unwrap()
            .finish(&answers, None)
            .unwrap();
        fs::write(&path, "external").unwrap();
        file.save(&ctx);
        timeout(Duration::from_secs(3), async {
            while file.saving() {
                sleep(Duration::from_millis(3)).await;
                file.poll(&ctx);
            }
        })
        .await
        .unwrap();
        assert!(file.failure.is_some());
        assert!(!saved.to_string().contains("queued-canary-6342"));
        assert!(
            !file
                .failure
                .as_ref()
                .unwrap()
                .contains("queued-canary-6342")
        );
        for f in fs::read_dir(temp.path()).unwrap() {
            assert!(
                !fs::read_to_string(f.unwrap().path())
                    .unwrap()
                    .contains("queued-canary-6342")
            );
        }
        assert_eq!(saved["variable"][0], source["variable"][1]);
        assert_eq!(file.doc.entries[0].draft.headers[0].value, "queued");
    }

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
        file.select(0);
        file.edits.get_mut(&0).unwrap().headers[0].value = "walter-02".into();
        let (release, gate) = tokio::sync::oneshot::channel();
        file.running = Some(Job::spawn(&ctx, async move {
            gate.await.unwrap();
            Ok(None)
        }));
        fs::write(&path, "external").unwrap();
        let mut desktop = Tab::default();
        desktop.dispatch(&ctx, Some((&mut file, 0)));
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
        let file = &mut file;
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
