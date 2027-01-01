//! Request tabs own only view state. Document edits are always read from Store.
use super::*;
use egui::Key as Shortcut;

pub(super) struct Prompt {
    index: usize,
    revision: u64,
    other: bool,
    waiting: bool,
}
impl Tab {
    fn modified(&self, s: &Store) -> bool {
        if let Some(p) = &self.settings {
            return s.docs.get(p).is_some_and(Collection::profile_dirty);
        }
        match &self.key {
            Some((p, i)) => s.docs.get(p).is_some_and(|f| f.changed(*i)),
            None => self.draft != Draft::default(),
        }
    }
    fn generation(&self, s: &Store) -> u64 {
        self.key
            .as_ref()
            .and_then(|(p, _)| s.docs.get(p))
            .map_or(0, |f| f.generation)
    }
}
impl Desktop {
    pub(super) fn select(&mut self, path: &Path, id: usize, store: &mut Store, ctx: &Context) {
        let key = (path.to_path_buf(), id);
        if let Some(i) = self.tabs.iter().position(|t| t.key.as_ref() == Some(&key)) {
            self.current = i;
            return;
        }
        let Some(f) = store.docs.get_mut(path) else {
            return;
        };
        f.select(id);
        self.tabs.push(Tab {
            key: Some(key),
            trail: f.trail(id),
            ..Tab::temporary()
        });
        self.current = self.tabs.len() - 1;
        self.bind(ctx, store);
        store.wake();
    }
    pub(super) fn remove_tab_view(&mut self, i: usize) {
        self.tabs.remove(i);
        if self.tabs.is_empty() {
            self.tabs.push(Tab::temporary());
        }
        if i < self.current || self.current >= self.tabs.len() {
            self.current = self.current.saturating_sub(1);
        }
    }
    fn remove_tab(&mut self, i: usize, store: &mut Store, ctx: &Context) {
        self.remove_tab_view(i);
        self.bind(ctx, store);
        store.collect();
        store.wake();
    }
    pub(super) fn request_close(&mut self, index: usize, store: &mut Store, ctx: &Context) {
        let tab = &self.tabs[index];
        if store.frozen(tab.id, tab.key.as_ref()) {
            return;
        }
        let saving = tab
            .settings
            .as_ref()
            .or_else(|| tab.key.as_ref().map(|(p, _)| p))
            .is_some_and(|p| store.docs.get(p).is_some_and(Collection::saving));
        if !tab.modified(store) && !saving {
            self.remove_tab(index, store, ctx);
            return;
        }
        let other = tab.key.as_ref().is_some_and(|k| store.other(self.id, k));
        self.prompt = Some(Prompt {
            index,
            revision: tab.generation(store),
            other,
            waiting: false,
        });
        ctx.request_repaint();
    }
    pub(super) fn tab_bar(&mut self, ui: &mut Ui, s: &mut Store) {
        let ctx = ui.ctx().clone();
        let c = colors(ui);
        let mut close = None;
        let mut add = false;
        if self.prompt.is_none() && !self.organize.modal() && !Popup::is_any_open(&ctx) {
            if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Shortcut::W)) {
                close = Some(self.current)
            }
            if ctx.input_mut(|i| i.consume_key(Modifiers::CTRL, Shortcut::Tab)) {
                self.current = (self.current + 1) % self.tabs.len();
                ctx.request_repaint()
            }
            add = ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Shortcut::N));
        }
        let active = self.tabs[self.current].id;
        let selection = ui.scope_id().with(("active-tab", self.id));
        let reveal = ui.data_mut(|data| {
            let changed = data.get_temp::<u64>(selection) != Some(active);
            if changed {
                data.insert_temp(selection, active);
            }
            changed
        });
        Panel::top("tabs")
            .frame(style::frame(c.chrome, 6, 2))
            .exact_size(36.)
            .show(ui, |ui| {
                ui.horizontal_centered(|ui| {
                    let width = (ui.available_width() - 42.).max(60.);
                    ScrollArea::horizontal()
                        .max_width(width)
                        .auto_shrink([true, true])
                        .show(ui, |ui| {
                            ui.horizontal_centered(|ui| {
                                ui.spacing_mut().item_spacing.x = 2.;
                                for (i, t) in self.tabs.iter().enumerate() {
                                    let (method, name): (&str, &str) = if let Some(path) =
                                        &t.settings
                                    {
                                        ("", s.docs.get(path).map_or("Settings", |f| &f.doc.name))
                                    } else if let Some(l) = &t.pending {
                                        (&l.method, &l.name)
                                    } else if let Some((p, id)) = &t.key {
                                        let file = &s.docs[p];
                                        (
                                            &file.edits[id].method,
                                            file.doc.entries[*id].name.as_str(),
                                        )
                                    } else {
                                        (&t.draft.method, "New request")
                                    };
                                    let selected = self.current == i;
                                    let (r, response) =
                                        ui.allocate_exact_size(vec2(174., 30.), Sense::click());
                                    let p =
                                        ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
                                    if selected || response.hovered() {
                                        p.rect_filled(r, 5., c.paper);
                                    }
                                    if selected {
                                        p.hline(
                                            r.x_range(),
                                            r.bottom() - 1.,
                                            Stroke::new(2., c.accent),
                                        );
                                    }
                                    let left = r.left_center();
                                    if t.settings.is_some() {
                                        let center = left + vec2(14., 0.);
                                        let stroke = Stroke::new(1.3, c.muted);
                                        p.circle_stroke(center, 5., stroke);
                                        p.circle_stroke(center, 1.8, stroke);
                                        for i in 0..8 {
                                            let v = Vec2::angled(
                                                i as f32 * std::f32::consts::FRAC_PI_4,
                                            );
                                            p.line_segment(
                                                [center + v * 5., center + v * 7.],
                                                stroke,
                                            );
                                        }
                                    }
                                    p.with_clip_rect(r.with_max_x(r.left() + 45.)).text(
                                        left + vec2(7., 0.),
                                        Align2::LEFT_CENTER,
                                        method,
                                        FontId::proportional(11.),
                                        c.accent,
                                    );
                                    p.with_clip_rect(
                                        r.shrink2(vec2(1., 0.)).with_max_x(r.right() - 34.),
                                    )
                                    .text(
                                        left + vec2(
                                            if t.settings.is_some() { 26. } else { 47. },
                                            0.,
                                        ),
                                        Align2::LEFT_CENTER,
                                        name,
                                        FontId::proportional(13.),
                                        c.ink,
                                    );
                                    if t.modified(s) {
                                        p.circle_filled(
                                            r.right_center() - vec2(30., 0.),
                                            3.,
                                            c.accent,
                                        );
                                    }
                                    let x = Rect::from_center_size(
                                        r.right_center() - vec2(13., 0.),
                                        vec2(22., 26.),
                                    );
                                    let cross = ui.interact(
                                        x,
                                        ui.scope_id().with(("close", t.id)),
                                        Sense::click(),
                                    );
                                    p.text(
                                        x.center(),
                                        Align2::CENTER_CENTER,
                                        "×",
                                        FontId::proportional(18.),
                                        if cross.hovered() { c.ink } else { c.muted },
                                    );
                                    if cross.on_hover_text("Close tab").clicked()
                                        || response.middle_clicked()
                                    {
                                        close = Some(i)
                                    } else if response.clicked() {
                                        self.current = i;
                                    }
                                    if reveal && selected {
                                        response.scroll_to_me(None)
                                    }
                                    response.on_hover_text(if t.trail.is_empty() {
                                        name
                                    } else {
                                        &t.trail
                                    });
                                }
                            });
                        });
                    add |= ui
                        .button(heading("+"))
                        .on_hover_text("New temporary request")
                        .clicked();
                });
            });
        if self.prompt.is_none() {
            if add {
                self.tabs.push(Tab::temporary());
                self.current = self.tabs.len() - 1;
                ctx.request_repaint();
            }
            if let Some(i) = close {
                self.request_close(i, s, &ctx)
            }
        }
    }
    pub(super) fn confirm(&mut self, ctx: &Context, s: &mut Store) {
        if self.quit && self.prompt.is_none() && !s.working() && !self.organize.modal() {
            let dirty = self.tabs.iter().position(|t| {
                (t.key.is_some() || t.settings.is_some())
                    && (t.modified(s)
                        || t.settings
                            .as_ref()
                            .or_else(|| t.key.as_ref().map(|(p, _)| p))
                            .is_some_and(|p| s.docs.get(p).is_some_and(Collection::saving)))
            });
            if let Some(i) = dirty {
                self.request_close(i, s, ctx)
            } else {
                self.save_session(s, ctx);
            }
        }
        let Some(mut prompt) = self.prompt.take() else {
            return;
        };
        let index = prompt.index;
        let t = &self.tabs[index];
        let key = t.key.clone();
        let settings = t.settings.clone();
        let file = key
            .as_ref()
            .map(|(p, _)| &s.docs[p])
            .or_else(|| settings.as_ref().and_then(|p| s.docs.get(p)));
        let saving = file.is_some_and(Collection::saving);
        if !saving
            && !t.modified(s)
            && !(prompt.waiting && file.is_some_and(|f| f.failure.is_some()))
        {
            if !self.quit {
                self.remove_tab(index, s, ctx);
            }
            ctx.request_repaint();
            return;
        }
        if prompt.waiting {
            if saving {
                self.prompt = Some(prompt);
                return;
            }
            self.quit = false;
            self.current = index;
            ctx.request_repaint();
            return;
        }
        let other = key.as_ref().is_some_and(|k| s.other(self.id, k));
        let revision = file.map_or(0, |f| f.generation);
        let stale = prompt.revision != revision || other != prompt.other;
        if stale {
            prompt.revision = revision;
            prompt.other = other;
            ctx.request_repaint();
        }
        let mut cancel = ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Shortcut::Escape));
        let mut save = false;
        let mut discard = false;
        Modal::new(Id::unique("confirm-close")).show(ctx, |ui| {
            ui.set_width(455.);
            if settings.is_some(){ui.heading("Save collection settings?");ui.label("Save includes all pending edits. Discard resets shared settings in every window.");}else if let Some((path, id)) = &key {
                let f = &s.docs[path];
                let name = &f.doc.entries[*id].name;
                let duplicate = f.doc.entries.iter().enumerate().any(|(i,e)| i!=*id && e.name==*name);
                let title = if duplicate { &t.trail } else { name };
                ui.heading(format!("Close “{title}” with unsaved changes?"));
                ui.add_space(8.);
                let n = f.count().saturating_sub(usize::from(f.changed(*id)));
                let count = match n {
                    0 => String::new(),
                    1 => ", including edits to 1 other request".into(),
                    _ => format!(", including edits to {n} other requests"),
                };
                let filename = path.file_name().unwrap_or_default().to_string_lossy();
                ui.label(format!("Save Collection saves all changes in {filename}{count}."))
                    .on_hover_text(path.display().to_string());
                ui.label(format!("Discard Request Changes restores only “{name}” to its last saved version. Your other edits stay unsaved."));
                if other {
                    ui.colored_label(ui.visuals().warn_fg_color,format!("“{name}” is open in another window. Discarding also restores the saved version there."));
                }
                if saving {
                    ui.label("Waiting for the current save…");
                }
            } else {
                ui.heading("Close this temporary request?");
                ui.label("Discarding permanently removes this unsaved draft.");
            }
            ui.add_space(12.);
            ui.horizontal_wrapped(|ui| {
                ui.add_enabled_ui(!saving && !stale, |ui| {
                    if key.is_some()||settings.is_some() {
                        let label = heading("Save Collection").color(Color32::WHITE);
                        save = ui.add(Button::new(label).fill(style::TEAL)).clicked();
                    }else{save=ui.button("Save Request").clicked();}
                    discard = ui.button(if settings.is_some(){"Discard Settings"}else if key.is_some() { "Discard Request Changes" } else { "Discard Request" }).clicked();
                });
                cancel |= ui.button("Cancel").clicked();
            });
        });
        if cancel {
            self.quit = false;
            return;
        }
        if discard {
            if let Some(p) = &settings
                && let Some(f) = s.docs.get_mut(p)
            {
                f.edits.profile = None;
                f.generation += 1;
                s.wake()
            }
            if let Some((p, id)) = key
                && let Some(f) = s.docs.get_mut(&p)
            {
                f.discard(id)
            }
            if !self.quit {
                self.remove_tab(index, s, ctx);
            }
            ctx.request_repaint();
            return;
        }
        if save && key.is_none() && settings.is_none() {
            self.first_save(index, true, s);
            ctx.request_repaint();
            return;
        }
        if save
            && let Some(p) = settings.or_else(|| key.map(|k| k.0))
            && let Some(f) = s.docs.get_mut(&p)
        {
            f.save(ctx);
            prompt.waiting = true;
            s.wake();
        }
        self.prompt = Some(prompt);
    }
}
