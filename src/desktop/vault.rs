//! Lazy native credentials. Only the worker handles the native entry or serialized answer.
use super::*;
use packetkite::access::{Answers, Operation};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use tokio::sync::oneshot;

trait Backend: Send + Sync {
    fn get(&self, id: &str) -> Result<Option<String>, ()>;
    fn put(&self, id: &str, value: &str) -> Result<(), ()>;
    fn delete(&self, id: &str) -> Result<(), ()>;
}
struct Native;
pub(super) static LOOKUPS: AtomicU64 = AtomicU64::new(0);
fn entry(id: &str) -> Result<keyring::Entry, ()> {
    LOOKUPS.fetch_add(1, Ordering::Relaxed);
    keyring::Entry::new("PacketKite.Ask.v1", id).map_err(|_| ())
}
impl Backend for Native {
    fn get(&self, id: &str) -> Result<Option<String>, ()> {
        match entry(id)?.get_password() {
            Ok(v) => Ok(Some(v)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(_) => Err(()),
        }
    }
    fn put(&self, id: &str, value: &str) -> Result<(), ()> {
        entry(id)?.set_password(value).map_err(|_| ())
    }
    fn delete(&self, id: &str) -> Result<(), ()> {
        match entry(id)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(_) => Err(()),
        }
    }
}
// Native stores lack transactions. Restore prior entries if a later write fails.
fn save_batch(backend: &dyn Backend, writes: &[(String, String)]) -> Result<bool, String> {
    let mut previous = Vec::new();
    for (id, _) in writes {
        let Ok(value) = backend.get(id) else {
            return Ok(false);
        };
        previous.push(value);
    }
    for (i, (id, raw)) in writes.iter().enumerate() {
        if backend.put(id, raw).is_err() {
            let mut restored = true;
            for ((key, _), prior) in writes[..i].iter().zip(previous) {
                restored &= match prior {
                    Some(value) => backend.put(key, &value),
                    None => backend.delete(key),
                }
                .is_ok();
            }
            if !restored {
                return Err(
                    "Device save failed. Some entries may remain. Use Forget in Variables.".into(),
                );
            }
            return Ok(false);
        }
    }
    Ok(true)
}
pub(super) fn identity(path: &Path, name: &str) -> String {
    use aws_lc_rs::digest::{Context as Hash, SHA256};
    let mut hash = Hash::new(&SHA256);
    hash.update(path.as_os_str().as_encoded_bytes());
    hash.update(&[0]);
    hash.update(name.as_bytes());
    use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
    URL_SAFE_NO_PAD.encode(hash.finish())
}

#[derive(Serialize, Deserialize, Clone)]
struct Record {
    origin: String,
    answer: String,
}
#[derive(Default)]
struct Cache {
    values: BTreeMap<String, Record>,
    forgotten: std::collections::HashSet<String>,
}
#[derive(Clone)]
pub(super) struct Vault {
    backend: Arc<dyn Backend>,
    cache: Arc<Mutex<Cache>>,
    gate: Arc<tokio::sync::Mutex<()>>,
}
impl Default for Vault {
    fn default() -> Self {
        Self {
            backend: Arc::new(Native),
            cache: Default::default(),
            gate: Default::default(),
        }
    }
}
#[derive(Default)]
struct Field {
    name: String,
    value: String,
    reveal: bool,
    permanent: bool,
    unavailable: bool,
    changed: bool,
}
pub(super) struct Prompt {
    authorization: Option<String>,
    collection: String,
    origin: String,
    fields: Vec<Field>,
    error: bool,
    send: Option<oneshot::Sender<Vec<Field>>>,
}
pub(super) type Inbox = std::sync::mpsc::Receiver<Prompt>;
impl Vault {
    #[cfg(all(feature = "review", feature = "software"))]
    pub(super) fn count(&self) -> usize {
        self.cache
            .lock()
            .map_or(0, |c| c.values.len() + c.forgotten.len())
    }
    pub(super) async fn forget(self, path: PathBuf, name: String) -> Result<(), String> {
        let _guard = self.gate.lock().await;
        let id = identity(&path, &name);
        {
            let mut cache = self
                .cache
                .lock()
                .map_err(|_| "Credential cache unavailable")?;
            cache.values.remove(&id);
            cache.forgotten.insert(id.clone());
        }
        let backend = self.backend.clone();
        tokio::task::spawn_blocking(move || backend.delete(&id))
            .await
            .ok()
            .and_then(Result::ok)
            .ok_or_else(|| {
                "Cleared memory only. Device deletion failed. Retry Forget before quitting.".into()
            })
    }
    async fn resolve(
        &self,
        path: &Path,
        collection: &str,
        op: &Operation,
        tx: std::sync::mpsc::Sender<Prompt>,
        ctx: Context,
    ) -> Result<Answers, String> {
        if op.required.is_empty() {
            return Ok(Answers::new());
        }
        // Serialize first uses. Following windows recheck the cache after the first decision.
        let _guard = self.gate.lock().await;
        let mut answers = Answers::new();
        let mut fields = Vec::new();
        for name in &op.required {
            let id = identity(path, name);
            let (cached, forgotten) = {
                let c = self.cache.lock().map_err(|_| "Cache unavailable")?;
                (c.values.get(&id).cloned(), c.forgotten.contains(&id))
            };
            let mut unavailable = false;
            let mut record = cached;
            if record.is_none() && !forgotten {
                let backend = self.backend.clone();
                let key = id.clone();
                match tokio::task::spawn_blocking(move || backend.get(&key)).await {
                    Ok(Ok(Some(raw))) => {
                        record = serde_json::from_str(&raw).ok();
                        unavailable = record.is_none()
                    }
                    Ok(Ok(None)) => {}
                    _ => unavailable = true,
                }
            }
            if let Some(record) = record
                .as_ref()
                .filter(|v| v.origin == op.origin && !v.answer.is_empty())
            {
                answers.insert(name.clone(), record.answer.clone());
                self.cache
                    .lock()
                    .map_err(|_| "Cache unavailable")?
                    .values
                    .insert(id, record.clone());
            } else {
                fields.push(Field {
                    name: name.clone(),
                    unavailable,
                    changed: record.is_some(),
                    ..Default::default()
                })
            }
        }
        let mut error = false;
        while !fields.is_empty() {
            let (send, recv) = oneshot::channel();
            tx.send(Prompt {
                authorization: None,
                collection: collection.into(),
                origin: op.origin.clone(),
                fields,
                error,
                send: Some(send),
            })
            .map_err(|_| "Cancelled")?;
            ctx.request_repaint();
            fields = recv.await.map_err(|_| "Cancelled")?;
            if fields.iter().any(|f| f.value.is_empty()) {
                return Err("Protected value required".into());
            }
            let mut writes = Vec::new();
            for f in fields.iter().filter(|f| f.permanent) {
                let raw = serde_json::to_string(&Record {
                    origin: op.origin.clone(),
                    answer: f.value.clone(),
                })
                .map_err(|_| "Credential format error")?;
                writes.push((identity(path, &f.name), raw));
            }
            if !writes.is_empty() {
                let backend = self.backend.clone();
                let saved =
                    tokio::task::spawn_blocking(move || save_batch(backend.as_ref(), &writes))
                        .await
                        .map_err(|_| "Device save interrupted. Check remembered values.")??;
                if !saved {
                    for field in &mut fields {
                        field.permanent = false;
                        field.reveal = false;
                    }
                    error = true;
                    continue;
                }
            }
            let mut cache = self.cache.lock().map_err(|_| "Cache unavailable")?;
            for f in fields.drain(..) {
                let key = identity(path, &f.name);
                cache.forgotten.remove(&key);
                cache.values.insert(
                    key,
                    Record {
                        origin: op.origin.clone(),
                        answer: f.value.clone(),
                    },
                );
                answers.insert(f.name, f.value);
            }
        }
        Ok(answers)
    }
}
impl Tab {
    pub(super) fn ask(&mut self, ctx: &Context) -> bool {
        if self.active.is_none() {
            self.inbox = None;
            self.prompt = None;
            return false;
        }
        if self.prompt.is_none() {
            self.prompt = self.inbox.as_ref().and_then(|r| r.try_recv().ok())
        }
        let Some(p) = &mut self.prompt else {
            return false;
        };
        let mut cancel = ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
        let mut accept = false;
        const SAVE_ERROR: &str = "Device save failed. Retry Always remember or continue in memory.";
        const ORIGIN_CHANGE: &str =
            "Destination changed. Verify this origin before entering another value.";
        Modal::new(Id::unique("protected values")).show(ctx, |ui| {
            ui.set_width(452.);
            ui.heading(if p.authorization.is_some() {
                "Approve local files or TLS for this send"
            } else {
                "Ask on use"
            });
            if let Some(text) = &p.authorization {
                ScrollArea::vertical()
                    .id_salt("approvals")
                    .max_height(225.)
                    .show(ui, |ui| {
                        ui.colored_label(ui.visuals().warn_fg_color, text);
                    });
            }
            ui.label(heading(&p.collection));
            ui.weak(format!("Sending to {}", p.origin));
            if p.error {
                ui.colored_label(ui.visuals().error_fg_color, SAVE_ERROR);
            }
            ScrollArea::vertical().max_height(380.).show(ui, |ui| {
                for f in &mut p.fields {
                    ui.push_id(&f.name, |ui| {
                        ui.separator();
                        ui.label(if f.name.starts_with('\0') {
                            "Private key password"
                        } else {
                            &f.name
                        });
                        ui.horizontal(|ui| {
                            ui.add(
                                TextEdit::singleline(&mut f.value)
                                    .password(!f.reveal)
                                    .desired_width(325.),
                            );
                            ui.checkbox(&mut f.reveal, "Reveal");
                        });
                        ui.radio_value(&mut f.permanent, false, "Remember until PacketKite quits");
                        ui.add_enabled_ui(!f.unavailable, |ui| {
                            ui.radio_value(
                                &mut f.permanent,
                                true,
                                "Always remember on this device",
                            );
                        });
                        if f.unavailable {
                            ui.weak("Credential service unavailable. Memory only.");
                        }
                        if f.changed {
                            ui.colored_label(ui.visuals().warn_fg_color, ORIGIN_CHANGE);
                        }
                    });
                }
            });
            ui.separator();
            ui.horizontal(|ui| {
                accept = ui
                    .add_enabled(
                        p.fields.iter().all(|f| !f.value.is_empty()),
                        Button::new("Continue"),
                    )
                    .clicked();
                cancel |= ui.button("Cancel").clicked();
            });
        });
        if accept
            && !cancel
            && let Some(tx) = p.send.take()
        {
            let _ = tx.send(std::mem::take(&mut p.fields));
        }
        if cancel || accept {
            self.prompt = None
        }
        true
    }
    pub(super) fn start_access(
        &mut self,
        ctx: &Context,
        op: packetkite::access::Pending,
        f: Option<&Collection>,
    ) {
        let (tx, rx) = std::sync::mpsc::channel();
        self.inbox = Some(rx);
        let (vault, jar, path, name, pool) = if let Some(f) = f {
            (
                f.vault.clone(),
                Some(f.jar.clone()),
                f.doc.path.clone(),
                f.doc.name.clone(),
                f.pool.clone(),
            )
        } else {
            (
                self.tls_controls
                    .vault
                    .get_or_insert_with(Default::default)
                    .clone(),
                None,
                PathBuf::new(),
                "Temporary request".into(),
                self.pool.clone(),
            )
        };
        let trace = self.inspector.trace.clone();
        self.progress = Default::default();
        let progress = self.progress.clone();
        let download = std::mem::take(&mut self.tls_controls.download);
        let ui = ctx.clone();
        let recording = self.recording.take();
        let mut socket = self.socket.pending.take();
        self.active = Some(Job::spawn(ctx, async move {
            let mut op = tokio::task::spawn_blocking(move || op.prepare())
                .await
                .map_err(|_| "Cannot prepare request body")??;
            let destination = if download {
                Some(
                    tokio::task::spawn_blocking(|| {
                        rfd::FileDialog::new()
                            .set_title("Download response · choose a new file before sending")
                            .set_file_name("response.bin")
                            .save_file()
                    })
                    .await
                    .map_err(|_| "File chooser unavailable")?
                    .ok_or("Cancelled")?,
                )
            } else {
                None
            };
            let mut files = packetkite::tls::Files::default();
            let origin = op.origin.clone();
            let tokens = op.upload_tokens();
            if tokens.len() > 64 {
                return Err("Select at most 64 files".into());
            }
            let mut uploads = vec![];
            if op.tls.restricted() || !tokens.is_empty() {
                let owner = path.clone();
                let policy = op.tls.clone();
                files = tokio::task::spawn_blocking(move || tls_ui::files(&owner, &policy))
                    .await
                    .map_err(|_| "Local TLS bindings unavailable")??;
                let owner = path.clone();
                let ids = tokens.clone();
                uploads = tokio::task::spawn_blocking(move || {
                    ids.iter()
                        .map(|t| tls_ui::path(&owner, "Upload", t))
                        .collect::<Result<Vec<_>, String>>()
                })
                .await
                .map_err(|_| "Upload references unavailable")??;
                let mut lines: Vec<String> = uploads
                    .iter()
                    .map(|p| format!("Upload · {}", p.display()))
                    .collect();
                if let Some(w) = op.tls.insecure() {
                    lines.push(w.to_string())
                }
                for (label, file) in [
                    ("Trust CA", &files.ca),
                    ("Client certificate", &files.cert),
                    ("Private key", &files.key),
                ] {
                    if let Some(file) = file {
                        lines.push(format!("{label} · {}", file.display()))
                    }
                }
                let (send, recv) = oneshot::channel();
                tx.send(Prompt {
                    authorization: Some(lines.join("\n")),
                    collection: name.clone(),
                    origin: origin.clone(),
                    fields: vec![],
                    error: false,
                    send: Some(send),
                })
                .map_err(|_| "Cancelled")?;
                ui.request_repaint();
                recv.await.map_err(|_| "Cancelled")?;
                if !uploads.is_empty() {
                    let owner = path.clone();
                    uploads = tokio::task::spawn_blocking(move || {
                        for (token, file) in tokens.iter().zip(&uploads) {
                            tls_ui::verify_upload(&owner, token, file)?
                        }
                        Ok::<_, String>(uploads)
                    })
                    .await
                    .map_err(|_| "Cannot inspect upload")??;
                }
            }
            if let Some((_, cfg)) = &socket
                && cfg.protocol == "socket.io"
            {
                op.namespace_auth(&cfg.namespace_auth, None)?;
            }
            let password = op.tls.client_auth() && op.tls.password == Some(true);
            let id = tls_ui::password_id(&op.tls);
            if password {
                op.required.insert(id.clone());
            }
            let mut answers = vault.resolve(&path, &name, &op, tx, ui.clone()).await?;
            if password {
                files.password = answers.remove(&id).map(zeroize::Zeroizing::new);
            }
            if let Some((_, cfg)) = &mut socket
                && cfg.protocol == "socket.io"
            {
                cfg.namespace_auth = op.namespace_auth(&cfg.namespace_auth, Some(&answers))?
            }
            let mut plan = op.finish(&answers, jar)?;
            if let Some(path) = destination {
                plan.save_to(path)
            }
            plan.uploads(uploads, progress);
            plan.bind_tls(origin, files, trace, Some(pool));
            if let Some((session, cfg)) = socket {
                // Dropping the tab drops its stop sender. Leave the session alive
                // only for its bounded close handshake.
                return Err(tokio::spawn(session.run(plan, cfg))
                    .await
                    .unwrap_or_else(|_| "WebSocket worker stopped".into()));
            }
            let capture = recording.and_then(|ticket| ticket.begin(&plan, &ui));
            let result = transport::send(plan).await;
            if let Some(capture) = capture {
                capture.finish(&result).await;
            }
            result
        }));
    }
}

#[cfg(feature = "review")]
pub(super) fn example_prompt(tab: &mut Tab, ctx: &Context) {
    tab.active = Some(Job::spawn(ctx, std::future::pending()));
    tab.prompt = Some(Prompt {
        authorization: None,
        collection: "PacketKite loopback".into(),
        origin: if std::env::var("KITE_SCENE").as_deref() == Ok("password-tls") {
            "https://localhost:8443"
        } else {
            "http://127.0.0.1:18080"
        }
        .into(),
        fields: if std::env::var("KITE_SCENE").as_deref() == Ok("password-tls") {
            vec!["Private key password"]
        } else {
            vec!["api_token", "device_key"]
        }
        .into_iter()
        .map(|name| Field {
            name: name.into(),
            ..Default::default()
        })
        .collect(),
        error: false,
        send: None,
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use packetkite::document::profile::{Profile, Variable};
    use std::sync::atomic::AtomicBool;
    #[derive(Default)]
    struct Mock {
        values: Mutex<Answers>,
        reads: AtomicU64,
        broken: AtomicBool,
        fail_put: AtomicBool,
    }
    impl Backend for Mock {
        fn get(&self, id: &str) -> Result<Option<String>, ()> {
            self.reads.fetch_add(1, Ordering::Relaxed);
            std::thread::sleep(std::time::Duration::from_millis(25));
            if self.broken.load(Ordering::Relaxed) {
                return Err(());
            }
            Ok(self.values.lock().unwrap().get(id).cloned())
        }
        fn put(&self, id: &str, v: &str) -> Result<(), ()> {
            if self.fail_put.load(Ordering::Relaxed) || id == "refused" {
                return Err(());
            }
            self.values.lock().unwrap().insert(id.into(), v.into());
            Ok(())
        }
        fn delete(&self, id: &str) -> Result<(), ()> {
            if self.broken.load(Ordering::Relaxed) {
                return Err(());
            }
            self.values.lock().unwrap().remove(id);
            Ok(())
        }
    }
    fn start(v: &Vault, path: &str, port: u16) -> (Inbox, JoinHandle<Result<Answers, String>>) {
        start_host(v, path, "127.0.0.1", port)
    }
    fn start_host(
        v: &Vault,
        path: &str,
        host: &str,
        port: u16,
    ) -> (Inbox, JoinHandle<Result<Answers, String>>) {
        let p = Profile {
            variables: vec![Variable {
                name: "auth".into(),
                ask: true,
                ..Default::default()
            }],
            ..Default::default()
        };
        let d = Draft {
            url: format!("http://{host}:{port}/?x={{{{auth}}}}"),
            ..Default::default()
        };
        let op = Operation::prepare(&d, &p, &[]).unwrap();
        let path = PathBuf::from(path);
        let vault = v.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        (
            rx,
            tokio::spawn(async move {
                vault
                    .resolve(&path, "Lab", &op, tx, Context::default())
                    .await
            }),
        )
    }
    async fn prompt(rx: &Inbox) -> Prompt {
        tokio::time::timeout(std::time::Duration::from_secs(3), async {
            loop {
                if let Ok(p) = rx.try_recv() {
                    break p;
                }
                tokio::time::sleep(std::time::Duration::from_millis(2)).await
            }
        })
        .await
        .unwrap()
    }
    fn answer(mut p: Prompt, save: bool) {
        p.fields[0].value = "fixture-6cfbc4".into();
        p.fields[0].permanent = save;
        assert!(p.send.take().unwrap().send(p.fields).is_ok())
    }
    #[tokio::test]
    async fn coalesce_cancel_device_isolation_and_forget() {
        let mock = Arc::new(Mock::default());
        let reboot = || Vault {
            backend: mock.clone(),
            ..Default::default()
        };
        let v = reboot();
        assert_eq!(mock.reads.load(Ordering::Relaxed), 0);
        let (rx, first) = start(&v, "original", 80);
        let p = prompt(&rx).await;
        assert!(!p.fields[0].permanent);
        let (other, second) = start(&v, "original", 80);
        tokio::task::yield_now().await;
        answer(p, false);
        assert_eq!(
            first.await.unwrap().unwrap(),
            second.await.unwrap().unwrap()
        );
        assert!(other.try_recv().is_err() && mock.values.lock().unwrap().is_empty());
        assert_eq!(mock.reads.load(Ordering::Relaxed), 1);
        let (rx, restarted) = start(&reboot(), "original", 80);
        answer(prompt(&rx).await, true);
        assert!(restarted.await.unwrap().is_ok());
        assert_eq!(mock.values.lock().unwrap().len(), 1);
        let v = reboot();
        let (_rx, loaded) = start(&v, "original", 80);
        assert_eq!(loaded.await.unwrap().unwrap()["auth"], "fixture-6cfbc4");
        let (rx, task) = start_host(&v, "original", "localhost", 80);
        let changed = prompt(&rx).await;
        assert!(changed.fields[0].changed);
        drop(changed);
        assert!(task.await.unwrap().is_err());
        for (path, port) in [("copy", 80), ("saved-as", 80), ("original", 81)] {
            let (rx, task) = start(&v, path, port);
            let p = prompt(&rx).await;
            assert_eq!(p.fields[0].changed, port == 81);
            drop(p);
            assert!(task.await.unwrap().is_err());
        }
        v.clone()
            .forget("original".into(), "auth".into())
            .await
            .unwrap();
        assert!(mock.values.lock().unwrap().is_empty());
        let (rx, task) = start(&v, "original", 80);
        drop(prompt(&rx).await);
        assert!(task.await.unwrap().is_err());
    }
    #[tokio::test]
    async fn failed_device_write_requires_new_decision_and_ram_stays_available() {
        let mock = Arc::new(Mock::default());
        let v = Vault {
            backend: mock.clone(),
            ..Default::default()
        };
        mock.fail_put.store(true, Ordering::Relaxed);
        let (rx, task) = start(&v, "a", 80);
        answer(prompt(&rx).await, true);
        let p = prompt(&rx).await;
        assert!(p.error && !p.fields[0].permanent);
        answer(p, false);
        assert!(task.await.unwrap().is_ok());
        mock.broken.store(true, Ordering::Relaxed);
        let (rx, task) = start(&v, "b", 80);
        let p = prompt(&rx).await;
        assert!(p.fields[0].unavailable);
        answer(p, false);
        assert!(task.await.unwrap().is_ok());
        assert!(v.forget("b".into(), "auth".into()).await.is_err());
        assert!(mock.values.lock().unwrap().is_empty());
    }

    #[test]
    fn failed_batch_restores_prior_entries() {
        let mock = Mock::default();
        mock.put("existing", "before").unwrap();
        let writes = [
            ("existing".into(), "new".into()),
            ("temporary".into(), "new".into()),
            ("refused".into(), "new".into()),
        ];
        assert!(!save_batch(&mock, &writes).unwrap());
        assert_eq!(
            *mock.values.lock().unwrap(),
            Answers::from([("existing".into(), "before".into())])
        );
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "explicit opt-in only, writes and removes one synthetic native credential"]
    fn disposable_windows_credential() {
        let dir = tempfile::tempdir().unwrap();
        let id = format!("review-{}", identity(dir.path(), "disposable"));
        let start = std::time::Instant::now();
        assert!(Native.get(&id).unwrap().is_none());
        println!("Initial isolated lookup {:?}", start.elapsed());
        Native.put(&id, "fixture-unique-716d").unwrap();
        let found = Native.get(&id);
        Native.delete(&id).unwrap();
        assert_eq!(found.unwrap().as_deref(), Some("fixture-unique-716d"));
        assert!(Native.get(&id).unwrap().is_none());
    }
}
