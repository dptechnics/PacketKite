use super::operations::{Target, Work};
use super::*;
use egui::Key as K;
use packetkite::document::structure::{Address, Change, Disk};

#[derive(Default)]
pub(super) struct Organizer {
    pub context: Option<PathBuf>,
    pub edit: Option<Edit>,
    pub filter: String,
    pub searching: bool,
    pub selected: Option<(PathBuf, Address, String)>,
    pub dialog: Option<Dialog>,
    picker: Option<Job<Result<Option<Work>, String>>>,
    target: Target,
}
pub(super) struct Edit {
    pub path: PathBuf,
    pub at: Address,
    pub name: String,
    pub folder: Option<bool>,
    pub ws: bool,
    focus: bool,
}
pub(super) enum Dialog {
    Save {
        paths: Vec<PathBuf>,
        dest: usize,
        parent: Address,
        name: String,
        focus: bool,
    },
    Remove(Reference),
    Delete(PathBuf, Address, String),
    Resolve(PathBuf, Option<(String, u64)>),
}
impl Organizer {
    pub fn modal(&self) -> bool {
        self.dialog.is_some() || self.picker.is_some()
    }
    pub fn rename(&mut self, path: PathBuf, at: Address, name: String) {
        self.edit = Some(Edit {
            path,
            at,
            name,
            folder: None,
            ws: false,
            focus: true,
        });
    }
    pub fn start(&mut self, path: PathBuf, at: Address, folder: bool) {
        self.rename(
            path,
            at,
            if folder { "New Folder" } else { "New Request" }.into(),
        );
        if let Some(edit) = &mut self.edit {
            edit.folder = Some(folder)
        }
    }
    pub fn field(&mut self, ui: &mut Ui, path: &Path, addr: &[usize], new: bool) -> Option<Change> {
        let edit = self
            .edit
            .as_mut()
            .filter(|e| e.path == path && e.at == addr && e.folder.is_some() == new)?;
        let field = TextEdit::singleline(&mut edit.name)
            .desired_width(ui.available_width())
            .show(ui);
        if std::mem::take(&mut edit.focus) {
            field.response.request_focus();
            let mut state = field.state;
            state
                .cursor
                .set_char_range(Some(egui::text::CCursorRange::two(
                    egui::text::CCursor::new(0),
                    egui::text::CCursor::new(edit.name.chars().count()),
                )));
            state.store(ui.ctx(), field.response.id);
            return None;
        }
        if ui.input(|i| i.key_pressed(K::Escape)) {
            self.edit = None;
            return None;
        }
        if field.response.lost_focus() || ui.input(|i| i.key_pressed(K::Enter)) {
            let e = self.edit.take()?;
            if !e.name.trim().is_empty() {
                return Some(match e.folder {
                    Some(folder) => Change::Insert(
                        e.at,
                        e.name,
                        (!folder).then(|| {
                            if e.ws {
                                packetkite::ws::draft()
                            } else {
                                Draft::default()
                            }
                        }),
                    ),
                    None => Change::Rename(e.at, e.name),
                });
            }
        }
        None
    }
}
pub(super) fn hint(entries: &[Reference], entry: &Reference) -> String {
    let peers = entries
        .iter()
        .filter(|e| e.path != entry.path && e.name == entry.name)
        .collect::<Vec<_>>();
    if peers.is_empty() {
        return String::new();
    }
    let same = peers.iter().any(|e| e.path.parent() == entry.path.parent());
    let part = |p: &Path, n| -> PathBuf {
        let p = if same { p } else { p.parent().unwrap_or(p) };
        p.components()
            .skip(p.components().count().saturating_sub(n))
            .collect()
    };
    for n in 1..=entry.path.components().count() {
        let suffix = part(&entry.path, n);
        if peers.iter().all(|other| part(&other.path, n) != suffix) {
            return suffix.display().to_string();
        }
    }
    entry.path.display().to_string()
}
fn say(n: usize, word: &str) -> String {
    format!("{n} {word}{}", if n == 1 { "" } else { "s" })
}
pub(super) fn impact(s: &Store, path: &Path, addr: &[usize]) -> Option<(String, &'static str)> {
    let f = s.docs.get(path)?;
    let row = f.rows.iter().find(|r| r.at == addr)?;
    let mut ids = HashSet::new();
    let mut folders = 0;
    for r in &f.rows {
        if r.at.starts_with(addr) {
            if let Some(id) = r.request() {
                ids.insert(id);
            } else if r.at != addr {
                folders += 1
            }
        }
    }
    let affected = |k: &&RequestKey| k.0 == path && ids.contains(&k.1);
    let mut tabs = 0;
    let mut windows = 0;
    let mut runs = 0;
    for v in s.views.values() {
        let n = v.keys.iter().filter(affected).count();
        tabs += n;
        windows += usize::from(n > 0);
        runs += v
            .running
            .iter()
            .map(|(key, _)| key)
            .filter(affected)
            .count()
    }
    let lost = ids.iter().filter(|&&id| f.changed(id)).count();
    let mut lines = vec![
        format!("Delete “{}” from “{}”?", row.name(f), f.doc.name),
        {
            let hint = s
                .global
                .iter()
                .find(|e| e.path == path)
                .map(|e| hint(&s.global, e))
                .unwrap_or_default();
            format!(
                "{}  {}",
                path.file_name().unwrap_or_default().to_string_lossy(),
                hint
            )
        },
    ];
    if row.request().is_none() {
        lines.push(format!(
            "This folder contains {} and {}.",
            say(folders, "subfolder"),
            say(ids.len(), "request")
        ))
    }
    if tabs > 0 {
        lines.push(format!(
            "{} will close across {}.",
            say(tabs, "tab"),
            say(windows, "window")
        ))
    }
    if lost > 0 {
        lines.push(format!(
            "Unsaved changes to {} will be lost.",
            say(lost, "request")
        ))
    }
    if runs > 0 {
        lines.push(format!(
            "{} will be cancelled.",
            say(runs, "running request")
        ))
    }
    if f.count() > lost {
        lines.push("Other pending changes will be saved.".into())
    }
    Some((
        lines.join("\n"),
        if row.request().is_some() {
            "Delete Request"
        } else {
            "Delete Folder"
        },
    ))
}
impl Desktop {
    pub(super) fn first_save(&mut self, i: usize, close: bool, s: &Store) {
        self.organize.target = Target {
            window: self.id,
            tab: Some(self.tabs[i].id),
            close,
            quit: self.quit,
        };
        self.quit = false;
        let mut paths = Vec::new();
        for e in s.global.iter().chain(&self.local) {
            if !e.missing && !paths.contains(&e.path) {
                paths.push(e.path.clone())
            }
        }
        self.organize.dialog = Some(Dialog::Save {
            paths,
            dest: 0,
            parent: vec![],
            name: "New Request".into(),
            focus: true,
        });
    }
    pub(super) fn open_api_chooser(&mut self, ctx: &Context) {
        self.organize.target = Target {
            window: self.id,
            ..Default::default()
        };
        self.organize.picker = Some(Job::blocking(ctx, || {
            let Some(path) = rfd::FileDialog::new()
                .set_title("New OpenAPI document")
                .add_filter("OpenAPI YAML or .openapi.json", &["yaml", "yml", "json"])
                .set_file_name("api.yaml")
                .save_file()
            else {
                return Ok(None);
            };
            let name = path
                .file_name()
                .and_then(|v| v.to_str())
                .unwrap_or_default();
            if !name.ends_with(".yaml")
                && !name.ends_with(".yml")
                && !name.ends_with(".openapi.json")
            {
                return Err("Use .yaml, .yml or .openapi.json for a new contract".into());
            }
            if path.exists() || path.is_symlink() {
                return Err("Choose a new file".into());
            }
            let file = path
                .parent()
                .ok_or("Missing directory")?
                .canonicalize()
                .map_err(|e| e.to_string())?
                .join(name);
            Ok(Some(Work::Create(file, None, None)))
        }))
    }
    pub(super) fn chooser(
        &mut self,
        ctx: &Context,
        source: Option<PathBuf>,
        request: Option<(String, Draft)>,
    ) {
        let dir = source
            .as_deref()
            .and_then(Path::parent)
            .map(Path::to_owned)
            .or_else(|| self.directory.clone())
            .or_else(|| self.organize.context.clone());
        if request.is_none() {
            self.organize.target = Target {
                window: self.id,
                ..Default::default()
            }
        }
        self.organize.picker = Some(Job::spawn(ctx, async move {
            let directory = tokio::task::spawn_blocking(move || {
                dir.filter(|d| d.is_dir()).or_else(std::env::home_dir)
            })
            .await
            .map_err(|e| e.to_string())?;
            let mut dialog = rfd::AsyncFileDialog::new()
                .set_title(if source.is_some() {
                    "Save As"
                } else {
                    "New Collection"
                })
                .add_filter(
                    "Collection (.json) or OpenAPI (.openapi.json, .yaml)",
                    &["json", "yaml", "yml"],
                )
                .set_file_name("collection.json");
            if let Some(dir) = directory {
                dialog = dialog.set_directory(dir)
            }
            let Some(file) = dialog.save_file().await else {
                return Ok(None);
            };
            let mut p = file.path().to_owned();
            tokio::task::spawn_blocking(move || {
                if p.extension().is_none() {
                    p.set_extension("json");
                    if p.exists() {
                        return Err("Choose the complete filename to confirm replacement.".into());
                    }
                }
                if p.is_symlink() {
                    return Err("Select a regular file.".into());
                }
                let path = if p.exists() {
                    p.canonicalize().map_err(|e| e.to_string())?
                } else {
                    p.parent()
                        .ok_or("Missing parent")?
                        .canonicalize()
                        .map_err(|e| e.to_string())?
                        .join(p.file_name().ok_or("Missing filename")?)
                };
                Ok(Some(Work::Create(path, request, source)))
            })
            .await
            .map_err(|e| e.to_string())?
        }));
    }
    pub(super) fn organizer(&mut self, ctx: &Context, s: &mut Store) {
        if let Some(choice) = done(&mut self.organize.picker) {
            match choice {
                Ok(Some(work)) => {
                    s.submit(ctx, work, self.organize.target.clone());
                }
                Err(e) => self.message = Some(e),
                _ => {}
            }
        }
        if let Some(text) = &s.ops.incomplete {
            egui::Window::new("Move incomplete")
                .collapsible(false)
                .show(ctx, |ui| {
                    ui.label(text);
                });
        }
        let Some(mut dialog) = self.organize.dialog.take() else {
            return;
        };
        let mut cancel = ctx.input_mut(|i| i.consume_key(Modifiers::NONE, K::Escape));
        let mut first = false;
        let mut create = None;
        let mut work = None;
        let mut remove = None;
        let mut reload = None;
        let mut save_as = None;
        Modal::new(Id::unique("organize")).show(ctx, |ui| {
            ui.set_width(440.);
            match &mut dialog {
                Dialog::Save {
                    paths,
                    dest,
                    parent,
                    name,
                    focus,
                } => {
                    ui.heading("Save Request");
                    ui.label("Request name");
                    let field = ui.add(TextEdit::singleline(name).desired_width(420.));
                    if std::mem::take(focus) {
                        field.request_focus();
                    }
                    ui.label("Collection");
                    let label = |p: &PathBuf| {
                        s.global
                            .iter()
                            .chain(&self.local)
                            .find(|e| e.path == *p)
                            .map(|e| {
                                let list = if s.global.iter().any(|f| f.path == *p) {
                                    &s.global
                                } else {
                                    &self.local
                                };
                                let hint = hint(list, e);
                                let file = p.file_name().unwrap_or_default().to_string_lossy();
                                format!("{}  ·  {file}  {hint}", e.name)
                            })
                            .unwrap_or_else(|| p.display().to_string())
                    };
                    let old = *dest;
                    ComboBox::from_id_salt("dest")
                        .width(420.)
                        .selected_text(
                            paths
                                .get(*dest)
                                .map(label)
                                .unwrap_or_else(|| "New Collection…".into()),
                        )
                        .show_ui(ui, |ui| {
                            for (i, p) in paths.iter().enumerate() {
                                ui.selectable_value(dest, i, label(p))
                                    .on_hover_text(p.display().to_string());
                            }
                            ui.selectable_value(dest, paths.len(), "New Collection…");
                        });
                    if old != *dest {
                        parent.clear()
                    }
                    let mut ready = !name.trim().is_empty() && !s.working();
                    if let Some(p) = paths.get(*dest) {
                        if let Some(f) = s.docs.get(p) {
                            let mut folders = vec![(vec![], String::from("Collection root"))];
                            let mut trail = vec![];
                            for row in &f.rows {
                                if row.request().is_none() {
                                    trail.truncate(row.at.len() - 1);
                                    trail.push(row.name(f));
                                    folders.push((row.at.clone(), trail.join(" / ")));
                                }
                            }
                            ui.label("Destination folder");
                            let chosen = folders
                                .iter()
                                .find(|(a, _)| a == parent)
                                .map(|(_, n)| n.as_str())
                                .unwrap_or("Choose folder");
                            ComboBox::from_id_salt("folder")
                                .width(420.)
                                .selected_text(chosen)
                                .show_ui(ui, |ui| {
                                    for (a, n) in folders {
                                        ui.selectable_value(parent, a, n);
                                    }
                                });
                        } else {
                            if !s.loading(p) && s.error.is_none() {
                                s.load(p, ctx);
                                if let Some(v) = s.views.get_mut(&self.id) {
                                    v.expanded.insert(p.clone());
                                }
                            }
                            ui.weak(s.error.as_deref().unwrap_or("Opening collection…"));
                            ready = false;
                        }
                    }
                    ui.add_space(12.);
                    ui.horizontal(|ui| {
                        if (ui
                            .add_enabled(
                                ready,
                                Button::new(if *dest == paths.len() {
                                    "Choose file…"
                                } else {
                                    "Save Request"
                                }),
                            )
                            .clicked()
                            || (ready
                                && !Popup::is_any_open(ctx)
                                && ctx.input(|i| i.key_pressed(K::Enter))))
                            && let Some(tab) = self
                                .tabs
                                .iter()
                                .find(|t| Some(t.id) == self.organize.target.tab)
                        {
                            first = true;
                            if let Some(p) = paths.get(*dest) {
                                work = Some(Work::Edit(
                                    p.clone(),
                                    None,
                                    Change::Insert(
                                        parent.clone(),
                                        name.clone(),
                                        Some(tab.draft.clone()),
                                    ),
                                ));
                            } else {
                                create = Some((name.clone(), tab.draft.clone()));
                            }
                        }
                        cancel |= ui.button("Cancel").clicked();
                    });
                }
                Dialog::Remove(entry) => {
                    ui.heading(format!("Remove “{}” from Global?", entry.name));
                    ui.label(entry.path.display().to_string());
                    ui.label("The collection file and open requests will remain intact.");
                    ui.horizontal(|ui| {
                        let c = ui.button("Cancel");
                        if !ui.memory(|m| m.focused().is_some()) {
                            c.request_focus()
                        }
                        cancel |= c.clicked();
                        if ui.button("Remove from Global").clicked() {
                            remove = Some(entry.path.clone());
                        }
                    });
                }
                Dialog::Delete(p, at, previous) => {
                    let Some((text, label)) = impact(s, p, at) else {
                        cancel = true;
                        return;
                    };
                    let token = format!("{}-{}-{text}", s.ops.epoch, s.docs[p].generation);
                    let stale = token != *previous;
                    if stale {
                        *previous = token;
                        ctx.request_repaint()
                    }
                    ui.heading(label);
                    ui.label(text);
                    ui.horizontal(|ui| {
                        let c = ui.button("Cancel");
                        if stale {
                            c.request_focus()
                        }
                        cancel |= c.clicked();
                        if ui
                            .add_enabled(
                                !stale && !s.working(),
                                Button::new(
                                    RichText::new(label).color(ui.visuals().error_fg_color),
                                ),
                            )
                            .clicked()
                        {
                            work = Some(Work::Edit(p.clone(), None, Change::Delete(at.clone())))
                        }
                    });
                }
                Dialog::Resolve(p, confirm) => {
                    let Some(f) = s.docs.get(p) else {
                        cancel = true;
                        return;
                    };
                    ui.heading(&f.doc.name);
                    ui.label(p.file_name().unwrap_or_default().to_string_lossy())
                        .on_hover_text(p.display().to_string());
                    if confirm.as_ref().is_some_and(|(_, g)| *g != f.generation) {
                        *confirm = None
                    }
                    if let Some((action, _)) = confirm {
                        ui.label(match action.as_str() {
                            "Reload from Disk" => {
                                "Discard unsaved changes in all windows and load the disk version."
                            }
                            "Overwrite File" => {
                                "Replace the external version with all local changes."
                            }
                            _ => "Write the local collection to its original path.",
                        });
                        if ui.button(action.as_str()).clicked() {
                            if action == "Reload from Disk" {
                                reload = Some(p.clone())
                            } else if let Some(disk) = &f.disk {
                                work = Some(Work::Restore(p.clone(), disk.clone()))
                            }
                        }
                    } else {
                        match &f.disk {
                            Some(Disk::Changed(_)) => {
                                ui.label("File changed on disk. Your local edits are protected.");
                                if ui.button("Reload from Disk").clicked() {
                                    *confirm = Some(("Reload from Disk".into(), f.generation))
                                }
                                if ui.button("Overwrite File").clicked() {
                                    *confirm = Some(("Overwrite File".into(), f.generation))
                                }
                            }
                            Some(Disk::Missing) => {
                                ui.label("File missing");
                                if ui.button("Recreate Original File").clicked() {
                                    *confirm = Some(("Recreate Original File".into(), f.generation))
                                }
                            }
                            _ => {
                                ui.label(
                                    f.failure.as_deref().unwrap_or("Check the original file."),
                                );
                                if ui.button("Retry").clicked() {
                                    s.rescan();
                                    cancel = true
                                }
                            }
                        }
                        if ui.button("Save As…").clicked() {
                            save_as = Some(p.clone())
                        }
                        ui.weak(
                            "Save As writes a separate copy. The current file and edits stay open.",
                        );
                    }
                    cancel |= ui.button("Cancel").clicked();
                }
            }
        });
        if cancel {
            self.bind(ctx, s);
            s.collect();
            return;
        }
        if let Some(path) = remove {
            s.global.retain(|e| e.path != path);
            s.persist(ctx);
        } else if let Some(p) = reload {
            s.reload(ctx, &p);
        } else if let Some(op) = work {
            let target = if first {
                self.organize.target.clone()
            } else {
                Target {
                    window: self.id,
                    ..Default::default()
                }
            };
            s.submit(ctx, op, target);
        } else if create.is_some() || save_as.is_some() {
            self.chooser(ctx, save_as, create)
        } else {
            self.organize.dialog = Some(dialog)
        }
    }
}
