//! Collection metadata shares the same document and rename flow as the tree.
use super::*;

pub(super) fn show(
    ui: &mut Ui,
    path: &Path,
    file: &Collection,
    global: &[Reference],
    local: &[Reference],
) -> bool {
    ui.colored_label(colors(ui).accent, heading("Collection settings"));
    ui.add_space(12.);
    ui.heading(&file.doc.name);
    let list = [global, local]
        .into_iter()
        .find(|list| list.iter().any(|e| e.path == path));
    if let Some(entries) = list
        && let Some(entry) = entries.iter().find(|e| e.path == path)
    {
        ui.weak(organize::hint(entries, entry));
    }
    ui.add_space(8.);
    ui.separator();
    ui.add_space(14.);
    Grid::new("collection details")
        .spacing(vec2(32., 16.))
        .show(ui, |ui| {
            ui.weak("Format");
            ui.label(if file.doc.is_openapi() {
                "OpenAPI 3"
            } else {
                "Postman Collection v2.1"
            });
            ui.end_row();
            ui.weak("Source");
            ui.monospace(path.file_name().unwrap_or_default().to_string_lossy())
                .on_hover_text(path.display().to_string());
            ui.end_row();
            ui.weak("Requests");
            ui.label(file.doc.entries.len().to_string());
            ui.end_row();
            ui.weak("Folders");
            ui.label((file.rows.len() - file.doc.entries.len()).to_string());
            ui.end_row();
        });
    ui.add_space(22.);
    list.is_some() && ui.button("Rename collection").clicked()
}

use packetkite::{
    access::{Jar, cookie_id},
    document::profile::Profile,
};
#[derive(Default)]
pub(super) struct PanelState {
    tls: super::tls_ui::Controls,
    pub page: u8,
    pub at: Vec<usize>,
    export: Option<Job<Result<(), String>>>,
    forget: Option<Job<Result<(), String>>>,
    notice: String,
}
impl PanelState {
    pub fn folder(&mut self, at: Vec<usize>) {
        self.at = at;
        self.page = 2;
    }
    pub fn show(
        &mut self,
        ui: &mut Ui,
        path: &Path,
        store: &mut Store,
        local: &[Reference],
    ) -> bool {
        let ctx = ui.ctx().clone();
        let Some(file) = store.docs.get_mut(path) else {
            return false;
        };
        if let Some(result) = done(&mut self.forget) {
            self.notice = result
                .err()
                .unwrap_or_else(|| "Remembered value removed".into())
        }
        if let Some(result) = done(&mut self.export) {
            self.notice = result.err().unwrap_or_else(|| {
                "Export complete. Review any exclusions and file references.".into()
            })
        }
        let before = file.generation;
        let mut save = false;
        ui.horizontal_wrapped(|ui| {
            for (i, title) in ["Overview", "Variables", "Authentication", "Cookies", "TLS"]
                .iter()
                .enumerate()
            {
                ui.selectable_value(&mut self.page, i as u8, *title);
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                save = ui.button("Save collection").clicked();
                file.status(ui);
            });
        });
        ui.separator();
        if self.page != 0 {
            ui.heading(&file.doc.name);
            ui.add_space(6.);
        }
        let mut changed = false;
        let mut rename = false;
        let mut forget = None;
        ui.add_enabled_ui(!file.saving(), |ui| match self.page {
            1 | 2 => {
                let profile = file
                    .edits
                    .profile
                    .get_or_insert_with(|| Box::new(file.doc.profile.clone()));
                if self.page == 1 {
                    if profile.incompatible {
                        ui.colored_label(
                            ui.visuals().warn_fg_color,
                            "Unsupported extension version. Variables are read-only.",
                        );
                    }
                    ui.add_enabled_ui(!profile.incompatible, |ui| {
                        changed = variables(ui, profile, &mut forget);
                    });
                } else {
                    ScrollArea::vertical().show(ui, |ui| {
                        if !profile.scopes.contains_key(&self.at) {
                            self.at.clear()
                        }
                        let title = |at: &[usize]| {
                            (0..=at.len())
                                .filter_map(|j| profile.scopes.get(&at[..j]).map(|s| s.0.as_str()))
                                .collect::<Vec<_>>()
                                .join(" / ")
                        };
                        ui.horizontal(|ui| {
                            ui.label("Scope");
                            ComboBox::from_id_salt("scope")
                                .selected_text(title(&self.at))
                                .width(300.)
                                .show_ui(ui, |ui| {
                                    for at in profile.scopes.keys() {
                                        ui.selectable_value(&mut self.at, at.clone(), title(at));
                                    }
                                });
                        });
                        ui.add_space(12.);
                        if let Some((_, a)) = profile.scopes.get_mut(&self.at) {
                            changed = auth_ui::form(ui, a)
                        }
                        ui.separator();
                        let fallback = Default::default();
                        let (effective, source) = profile.effective(&self.at, &fallback);
                        auth_ui::preview(ui, effective, &source);
                    });
                }
            }
            4 => {
                self.tls.owner = path.to_owned();
                self.tls.vault = Some(file.vault.clone());
                let profile = file
                    .edits
                    .profile
                    .get_or_insert_with(|| Box::new(file.doc.profile.clone()));
                ScrollArea::vertical()
                    .id_salt("collection-tls")
                    .show(ui, |ui| {
                        changed = self.tls.edit(ui, &mut profile.tls, None, false);
                    });
            }
            3 => {
                if let Ok(mut jar) = file.jar.lock() {
                    changed = cookies(ui, &mut jar)
                }
            }
            _ => {rename = show(ui, path, file, &store.global, local);
if file.doc.is_openapi(){
 ui.label(file.doc.diagnostics());
 ui.weak("Postman conversion omits WebSockets and contract schemas. Check unsupported operations before exporting.");
 if ui.add_enabled(self.export.is_none(),Button::new("Export clean OpenAPI…")).clicked(){
 let doc=file.doc.clone();self.export=Some(Job::blocking(&ctx,move||{
 let path=rfd::FileDialog::new().set_title("New clean OpenAPI file").save_file().ok_or("Export cancelled")?;
 doc.clean_openapi(&path)
 }))
 }
 }
 if ui.add_enabled(self.export.is_none(),Button::new("Export for Postman…")).on_hover_text("Create a separate collection and extract embedded payloads. Choose an empty directory.").clicked(){
 let doc=file.doc.clone();let edits=file.edits.clone();
 self.export=Some(Job::blocking(&ctx,move||{
 let dir=rfd::FileDialog::new().set_title("Choose an empty export folder").pick_folder().ok_or("Export cancelled")?;
 doc.export_postman(&edits,&dir)
 }))
}
},
        });
        if let Some(name) = forget {
            let vault = file.vault.clone();
            self.forget = Some(Job::spawn(&ctx, vault.forget(path.into(), name)));
            self.notice = "Forgetting…".into();
        }
        if !self.notice.is_empty() {
            ui.label(&self.notice);
        }
        if changed {
            file.generation += 1
        }
        if save || ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::S)) {
            file.save(&ctx)
        }
        if file.generation != before {
            store.wake()
        }
        rename
    }
}
fn variables(ui: &mut Ui, p: &mut Profile, forget: &mut Option<String>) -> bool {
    let mut changed = false;
    ui.horizontal_wrapped(|ui| {
        ui.weak("Ordinary values are saved in the collection. Ask on use stores an empty value.");
        if ui.button("+ Variable").clicked() {
            p.variables.push(Default::default());
            changed = true
        }
    });
    let mut remove = None;
    let w = ((ui.available_width() - 375.) / 3.).clamp(130., 275.);
    ScrollArea::both().id_salt("variables").show(ui, |ui| {
        Grid::new("variables-table")
            .striped(true)
            .spacing(vec2(8., 8.))
            .show(ui, |ui| {
                ui.weak("On");
                for h in ["Name", "Value", "Description"] {
                    ui.add_sized(
                        vec2(w, 24.),
                        Label::new(RichText::new(h).color(colors(ui).muted)).halign(Align::Min),
                    );
                }
                ui.weak("Ask on use");
                ui.weak("");
                ui.end_row();
                for (i, v) in p.variables.iter_mut().enumerate() {
                    let mut on = !v.disabled;
                    changed |= ui.add(Checkbox::without_text(&mut on)).changed();
                    v.disabled = !on;
                    changed |= ui
                        .add(
                            TextEdit::singleline(&mut v.name)
                                .desired_width(w)
                                .hint_text("Name"),
                        )
                        .changed();
                    if v.ask {
                        ui.weak("Prompt at Send");
                    } else {
                        changed |= ui
                            .add(
                                TextEdit::singleline(&mut v.value)
                                    .desired_width(w)
                                    .hint_text("Value"),
                            )
                            .changed();
                    }
                    changed |= ui
                        .add(
                            TextEdit::singleline(&mut v.description)
                                .desired_width(w)
                                .hint_text("Description"),
                        )
                        .changed();
                    if ui
                        .add(Checkbox::without_text(&mut v.ask))
                        .on_hover_text("Save an empty value and prompt on first use")
                        .changed()
                    {
                        changed = true;
                    }
                    ui.horizontal(|ui| {
                        if v.ask
                            && ui
                                .button("Forget")
                                .on_hover_text(
                                    "Forget remembered value in memory and on this device",
                                )
                                .clicked()
                        {
                            *forget = Some(v.name.clone())
                        }
                        if ui.button("×").on_hover_text("Remove variable").clicked() {
                            remove = Some(i)
                        }
                    });
                    ui.end_row();
                }
            });
    });
    if let Some(i) = remove {
        p.variables.remove(i);
        changed = true
    }
    changed
}
fn cookies(ui: &mut Ui, jar: &mut Jar) -> bool {
    let mut enabled = !jar.disabled;
    let mut changed = false;
    ui.horizontal(|ui| {
        changed = ui
            .checkbox(&mut enabled, "Enable collection cookie jar")
            .changed();
        jar.disabled = !enabled;
        if ui.button("Clear all cookies").clicked() {
            jar.store.clear();
            changed = true
        }
    });
    ui.weak("Only this collection · Shared across windows · Cleared when PacketKite quits");
    let mut remove = None;
    ScrollArea::both().id_salt("cookies").show(ui, |ui| {
        Grid::new("cookies-table")
            .spacing(vec2(14., 9.))
            .striped(true)
            .show(ui, |ui| {
                for h in [
                    "Domain", "Name", "Path", "Expires", "Secure", "HttpOnly", "Value", "",
                ] {
                    ui.weak(h);
                }
                ui.end_row();
                for c in jar.store.iter_unexpired() {
                    let key = cookie_id(c);
                    ui.label(&key.0);
                    ui.label(&key.2);
                    ui.label(&key.1);
                    ui.label(match c.expires {
                        cookie_store::CookieExpiration::AtUtc(t) => t.to_string(),
                        _ => "Session".into(),
                    });
                    for flag in [c.secure(), c.http_only()] {
                        ui.label(if flag == Some(true) { "Yes" } else { "—" });
                    }
                    if ui.button("Hold to reveal").is_pointer_button_down_on() {
                        ui.label(c.value());
                    } else {
                        ui.weak("••••••••");
                    }
                    if ui.button("×").on_hover_text("Remove cookie").clicked() {
                        remove = Some(key)
                    }
                    ui.end_row();
                }
            });
    });
    if let Some((d, p, n)) = remove {
        jar.store.remove(&d, &p, &n);
        changed = true
    }
    changed
}
