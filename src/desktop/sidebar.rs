use super::*;
use super::{
    operations::{Target, Work},
    organize::{Dialog, Organizer, hint},
};
use packetkite::document::structure::{Address, Change};
#[derive(Clone)]
struct Drag(PathBuf, Address);
impl Row {
    pub(super) fn label(&self) -> &str {
        match &self.kind {
            Kind::Folder(n) => n,
            Kind::Request(_) => "",
        }
    }

    pub(super) fn name<'a>(&'a self, f: &'a Collection) -> &'a str {
        match &self.kind {
            Kind::Folder(n) => n,
            Kind::Request(i) => &f.doc.entries[*i].name,
        }
    }
    pub(super) fn request(&self) -> Option<usize> {
        match self.kind {
            Kind::Request(i) => Some(i),
            _ => None,
        }
    }
}
use packetkite::document::Item;
use style::{folder, frame, warning};

pub(super) struct Row {
    pub at: Address,
    depth: usize,
    kind: Kind,
}
enum Kind {
    Folder(String),
    Request(usize),
}
pub(super) fn rows(items: &[Item]) -> Vec<Row> {
    fn walk(rows: &mut Vec<Row>, items: &[Item], base: &mut Address) {
        let depth = base.len();
        for (i, item) in items.iter().enumerate() {
            base.push(i);
            match item {
                Item::Request(id) => rows.push(Row {
                    at: base.clone(),
                    depth,
                    kind: Kind::Request(*id),
                }),
                Item::Folder(name, children) => {
                    rows.push(Row {
                        at: base.clone(),
                        depth,
                        kind: Kind::Folder(name.clone()),
                    });
                    walk(rows, children, base);
                }
            }
            base.pop();
        }
    }
    let mut list = Vec::new();
    walk(&mut list, items, &mut vec![]);
    list
}

enum Action {
    Settings(PathBuf),
    FolderSettings(PathBuf, Address),
    NewCollection,
    Begin(PathBuf, Address, Option<bool>, String),
    Change(Work),
    Dialog(Dialog),
    SaveAs(PathBuf),
    LocalMove(PathBuf, PathBuf),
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
    fn find(&mut self) {
        self.hidden = false;
        self.organize.searching = true;
        self.session.find = true;
    }
    pub(super) fn settings(&mut self, path: PathBuf) {
        self.current = if let Some(i) = self
            .tabs
            .iter()
            .position(|t| t.settings.as_ref() == Some(&path))
        {
            i
        } else {
            self.tabs.push(Tab {
                settings: Some(path),
                ..Tab::temporary()
            });
            self.tabs.len() - 1
        };
    }
    pub(super) fn toolbar(&mut self, ui: &mut Ui, s: &mut Store) {
        let ctx = ui.ctx().clone();
        let c = colors(ui);
        Panel::top("bar")
            .frame(frame(c.chrome, 10, 0))
            .exact_size(38.)
            .show(ui, |ui| {
                ui.horizontal_centered(|ui| {
                    let free = self.prompt.is_none()
                        && !self.organize.modal()
                        && !Popup::is_any_open(&ctx);
                    if free && ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::O)) {
                        self.pick(&ctx, false)
                    }
                    if free && ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::P)) {
                        self.find()
                    }
                    ui.style_mut().visuals.widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
                    ui.menu_button("File", |ui| {
                        if ui
                            .add(Button::new("New request").shortcut_text(
                                ui.ctx().format_shortcut(&KeyboardShortcut::new(
                                    Modifiers::COMMAND,
                                    Key::N,
                                )),
                            ))
                            .clicked()
                        {
                            self.tabs.push(Tab::temporary());
                            self.current = self.tabs.len() - 1;
                            ui.close()
                        }
                        if ui.button("New OpenAPI document…").clicked() {
                            self.open_api_chooser(&ctx);
                            ui.close()
                        }
                        if ui.button("New collection…").clicked() {
                            self.chooser(&ctx, None, None);
                            ui.close()
                        }
                        if ui
                            .add(Button::new("Open collection…").shortcut_text(
                                ui.ctx().format_shortcut(&KeyboardShortcut::new(
                                    Modifiers::COMMAND,
                                    Key::O,
                                )),
                            ))
                            .clicked()
                        {
                            self.pick(&ctx, false);
                            ui.close()
                        }
                        if ui.button("Open directory…").clicked() {
                            self.pick(&ctx, true);
                            ui.close()
                        }
                        if ui.button("New window").clicked() {
                            self.launch = Some(Command::New);
                            ui.close()
                        }
                        let tab = &self.tabs[self.current];
                        if tab.pending.is_none()
                            && ui
                                .add(Button::new("Save").shortcut_text(ui.ctx().format_shortcut(
                                    &KeyboardShortcut::new(Modifiers::COMMAND, Key::S),
                                )))
                                .clicked()
                        {
                            if let Some(p) = tab
                                .settings
                                .as_ref()
                                .or_else(|| tab.key.as_ref().map(|k| &k.0))
                            {
                                if let Some(f) = s.docs.get_mut(p) {
                                    f.save(&ctx)
                                }
                            } else {
                                self.first_save(self.current, false, s)
                            }
                            ui.close()
                        }
                        if ui
                            .add(
                                Button::new("Close tab").shortcut_text(ui.ctx().format_shortcut(
                                    &KeyboardShortcut::new(Modifiers::COMMAND, Key::W),
                                )),
                            )
                            .clicked()
                        {
                            self.request_close(self.current, s, &ctx);
                            ui.close()
                        }
                        if ui.button("Close window").clicked() {
                            self.quit = true;
                            ui.close()
                        }
                    });
                    ui.menu_button("Edit", |ui| {
                        if ui
                            .add(Button::new("Find request…").shortcut_text(
                                ui.ctx().format_shortcut(&KeyboardShortcut::new(
                                    Modifiers::COMMAND,
                                    Key::P,
                                )),
                            ))
                            .clicked()
                        {
                            self.find();
                            ui.close()
                        }
                        if let Some((path, id)) = &self.tabs[self.current].key
                            && s.docs[path].changed(*id)
                            && ui.button("Close and review changes…").clicked()
                        {
                            self.request_close(self.current, s, &ctx);
                            ui.close()
                        }
                    });
                    ui.menu_button("View", |ui| {
                        if ui
                            .button(if self.hidden {
                                "Show sidebar"
                            } else {
                                "Hide sidebar"
                            })
                            .clicked()
                        {
                            self.hidden = !self.hidden;
                            ui.close()
                        }
                        ui.selectable_value(&mut self.session.layout.side, false, "Stacked");
                        ui.selectable_value(&mut self.session.layout.side, true, "Side by side");
                    });
                    ui.menu_button("Tools", |ui| {
                        if ui.button("Session privacy…").clicked() {
                            self.session.privacy = true;
                            ui.close()
                        }
                        if ui.button("Clear saved session data…").clicked() {
                            self.session.privacy = true;
                            self.session.clearing = true;
                            ui.close()
                        }
                        if ui.button("Check for external file changes").clicked() {
                            s.rescan();
                            ctx.request_repaint();
                            ui.close()
                        }
                        if let Some((path, _)) = self.tabs[self.current].key.clone()
                            && ui.button("Collection settings").clicked()
                        {
                            self.settings(path);
                            ui.close()
                        }
                    });
                    ui.menu_button("Help", |ui| {
                        ui.menu_button("Keyboard shortcuts", |ui| {
                            Grid::new("shortcut-reference").show(ui, |ui| {
                                for (name, key) in [
                                    ("New request", Key::N),
                                    ("Open collection", Key::O),
                                    ("Find request", Key::P),
                                    ("Select URL", Key::L),
                                    ("Send HTTP request", Key::Enter),
                                    ("Save", Key::S),
                                    ("Close tab", Key::W),
                                ] {
                                    ui.label(name);
                                    ui.monospace(ctx.format_shortcut(&KeyboardShortcut::new(
                                        Modifiers::COMMAND,
                                        key,
                                    )));
                                    ui.end_row();
                                }
                                ui.label("Cancel HTTP request");
                                ui.monospace("Esc");
                                ui.end_row();
                                ui.label("Next tab");
                                ui.monospace("Ctrl+Tab");
                                ui.end_row();
                            });
                        });

                        if ui.button("Check for updates").clicked() {
                            s.updates.request(&ctx, true);
                            ui.close()
                        }
                        if ui.button("About PacketKite").clicked() {
                            self.about = true;
                            ui.close()
                        }
                    });
                    ui.separator();
                    if ui
                        .small_button(if self.hidden {
                            "Show sidebar"
                        } else {
                            "Hide sidebar"
                        })
                        .clicked()
                    {
                        self.hidden = !self.hidden
                    }
                    if let Some((path, _)) = &self.tabs[self.current].key
                        && let Some(f) = s.docs.get_mut(path)
                    {
                        let before = f.generation;
                        f.status(ui);
                        if f.failure.is_some() && ui.button("Resolve…").clicked() {
                            self.organize.dialog = Some(Dialog::Resolve(path.clone(), None))
                        }
                        if before != f.generation {
                            s.wake()
                        }
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.add_space(6.);
                        s.appearance.button(ui);
                        ui.separator();
                        ui.selectable_value(&mut self.session.layout.side, true, "Side by side");
                        ui.selectable_value(&mut self.session.layout.side, false, "Stacked");
                    });
                });
            });
        if self.about {
            egui::Window::new("About PacketKite").open(&mut self.about).show(&ctx,|ui|{
                ui.label(concat!("PacketKite ", env!("CARGO_PKG_VERSION"), " · © 2026 DPTechnics\nGPL-3.0-only · No warranty. Redistribution permitted under GPLv3."));
                ScrollArea::vertical().max_height(280.).show(ui,|ui|{ui.label(include_str!("../../LICENSE"));});
            });
        }
    }
    pub(super) fn sidebar(&mut self, ui: &mut Ui, s: &mut Store) {
        let c = colors(ui);
        let ctx = ui.ctx().clone();
        let mut action = None;
        if ctx.input(|i| i.key_pressed(Key::F2))
            && let Some((p, a, n)) = self.organize.selected.clone()
        {
            action = Some(Action::Begin(p, a, None, n))
        }
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            egui::DragAndDrop::clear_payload(&ctx);
        }
        if let Some(pos) = ctx.pointer_hover_pos()
            && let Some(drag) = egui::DragAndDrop::payload::<Drag>(&ctx)
        {
            let label = if ctx.input(|i| i.modifiers.ctrl) {
                "Copy"
            } else {
                "Move"
            };
            let name = s
                .docs
                .get(&drag.0)
                .and_then(|f| f.rows.iter().find(|r| r.at == drag.1).map(|r| r.name(f)))
                .unwrap_or("");
            let painter = ctx.layer_painter(LayerId::new(Order::Tooltip, Id::unique("item-drag")));
            let rect = Rect::from_min_size(pos + vec2(12., 8.), vec2(192., 27.));
            painter.rect_filled(rect, 4., style::TEAL);
            painter.with_clip_rect(rect).text(
                rect.left_center() + vec2(7., 0.),
                Align2::LEFT_CENTER,
                format!("{label}  {name}"),
                FontId::proportional(13.),
                Color32::WHITE,
            );
        }
        let panel = Panel::left("tree")
            .resizable(true)
            .frame(frame(c.chrome, 8, 6))
            .default_size(self.session.layout.width)
            .size_range(190.0..=(ui.available_width() - 570.).clamp(190., 390.))
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.selectable_value(&mut self.local_active, false, heading("Global"));
                    if ui
                        .small_button("+")
                        .on_hover_text("New Collection")
                        .clicked()
                    {
                        self.chooser(&ctx, None, None)
                    }
                    if ui
                        .small_button("Find")
                        .on_hover_text("Find requests")
                        .clicked()
                    {
                        self.find()
                    }
                    if let Some(dir) = &self.directory {
                        ui.selectable_value(&mut self.local_active, true, "Local Directory")
                            .on_hover_text(dir.display().to_string());
                    }
                });
                if self.organize.searching {
                    ui.horizontal(|ui| {
                        let input = ui.add(
                            TextEdit::singleline(&mut self.organize.filter)
                                .desired_width(150.)
                                .hint_text("Name, method or URL"),
                        );
                        if std::mem::take(&mut self.session.find) {
                            input.request_focus()
                        }
                        if ui.button("×").clicked() {
                            self.organize.filter.clear();
                            self.organize.searching = false;
                        }
                    });
                }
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
                if let Some(link) =
                    self.search
                        .show(ui, &self.organize.filter, self.local_active, entries, s)
                {
                    self.expanded.insert(link.path.clone());
                    self.tabs.push(Tab {
                        trail: link.name.clone(),
                        pending: Some(link),
                        ..Tab::temporary()
                    });
                    self.current = self.tabs.len() - 1;
                    self.organize.filter.clear();
                    ctx.request_repaint();
                }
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
                        if egui::DragAndDrop::has_any_payload(&ctx)
                            && let Some(pos) = ctx.pointer_hover_pos()
                        {
                            let r = ui.clip_rect();
                            if r.contains(pos) {
                                let speed = if pos.y < r.top() + 30. {
                                    9.
                                } else if pos.y > r.bottom() - 30. {
                                    -9.
                                } else {
                                    0.
                                };
                                if speed != 0. {
                                    ui.scroll_with_delta(vec2(0., speed));
                                    ctx.request_repaint();
                                }
                            }
                        }
                        for entry in entries {
                            let path = &entry.path;
                            ui.push_id(path, |ui| {
                                let open = self.expanded.contains(path)
                                    || (!self.organize.filter.is_empty()
                                        && s.docs.contains_key(path));
                                let file = s.docs.get(path);
                                let (r, response) = ui.allocate_exact_size(
                                    vec2(ui.available_width(), 30.),
                                    Sense::click_and_drag(),
                                );
                                let p = ui.painter().clone();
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
                                let suffix = hint(entries, entry);
                                let main = p.with_clip_rect(label.intersect(ui.clip_rect())).text(
                                    label.left_center(),
                                    Align2::LEFT_CENTER,
                                    &entry.name,
                                    FontId::new(14., FontFamily::Name("heading".into())),
                                    color,
                                );
                                if !suffix.is_empty() {
                                    p.with_clip_rect(label.intersect(ui.clip_rect())).text(
                                        main.right_center() + vec2(6., 0.),
                                        Align2::LEFT_CENTER,
                                        suffix,
                                        FontId::proportional(12.),
                                        c.muted,
                                    );
                                }
                                if file.is_some()
                                    && let Some(change) = self.organize.field(ui, path, &[], false)
                                    && !matches!(&change,Change::Rename(_,n) if *n==entry.name)
                                {
                                    action =
                                        Some(Action::Change(Work::Edit(path.clone(), None, change)))
                                }
                                if !entry.missing
                                    && let Some(d) = response.dnd_hover_payload::<Drag>()
                                {
                                    p.rect_stroke(
                                        r,
                                        3.,
                                        Stroke::new(2., c.accent),
                                        StrokeKind::Inside,
                                    );
                                    if file.is_none() {
                                        action = Some(Action::Expand(entry.clone()));
                                        if open {
                                            action = None
                                        }
                                    } else if response.dnd_release_payload::<Drag>().is_some() {
                                        action =
                                            Some(drop_item(&ctx, &d, path, vec![], usize::MAX));
                                    }
                                }
                                if file.is_some_and(Collection::dirty) {
                                    p.circle_filled(r.right_center() - vec2(33., 0.), 3., c.accent);
                                }
                                {
                                    response.dnd_set_drag_payload(path.clone());
                                    if let Some(source) = response.dnd_hover_payload::<PathBuf>() {
                                        let below = entries.iter().position(|e| e.path == *source)
                                            < entries.iter().position(|e| e.path == *path);
                                        p.hline(
                                            r.x_range(),
                                            if below { r.bottom() } else { r.top() },
                                            Stroke::new(2., c.accent),
                                        );
                                    }
                                    if let Some(from) = response.dnd_release_payload::<PathBuf>() {
                                        action = Some(if self.local_active {
                                            Action::LocalMove((*from).clone(), path.clone())
                                        } else {
                                            Action::Move((*from).clone(), path.clone())
                                        })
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
                                    if ui.button("New Collection…").clicked() {
                                        ui.close();
                                        action = Some(Action::NewCollection)
                                    }
                                    if !entry.missing {
                                        if ui.button("Collection settings").clicked() {
                                            action = Some(Action::Settings(path.clone()));
                                            ui.close()
                                        }
                                        menu_items(ui, &mut action, path, &[], &entry.name, true);
                                    }
                                    if file.is_some() {
                                        if ui.button("Save As…").clicked() {
                                            ui.close();
                                            action = Some(Action::SaveAs(path.clone()));
                                        }
                                        if file.is_some_and(|f| f.failure.is_some())
                                            && ui.button("Resolve…").clicked()
                                        {
                                            ui.close();
                                            action = Some(Action::Dialog(Dialog::Resolve(
                                                path.clone(),
                                                None,
                                            )))
                                        }
                                    }
                                    ui.separator();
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
                                if response.clicked() && (!entry.missing || file.is_some()) {
                                    self.organize.selected =
                                        Some((path.clone(), vec![], entry.name.clone()));
                                    action = Some(Action::Expand(entry.clone()))
                                }
                                response.on_hover_text(path.display().to_string());
                                if let Some(error) = file.and_then(|f| f.failure.as_ref()) {
                                    ui.horizontal(|ui| {
                                        warning(ui, "Not saved")
                                            .on_hover_text(format!("{}\n{error}", path.display()));
                                    });
                                }
                                if file.is_some_and(|f| f.failure.is_some())
                                    && ui.button("Resolve…").clicked()
                                {
                                    action =
                                        Some(Action::Dialog(Dialog::Resolve(path.clone(), None)))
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
                                }
                                if open && (!entry.missing || file.is_some()) {
                                    if let Some(file) = file {
                                        if let Some(cmd) = tree(
                                            ui,
                                            file,
                                            &mut self.organize,
                                            &mut self.collapsed,
                                            self.tabs[self.current].key.as_ref(),
                                        ) {
                                            action = Some(cmd)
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
        self.session.layout.width = panel.response.rect.width();
        match action {
            Some(Action::FolderSettings(path, at)) => {
                self.settings(path);
                self.tabs[self.current].panel.folder(at);
                ctx.request_repaint()
            }
            Some(Action::Settings(path)) => {
                self.settings(path);
                ctx.request_repaint()
            }
            Some(Action::Expand(entry)) => {
                if !self.expanded.remove(&entry.path) {
                    s.load(&entry.path, &ctx);
                    self.expanded.insert(entry.path);
                }
                self.bind(&ctx, s);
                s.collect();
                ctx.request_repaint();
            }
            Some(Action::Add(item)) => s.add(item, &ctx),
            Some(Action::Remove(path)) => {
                if let Some(entry) = s.global.iter().find(|e| e.path == path) {
                    self.organize.dialog = Some(Dialog::Remove(entry.clone()))
                }
            }
            Some(Action::NewCollection) => self.chooser(&ctx, None, None),
            Some(Action::SaveAs(path)) => self.chooser(&ctx, Some(path), None),
            Some(Action::Dialog(d)) => self.organize.dialog = Some(d),
            Some(Action::Begin(p, a, folder, name)) => {
                if !s
                    .global
                    .iter()
                    .chain(&self.local)
                    .any(|e| e.path == p && !e.missing)
                {
                    return;
                }
                self.organize.filter.clear();
                self.collapsed.retain(|(file, _)| file != &p);
                self.expanded.insert(p.clone());
                self.bind(&ctx, s);
                s.load(&p, &ctx);
                if let Some(folder) = folder {
                    self.organize.start(p, a, folder);
                    if name == "\0ws"
                        && let Some(edit) = self.organize.edit.as_mut()
                    {
                        edit.ws = true;
                        edit.name = "New WebSocket".into()
                    }
                } else {
                    self.organize.rename(p, a, name)
                }
                ctx.request_repaint();
            }
            Some(Action::Change(op)) => {
                s.submit(
                    &ctx,
                    op,
                    Target {
                        window: self.id,
                        ..Default::default()
                    },
                );
            }
            Some(Action::LocalMove(from, to)) => {
                if let Some(i) = self.local.iter().position(|e| e.path == from)
                    && let Some(j) = self.local.iter().position(|e| e.path == to)
                {
                    let entry = self.local.remove(i);
                    self.local.insert(j, entry);
                }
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
    org: &mut Organizer,
    collapsed: &mut HashSet<(PathBuf, usize)>,
    selected: Option<&RequestKey>,
) -> Option<Action> {
    let c = colors(ui);
    let path = &file.doc.path;
    if let Some(change) = org.field(ui, path, &[], true) {
        return Some(Action::Change(Work::Edit(path.clone(), None, change)));
    }
    let query = org.filter.trim().to_lowercase();
    let filtered = !query.is_empty() || collapsed.iter().any(|(p, _)| p == path);
    let mut visible = Vec::new();
    if filtered {
        let mut skip = None;
        let mut matched_folder = None;
        let collection_match = file.doc.name.to_lowercase().contains(&query);
        for (i, row) in file.rows.iter().enumerate() {
            if skip.is_some_and(|depth| row.depth > depth) {
                continue;
            }
            skip = None;
            if matched_folder.is_some_and(|depth| row.depth <= depth) {
                matched_folder = None;
            }
            let name_match = !query.is_empty() && row.name(file).to_lowercase().contains(&query);
            if name_match && matched_folder.is_none() && row.request().is_none() {
                matched_folder = Some(row.depth);
            }
            if query.is_empty()
                || collection_match
                || matched_folder.is_some()
                || name_match
                || row.request().is_some_and(|id| {
                    let d = file.edits.get(&id).unwrap_or(&file.doc.entries[id].draft);
                    file.doc.entries[id]
                        .documentation
                        .as_ref()
                        .is_some_and(|v| v.to_lowercase().contains(&query))
                        || d.method.to_lowercase().contains(&query)
                        || d.url.to_lowercase().contains(&query)
                })
            {
                visible.push(i);
            }
            if query.is_empty()
                && matches!(row.kind, Kind::Folder(_))
                && collapsed.contains(&(path.clone(), i))
            {
                skip = Some(row.depth)
            }
        }
    }
    let mut count = if filtered {
        visible.len()
    } else {
        file.rows.len()
    };
    let extra = org
        .edit
        .as_ref()
        .filter(|e| e.path == *path && e.folder.is_some() && !e.at.is_empty())
        .and_then(|e| {
            (0..count)
                .find(|&n| file.rows[visible.get(n).copied().unwrap_or(n)].at == e.at)
                .map(|n| (n + 1, e.at.clone()))
        });
    count += usize::from(extra.is_some());
    let height = 30.;
    let (area, _) = ui.allocate_exact_size(
        vec2(ui.available_width(), height * count as f32),
        Sense::hover(),
    );
    let first = ((ui.clip_rect().top() - area.top()) / height).floor() as usize;
    let end = (((ui.clip_rect().bottom() - area.top()) / height).ceil() as usize).min(count);
    let mut clicked = None;
    for n in first..end {
        let r = Rect::from_min_size(
            area.min + vec2(0., height * n as f32),
            vec2(area.width(), height),
        );
        if let Some((pos, at)) = &extra
            && n == *pos
        {
            let x = (r.left() + 18. + at.len() as f32 * 14.).min(r.right() - 100.);
            let mut field = ui.new_child(UiBuilder::new().max_rect(r.with_min_x(x).shrink(2.)));
            if let Some(change) = org.field(&mut field, path, at, true) {
                clicked = Some(Action::Change(Work::Edit(path.clone(), None, change)))
            }
            continue;
        }
        let item = n - usize::from(extra.as_ref().is_some_and(|(pos, _)| n > *pos));
        let index = visible.get(item).copied().unwrap_or(item);
        let row = &file.rows[index];
        let response = ui.interact(r, ui.scope_id().with(index), Sense::click_and_drag());
        if response.clicked() {
            org.selected = Some((path.clone(), row.at.clone(), row.name(file).into()));
        }
        response.context_menu(|ui| {
            if file.doc.is_openapi() && row.request().is_some_and(|id|file.doc.entries[id].orphan){
                ui.menu_button("Reassign variant",|ui|{
                    ui.label("Use target URL and method. Keep saved headers, auth and body. Review before sending.");
                    ScrollArea::vertical().max_height(280.).show(ui,|ui|{
                        for key in file.doc.targets(){
                            if ui.button(key).clicked(){
                                clicked=Some(Action::Change(Work::Edit(path.clone(),None,Change::Reassign(row.at.clone(),key.into()))));
                                ui.close();
                            }
                        }
                    });
                });
            } else if file.doc.is_openapi()
                && row.request().is_some()
                && let Some((&index, parent)) = row.at.split_last()
                && ui.button("Duplicate as variant").clicked()
            {
                clicked = Some(Action::Change(Work::Edit(
                    path.clone(),
                    None,
                    Change::Transfer {
                        from: row.at.clone(),
                        parent: parent.to_vec(),
                        at: index + 1,
                        copy: true,
                    },
                )));
                ui.close()
            }
            if row.request().is_none() && ui.button("Folder authentication…").clicked() {
                clicked = Some(Action::FolderSettings(path.clone(), row.at.clone()));
                ui.close();
            }
            menu_items(
                ui,
                &mut clicked,
                path,
                &row.at,
                row.name(file),
                row.request().is_none(),
            )
        });
        response.dnd_set_drag_payload(Drag(path.clone(), row.at.clone()));
        if let Some(e) = org.edit.as_ref()
            && e.path == *path
            && e.at == row.at
            && e.folder.is_none()
        {
            let new = e.folder.is_some();
            let mut field = ui.new_child(UiBuilder::new().max_rect(r.shrink(2.)));
            if let Some(change) = org.field(&mut field, path, &row.at, new)
                && !matches!(&change,Change::Rename(_,n) if n==row.name(file))
            {
                clicked = Some(Action::Change(Work::Edit(path.clone(), None, change)))
            }
            continue;
        }
        if let Some(d) = response.dnd_hover_payload::<Drag>() {
            let y = ui.ctx().pointer_hover_pos().map_or(r.center().y, |p| p.y);
            let inside = row.request().is_none() && (y - r.center().y).abs() < 8.;
            let mut parent = row.at.clone();
            let pos = if inside {
                ui.painter()
                    .rect_stroke(r, 3., Stroke::new(2., c.accent), StrokeKind::Inside);
                usize::MAX
            } else {
                let after = y >= r.center().y;
                ui.painter().hline(
                    r.x_range(),
                    if after { r.bottom() } else { r.top() },
                    Stroke::new(2., c.accent),
                );
                parent.pop().unwrap_or_default() + usize::from(after)
            };
            if response.dnd_release_payload::<Drag>().is_some() {
                clicked = Some(drop_item(ui.ctx(), &d, path, parent, pos))
            }
        }
        let p = ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
        let left = r.left_center() + vec2((12. + 14. * row.depth as f32).min(r.width() - 115.), 0.);
        if response.hovered() && !egui::DragAndDrop::has_any_payload(ui.ctx()) {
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
                    clicked = Some(Action::Request(path.clone(), *i))
                }
                response.on_hover_text(format!("{}\n{}", entry.name, draft.url));
            }
        }
    }
    clicked
}

fn drop_item(ctx: &Context, d: &Drag, path: &Path, parent: Address, at: usize) -> Action {
    Action::Change(Work::Edit(
        d.0.clone(),
        (d.0 != path).then(|| path.to_owned()),
        Change::Transfer {
            from: d.1.clone(),
            parent,
            at,
            copy: ctx.input(|i| i.modifiers.ctrl),
        },
    ))
}
fn menu_items(
    ui: &mut Ui,
    action: &mut Option<Action>,
    path: &Path,
    addr: &[usize],
    name: &str,
    folder: bool,
) {
    for (title, kind) in [
        ("New HTTP Request", Some(false)),
        ("New WebSocket Request", Some(false)),
        ("New Folder", Some(true)),
        ("Rename    F2", None),
    ] {
        if (folder || kind.is_none()) && ui.button(title).clicked() {
            ui.close();
            *action = Some(Action::Begin(
                path.to_owned(),
                addr.to_vec(),
                kind,
                if title == "New WebSocket Request" {
                    "\0ws".into()
                } else {
                    name.into()
                },
            ));
        }
    }
    if !addr.is_empty()
        && ui
            .button(if folder {
                "Delete Folder…"
            } else {
                "Delete Request…"
            })
            .clicked()
    {
        ui.close();
        *action = Some(Action::Dialog(Dialog::Delete(
            path.to_owned(),
            addr.to_vec(),
            String::new(),
        )));
    }
}
