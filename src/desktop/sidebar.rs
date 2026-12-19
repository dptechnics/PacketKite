use super::*;
use packetkite::document::Item;
use style::{folder, frame, warning};

pub(super) struct Row {
    depth: usize,
    kind: Kind,
}
enum Kind {
    Folder(String),
    Request(usize),
}
pub(super) fn rows(items: &[Item]) -> Vec<Row> {
    fn walk(rows: &mut Vec<Row>, items: &[Item], depth: usize) {
        for item in items {
            match item {
                Item::Request(id) => rows.push(Row {
                    depth,
                    kind: Kind::Request(*id),
                }),
                Item::Folder(name, children) => {
                    rows.push(Row {
                        depth,
                        kind: Kind::Folder(name.clone()),
                    });
                    walk(rows, children, depth + 1);
                }
            }
        }
    }
    let mut list = Vec::new();
    walk(&mut list, items, 0);
    list
}

enum Action {
    Expand(Reference),
    Add(Reference),
    Remove(PathBuf),
    Move(PathBuf, PathBuf),
    Locate(PathBuf),
    Retry(PathBuf),
    Request(PathBuf, usize),
}
impl Desktop {
    fn pick(&mut self, ctx: &Context, dir: bool) {
        if self.opening.is_some() {
            return;
        }
        self.opening = Some(Job::spawn(ctx, async move {
            let picker = rfd::AsyncFileDialog::new();
            let choice = if dir {
                picker.pick_folder().await
            } else {
                picker
                    .add_filter("Postman or OpenAPI", &["json", "yaml", "yml"])
                    .pick_file()
                    .await
            };
            let Some(handle) = choice else {
                return Ok(None);
            };
            tokio::task::spawn_blocking(move || Command::path(handle.path()).map(Some))
                .await
                .map_err(|e| e.to_string())?
        }))
    }
    pub(super) fn toolbar(&mut self, ui: &mut Ui, s: &mut Store) {
        let ctx = ui.ctx().clone();
        let c = colors(ui);
        Panel::top("bar")
            .frame(frame(c.chrome, 10, 0))
            .exact_size(38.)
            .show(ui, |ui| {
                ui.horizontal_centered(|ui| {
                    if ui
                        .button(if self.hidden {
                            "Show sidebar"
                        } else {
                            "Hide sidebar"
                        })
                        .clicked()
                    {
                        self.hidden = !self.hidden;
                    }
                    if ui
                        .add_enabled(
                            self.opening.is_none(),
                            Button::new("Open collection…").frame(false),
                        )
                        .clicked()
                        || (self.prompt.is_none()
                            && ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::O)))
                    {
                        self.pick(&ctx, false)
                    }
                    if ui
                        .add_enabled(
                            self.opening.is_none(),
                            Button::new("Open directory…").frame(false),
                        )
                        .clicked()
                    {
                        self.pick(&ctx, true)
                    }
                    if ui.button("New window").clicked() {
                        self.launch = Some(Command::New);
                    }
                    if let Some((path, _)) = &self.tabs[self.current].key
                        && let Some(f) = s.docs.get_mut(path)
                    {
                        let before = f.generation;
                        f.status(ui);
                        if before != f.generation {
                            s.wake()
                        }
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.add(Button::new("About").frame(false)).clicked() {
                            self.about = true
                        }
                        s.appearance.button(ui);
                    });
                });
            });
        if self.about {
            egui::Window::new("About PacketKite").open(&mut self.about).show(&ctx,|ui|{
                ui.label("PacketKite 0.1.0 · © 2026 DPTechnics\nGPL-3.0-only · No warranty. Redistribution permitted under GPLv3.");
                ScrollArea::vertical().max_height(280.).show(ui,|ui|{ui.label(include_str!("../../LICENSE"));});
            });
        }
    }
    pub(super) fn sidebar(&mut self, ui: &mut Ui, s: &mut Store) {
        let c = colors(ui);
        let ctx = ui.ctx().clone();
        let mut action = None;
        Panel::left("tree")
            .frame(frame(c.chrome, 8, 6))
            .default_size(254.)
            .size_range(190.0..=(ui.available_width() - 570.).clamp(190., 390.))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut self.local_active, false, heading("Global"));
                    if let Some(dir) = &self.directory {
                        ui.selectable_value(&mut self.local_active, true, "Local Directory")
                            .on_hover_text(dir.display().to_string());
                    }
                });
                ui.separator();
                if self.local_active {
                    if let Some(dir) = &self.directory {
                        ui.add(
                            Label::new(heading(
                                dir.file_name().unwrap_or_default().to_string_lossy(),
                            ))
                            .truncate(),
                        )
                        .on_hover_text(dir.display().to_string());
                    }
                    if self.scan.is_some() {
                        ui.spinner();
                    }
                }
                let entries = if self.local_active {
                    &self.local
                } else {
                    &s.global
                };
                if entries.is_empty() && self.scan.is_none() {
                    if self.local_active {
                        ui.weak("No recognized API documents.");
                    } else {
                        ui.weak("Open a collection to keep it here.");
                    }
                }
                ScrollArea::vertical()
                    .id_salt(("files", self.local_active))
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        for entry in entries {
                            let path = &entry.path;
                            ui.push_id(path, |ui| {
                                let open = self.expanded.contains(path);
                                let file = s.docs.get(path);
                                let (r, response) = ui.allocate_exact_size(
                                    vec2(ui.available_width(), 30.),
                                    if self.local_active {
                                        Sense::click()
                                    } else {
                                        Sense::click_and_drag()
                                    },
                                );
                                let p = ui.painter();
                                if response.hovered() || response.dragged() {
                                    p.rect_filled(r, 5., c.line);
                                }
                                let color = if entry.missing { c.muted } else { c.ink };
                                let mark = if entry.missing {
                                    "!"
                                } else if entry.openapi {
                                    "API"
                                } else if open {
                                    "−"
                                } else {
                                    "+"
                                };
                                p.text(
                                    r.left_center() + vec2(14., 0.),
                                    Align2::CENTER_CENTER,
                                    mark,
                                    FontId::proportional(13.),
                                    if entry.missing { c.muted } else { c.accent },
                                );
                                let label =
                                    r.with_min_x(r.left() + 31.).with_max_x(r.right() - 34.);
                                p.with_clip_rect(label.intersect(ui.clip_rect())).text(
                                    label.left_center(),
                                    Align2::LEFT_CENTER,
                                    &entry.name,
                                    FontId::new(14., FontFamily::Name("heading".into())),
                                    color,
                                );
                                if file.is_some_and(Collection::dirty) {
                                    p.circle_filled(r.right_center() - vec2(33., 0.), 3., c.accent);
                                }
                                if !self.local_active {
                                    response.dnd_set_drag_payload(path.clone());
                                    if response.dnd_hover_payload::<PathBuf>().is_some() {
                                        p.hline(r.x_range(), r.bottom(), Stroke::new(2., c.accent));
                                    }
                                    if let Some(from) = response.dnd_release_payload::<PathBuf>() {
                                        action = Some(Action::Move((*from).clone(), path.clone()))
                                    }
                                }
                                let menu = ui.place(
                                    Rect::from_center_size(
                                        r.right_center() - vec2(14., 0.),
                                        vec2(26., 24.),
                                    ),
                                    Button::new("…").frame(false),
                                );
                                let popup = |ui: &mut Ui| {
                                    if self.local_active {
                                        if ui.button("Add to Global").clicked() {
                                            ui.close();
                                            action = Some(Action::Add(entry.clone()))
                                        }
                                    } else if ui
                                        .button("Remove from Global")
                                        .on_hover_text("Keep the original file on disk")
                                        .clicked()
                                    {
                                        ui.close();
                                        action = Some(Action::Remove(path.clone()))
                                    }
                                };
                                let mut popup = popup;
                                Popup::menu(&menu).show(|ui| popup(ui));
                                response.context_menu(popup);
                                if response.clicked() && !entry.missing {
                                    action = Some(Action::Expand(entry.clone()))
                                }
                                response.on_hover_text(path.display().to_string());
                                if let Some(error) = file.and_then(|f| f.failure.as_ref()) {
                                    ui.horizontal(|ui| {
                                        warning(ui, "Not saved")
                                            .on_hover_text(format!("{}\n{error}", path.display()));
                                    });
                                }
                                if entry.missing {
                                    ui.add(
                                        Label::new(
                                            RichText::new(path.display().to_string())
                                                .small()
                                                .color(c.muted),
                                        )
                                        .truncate(),
                                    )
                                    .on_hover_text(path.display().to_string());
                                    ui.horizontal_wrapped(|ui| {
                                        if ui.button("Locate…").clicked() {
                                            action = Some(Action::Locate(path.clone()))
                                        }
                                        if ui.button("Retry").clicked() {
                                            action = Some(Action::Retry(path.clone()))
                                        }
                                        if ui.button("Remove").clicked() {
                                            action = Some(Action::Remove(path.clone()))
                                        }
                                    });
                                } else if open {
                                    if entry.openapi {
                                        ui.weak("OpenAPI · discovery only");
                                    } else if let Some(file) = file {
                                        if let Some(id) = tree(
                                            ui,
                                            file,
                                            &mut self.collapsed,
                                            self.tabs[self.current].key.as_ref(),
                                        ) {
                                            action = Some(Action::Request(path.clone(), id))
                                        }
                                    } else if s.loading(path) {
                                        ui.weak("Opening…");
                                    } else {
                                        ui.weak("Unavailable. Collapse and reopen to retry.");
                                    }
                                }
                            });
                        }
                    });
            });
        match action {
            Some(Action::Expand(entry)) => {
                if !self.expanded.remove(&entry.path) {
                    if !entry.openapi {
                        s.load(&entry.path, &ctx)
                    }
                    self.expanded.insert(entry.path);
                }
                self.bind(&ctx, s);
                s.collect();
                ctx.request_repaint();
            }
            Some(Action::Add(item)) => s.add(item, &ctx),
            Some(Action::Remove(path)) => {
                s.global.retain(|f| f.path != path);
                if !self.local.iter().any(|f| f.path == path) {
                    self.expanded.remove(&path);
                }
                self.bind(&ctx, s);
                s.collect();
                s.persist(&ctx);
            }
            Some(Action::Move(from, to)) => s.reorder(&from, &to, &ctx),
            Some(Action::Locate(p)) if self.opening.is_none() => {
                self.locating = Some(p);
                self.pick(&ctx, false)
            }
            Some(Action::Retry(p)) if self.opening.is_none() => {
                self.locating = Some(p.clone());
                self.opening = Some(Job::blocking(&ctx, move || Command::path(&p).map(Some)));
            }
            Some(Action::Request(p, i)) => self.select(&p, i, s, &ctx),
            _ => {}
        }
    }
}

/// Reserve the entire height but only create widgets and text for clipped-in rows.
fn tree(
    ui: &mut Ui,
    file: &Collection,
    collapsed: &mut HashSet<(PathBuf, usize)>,
    selected: Option<&RequestKey>,
) -> Option<usize> {
    let c = colors(ui);
    let path = &file.doc.path;
    let filtered = collapsed.iter().any(|(p, _)| p == path);
    let mut visible = Vec::new();
    if filtered {
        let mut skip = None;
        for (i, row) in file.rows.iter().enumerate() {
            if skip.is_some_and(|depth| row.depth > depth) {
                continue;
            }
            skip = None;
            visible.push(i);
            if matches!(row.kind, Kind::Folder(_)) && collapsed.contains(&(path.clone(), i)) {
                skip = Some(row.depth)
            }
        }
    }
    let count = if filtered {
        visible.len()
    } else {
        file.rows.len()
    };
    let height = 30.;
    let (area, _) = ui.allocate_exact_size(
        vec2(ui.available_width(), height * count as f32),
        Sense::hover(),
    );
    let first = ((ui.clip_rect().top() - area.top()) / height).floor() as usize;
    let end = (((ui.clip_rect().bottom() - area.top()) / height).ceil() as usize).min(count);
    let mut clicked = None;
    for n in first..end {
        let index = visible.get(n).copied().unwrap_or(n);
        let row = &file.rows[index];
        let r = Rect::from_min_size(
            area.min + vec2(0., height * n as f32),
            vec2(area.width(), height),
        );
        let response = ui.interact(r, ui.scope_id().with(index), Sense::click());
        let p = ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
        let left = r.left_center() + vec2((12. + 14. * row.depth as f32).min(r.width() - 115.), 0.);
        if response.hovered() {
            p.rect_filled(r, 4., c.line);
        }
        match &row.kind {
            Kind::Folder(name) => {
                let key = (path.clone(), index);
                let closed = collapsed.contains(&key);
                let arrow = if closed {
                    [(2., -4.), (6., 0.), (2., 4.)]
                } else {
                    [(0., -2.), (4., 2.), (8., -2.)]
                };
                p.add(Shape::line(
                    arrow.into_iter().map(|(x, y)| left + vec2(x, y)).collect(),
                    Stroke::new(1.4, c.muted),
                ));
                folder(&p, left + vec2(22., 0.), c.muted);
                p.text(
                    left + vec2(39., 0.),
                    Align2::LEFT_CENTER,
                    name,
                    FontId::proportional(14.),
                    c.ink,
                );
                if response.clicked() && !collapsed.remove(&key) {
                    collapsed.insert(key);
                }
            }
            Kind::Request(i) => {
                let entry = &file.doc.entries[*i];
                let draft = file.edits.get(i).unwrap_or(&entry.draft);
                let on = selected.is_some_and(|(p, j)| p == path && i == j);
                if on {
                    p.rect_filled(r, 4., c.selected);
                }
                p.text(
                    left,
                    Align2::LEFT_CENTER,
                    &draft.method,
                    FontId::new(11., FontFamily::Name("heading".into())),
                    c.accent,
                );
                p.text(
                    left + vec2(53., 0.),
                    Align2::LEFT_CENTER,
                    &entry.name,
                    FontId::proportional(13.),
                    if on { c.accent } else { c.ink },
                );
                if file.changed(*i) {
                    p.circle_filled(r.right_center() - vec2(6., 0.), 3., c.accent);
                }
                if response.clicked() {
                    clicked = Some(*i)
                }
                response.on_hover_text(format!("{}\n{}", entry.name, draft.url));
            }
        }
    }
    clicked
}
