//! Local bindings are capabilities created by a native file choice, scoped
//! to the resolved document and file role. Imported strings are never paths.
use super::*;
use packetkite::tls::{Exchange, Files, Policy, Version};
use std::collections::BTreeMap;

fn binding(owner: &Path, role: &str, id: &str) -> Result<PathBuf, String> {
    if id.len() != 32 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(format!("Select a local {role} file"));
    }
    let root = appearance::config_path()
        .map_err(|_| "Local settings unavailable")?
        .with_file_name("tls");
    Ok(root.join(vault::identity(owner, &format!("{role}-{id}"))))
}
pub(super) fn path(owner: &Path, role: &str, id: &str) -> Result<PathBuf, String> {
    let location = binding(owner, role, id)?;
    let raw = std::fs::read(location)
        .map_err(|_| format!("Select {role} on this device for this collection"))?;
    let value: PathBuf = serde_json::from_slice(&raw).map_err(|_| "Invalid local file binding")?;
    if value.is_absolute() {
        Ok(value)
    } else {
        let dir = owner
            .parent()
            .filter(|p| p.is_absolute())
            .ok_or("Select an absolute path for this temporary request")?;
        Ok(dir.join(value))
    }
}
pub(super) fn save_binding(owner: &Path, role: &str, file: &Path) -> Result<String, String> {
    let mut random = [0u8; 16];
    aws_lc_rs::rand::fill(&mut random).map_err(|_| "Cannot allocate local binding")?;
    let id: String = random.iter().map(|b| format!("{b:02x}")).collect();
    let relative = owner
        .parent()
        .filter(|p| p.is_absolute())
        .and_then(|d| file.strip_prefix(d).ok())
        .unwrap_or(file);
    if role == "Upload" {
        let stamp = stamp(file)?;
        packetkite::catalog::write_settings(
            &binding(owner, "UploadMeta", &id)?,
            &serde_json::to_vec(&stamp).map_err(|_| "Cannot encode file metadata")?,
        )
        .map_err(|_| "Cannot record file selection")?;
    }
    let bytes = serde_json::to_vec(relative).map_err(|_| "Unsupported filename encoding")?;
    packetkite::catalog::write_settings(&binding(owner, role, &id)?, &bytes)
        .map_err(|_| "Cannot save the local TLS file reference")?;
    Ok(id)
}
fn stamp(file: &Path) -> Result<(u64, std::time::SystemTime), String> {
    let info = std::fs::metadata(file).map_err(|_| "Selected upload unavailable")?;
    if !info.is_file() {
        return Err("Select a regular file".into());
    }
    Ok((
        info.len(),
        info.modified().map_err(|_| "Upload time unavailable")?,
    ))
}
pub(super) fn verify_upload(owner: &Path, id: &str, file: &Path) -> Result<(), String> {
    let saved =
        std::fs::read(binding(owner, "UploadMeta", id)?).map_err(|_| "Select the upload again")?;
    if serde_json::to_vec(&stamp(file)?).map_err(|_| "Cannot inspect selected file")? != saved {
        return Err("Upload changed since selection. Choose the file again.".into());
    }
    Ok(())
}
pub(super) fn files(owner: &Path, p: &Policy) -> Result<Files, String> {
    let mut files = Files::default();
    if p.has_ca() {
        files.ca = Some(path(owner, "CA", p.ca.as_deref().unwrap_or_default())?)
    }
    if p.client_auth() {
        files.cert = Some(path(
            owner,
            "Client certificate",
            p.cert.as_deref().unwrap_or_default(),
        )?);
        files.key = Some(path(
            owner,
            "Private key",
            p.key.as_deref().unwrap_or_default(),
        )?);
    }
    Ok(files)
}
pub(super) fn password_id(p: &Policy) -> String {
    format!("\0private-key/{}", p.key.as_deref().unwrap_or_default())
}

#[derive(Default)]
pub(super) struct Controls {
    /// Keep the selected request section with its tab across panel changes.
    pub section: Option<u8>,
    pub body: super::body_ui::Editor,
    pub download: bool,
    pub owner: PathBuf,
    pub vault: Option<vault::Vault>,
    pick: Option<Job<Result<Option<Selection>, String>>>,
    labels: BTreeMap<String, String>,
    lookup: Option<Job<Result<(String, String), String>>>,
    forget: Option<Job<Result<(), String>>>,
    notice: String,
    pub offline: super::inspector::Inspector,
}
struct Selection {
    role: &'static str,
    token: String,
    path: PathBuf,
}

fn flag(ui: &mut Ui, label: &str, value: &mut Option<bool>, parent: bool, request: bool) {
    ui.horizontal_wrapped(|ui| {
        let mut on = value.unwrap_or(parent);
        if ui.checkbox(&mut on, label).changed() {
            *value = Some(on)
        }
        if request {
            inherit(ui, value);
        }
    });
}
fn inherit<T>(ui: &mut Ui, value: &mut Option<T>) {
    if value.is_some() {
        if ui.small_button("Reset override").clicked() {
            *value = None;
        }
    } else {
        ui.weak("Inherited");
    }
}
fn choice<T: Copy + PartialEq>(
    ui: &mut Ui,
    label: &str,
    value: &mut Option<T>,
    parent: T,
    request: bool,
    items: &[(T, &str)],
) {
    ui.horizontal_wrapped(|ui| {
        ui.label(label);
        for &(item, text) in items {
            if ui
                .selectable_label(value.unwrap_or(parent) == item, text)
                .clicked()
            {
                *value = Some(item)
            }
        }
        if request {
            inherit(ui, value);
        }
    });
}
impl Controls {
    fn file(
        &mut self,
        ui: &mut Ui,
        role: &'static str,
        slot: &mut Option<String>,
        parent: Option<&str>,
        request: bool,
    ) {
        ui.horizontal_wrapped(|ui| {
            ui.label(role);
            let id = slot.as_deref().or(parent).unwrap_or_default();
            if !id.is_empty() {
                if let Some(name) = self.labels.get(id) {
                    ui.add(Label::new(name.as_str()).truncate())
                        .on_hover_text(name);
                } else if self.lookup.is_none() {
                    let owner = self.owner.clone();
                    let id = id.to_owned();
                    self.lookup = Some(Job::blocking(ui.ctx(), move || {
                        let label = path(&owner, role, &id).map_or_else(
                            |_| "Select on this device".into(),
                            |p| {
                                p.file_name()
                                    .unwrap_or_default()
                                    .to_string_lossy()
                                    .into_owned()
                            },
                        );
                        Ok((id, label))
                    }));
                }
            } else {
                ui.weak("None");
            }
            if ui
                .add_enabled(self.pick.is_none(), Button::new("Choose…"))
                .clicked()
            {
                let owner = self.owner.clone();
                self.pick = Some(Job::blocking(ui.ctx(), move || {
                    let Some(path) = rfd::FileDialog::new().set_title(role).pick_file() else {
                        return Ok(None);
                    };
                    let token = save_binding(&owner, role, &path)?;
                    Ok(Some(Selection { role, token, path }))
                }));
            }
            if !id.is_empty() && ui.small_button("Remove").clicked() {
                *slot = Some(String::new())
            }
            if request {
                inherit(ui, slot)
            }
        });
    }
    pub fn edit(
        &mut self,
        ui: &mut Ui,
        slot: &mut Option<Box<Policy>>,
        parent: Option<&Policy>,
        request: bool,
    ) -> bool {
        let base = parent.cloned().unwrap_or_default();
        let mut p = slot.as_deref().cloned().unwrap_or_default();
        if let Some(done) = done(&mut self.pick) {
            match done {
                Ok(Some(item)) => {
                    self.labels.insert(
                        item.token.clone(),
                        item.path
                            .file_name()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .into_owned(),
                    );
                    let value = Some(item.token);
                    match item.role {
                        "CA" => p.ca = value,
                        "Client certificate" => p.cert = value,
                        _ => p.key = value,
                    }
                }
                Ok(None) => {}
                Err(e) => self.notice = e,
            }
        }
        if let Some(Ok((token, label))) = done(&mut self.lookup) {
            self.labels.insert(token, label);
        }
        if let Some(result) = done(&mut self.forget) {
            self.notice = result.err().unwrap_or_else(|| "Password forgotten".into())
        }
        if p.invalid || base.invalid {
            ui.colored_label(
                ui.visuals().error_fg_color,
                "Unsupported TLS settings · send blocked",
            );
            return false;
        }
        if request {
            ui.horizontal_wrapped(|ui| {
                ui.weak(if slot.is_none() {
                    "Inherit from collection or defaults"
                } else {
                    "Per-request overrides"
                });
                if ui
                    .add_enabled(slot.is_some(), Button::new("Reset overrides"))
                    .on_disabled_hover_text("This request already inherits all TLS settings.")
                    .clicked()
                {
                    p = Policy {
                        extra: p.extra.clone(),
                        ..Default::default()
                    };
                }
            });
        }
        ui.label(heading("Server verification"));
        flag(
            ui,
            "Verify server certificate",
            &mut p.verify,
            base.verify != Some(false),
            request,
        );
        flag(
            ui,
            "Verify hostname",
            &mut p.hostname,
            base.hostname != Some(false),
            request,
        );
        self.file(ui, "CA", &mut p.ca, base.ca.as_deref(), request);
        flag(
            ui,
            "Use custom roots only",
            &mut p.custom_only,
            base.custom_only == Some(true),
            request,
        );
        let trust = Policy::effective(parent, Some(&p));
        ui.weak(if trust.custom_only == Some(true) {
            "Default roots excluded"
        } else if trust.has_ca() {
            "Mozilla roots plus selected CA bundle"
        } else {
            "Default Mozilla roots"
        });
        ui.separator();
        ui.label(heading("Protocol"));
        choice(
            ui,
            "Minimum",
            &mut p.min,
            base.min.unwrap_or(Version::V12),
            request,
            &[(Version::V12, "TLS 1.2"), (Version::V13, "TLS 1.3")],
        );
        choice(
            ui,
            "Maximum",
            &mut p.max,
            base.max.unwrap_or_default(),
            request,
            &[
                (Version::Auto, "Auto"),
                (Version::V12, "TLS 1.2"),
                (Version::V13, "TLS 1.3"),
            ],
        );
        choice(
            ui,
            "Exchange",
            &mut p.exchange,
            base.exchange.unwrap_or_default(),
            request,
            &[
                (Exchange::Automatic, "Automatic"),
                (Exchange::PreferHybrid, "Prefer hybrid"),
                (Exchange::RequireHybrid, "Require hybrid"),
            ],
        );
        ui.separator();
        ui.label(heading("Client authentication"));
        flag(
            ui,
            "Enable client certificate (mTLS)",
            &mut p.client,
            base.client_auth(),
            request,
        );
        if p.client.unwrap_or(base.client_auth()) {
            self.file(
                ui,
                "Client certificate",
                &mut p.cert,
                base.cert.as_deref(),
                request,
            );
            self.file(ui, "Private key", &mut p.key, base.key.as_deref(), request);
            flag(
                ui,
                "Private key password · Ask on use",
                &mut p.password,
                base.password == Some(true),
                request,
            );
            let current = Policy::effective(parent, Some(&p));
            if let Some(v) = &self.vault
                && current.key.is_some()
                && ui.small_button("Forget key password").clicked()
            {
                self.forget = Some(Job::spawn(
                    ui.ctx(),
                    v.clone().forget(self.owner.clone(), password_id(&current)),
                ));
            }
        }
        let current = Policy::effective(parent, Some(&p));
        if let Some(w) = current.insecure() {
            ui.colored_label(ui.visuals().warn_fg_color, w);
        }
        if let Err(e) = current.validate() {
            ui.colored_label(ui.visuals().error_fg_color, e);
        }
        if !self.notice.is_empty() {
            ui.label(&self.notice);
        }
        if !request {
            ui.separator();
            self.offline.local(ui);
        }
        if p == slot.as_deref().cloned().unwrap_or_default() {
            return false;
        }
        *slot = (p != Policy::default()).then(|| Box::new(p));
        true
    }
}
