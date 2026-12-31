//! Normal shutdown only. Workers stage immutable previews before publishing the manifest.
use super::*;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{Read, Write},
    sync::{Arc, Mutex},
};
use transport::Previous;

pub(super) static READS: AtomicU64 = AtomicU64::new(0);
pub(super) const MAX_MANIFEST: usize = 16 << 20;
#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Layout {
    pub width: f32,
    pub side: bool,
    pub ratios: [f32; 2],
    pub hidden: bool,
    pub size: Option<[f32; 2]>,
    pub position: Option<[f32; 2]>,
}
impl Default for Layout {
    fn default() -> Self {
        Self {
            width: 254.,
            side: false,
            ratios: [0.40, 0.51],
            hidden: false,
            size: None,
            position: None,
        }
    }
}
#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Link {
    pub path: PathBuf,
    #[serde(default)]
    pub ambiguous: bool,
    pub fingerprint: [u8; 32],
    pub name: String,
    pub method: String,
}
#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Body {
    pub file: String,
    pub meta: Previous,
}
#[derive(Clone, Serialize, Deserialize)]
enum Kind {
    Temporary(Draft),
    Saved(Link),
    Settings(PathBuf),
}
#[derive(Clone, Serialize)]
struct Page {
    kind: Kind,
    body: Option<Body>,
    #[serde(skip)]
    live: Option<Arc<Reply>>,
}
#[derive(Default, Clone, Serialize)]
pub(crate) struct Snapshot {
    version: u8,
    pub layout: Layout,
    current: usize,
    expanded: HashSet<PathBuf>,
    collapsed: HashSet<(PathBuf, usize)>,
    tabs: Vec<Page>,
    #[serde(skip)]
    warning: bool,
}
#[derive(Deserialize)]
struct Wire {
    version: u8,
    #[serde(default)]
    layout: Layout,
    #[serde(default)]
    current: usize,
    #[serde(default)]
    expanded: HashSet<PathBuf>,
    #[serde(default)]
    collapsed: HashSet<(PathBuf, usize)>,
    tabs: Vec<serde_json::Value>,
}
pub(crate) fn root() -> Result<PathBuf, String> {
    #[cfg(windows)]
    let dir = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .ok_or("Missing local profile")?
        .join("PacketKite");
    #[cfg(not(windows))]
    let dir = appearance::config_path()
        .map_err(|e| e.to_string())?
        .parent()
        .ok_or("Missing profile")?
        .to_owned();
    Ok(dir.join("session"))
}
fn regular(path: &Path) -> Result<fs::File, String> {
    if !fs::symlink_metadata(path).is_ok_and(|m| m.is_file()) {
        return Err("Missing or unsupported session file".into());
    }
    fs::File::open(path).map_err(|e| e.to_string())
}
pub(crate) fn read(dir: &Path) -> Result<Snapshot, String> {
    let path = dir.join("session.json");
    if !path.try_exists().map_err(|e| e.to_string())? {
        return Ok(Snapshot::default());
    }
    let mut bytes = Vec::new();
    regular(&path)?
        .take(MAX_MANIFEST as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() > MAX_MANIFEST {
        return Err("Session exceeds metadata limit".into());
    }
    let wire: Wire = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    if wire.version != 1 {
        return Err("Incompatible session version".into());
    }
    let mut snap = Snapshot {
        version: 1,
        layout: wire.layout,
        expanded: wire.expanded,
        collapsed: wire.collapsed,
        ..Default::default()
    };
    for (i, mut tab) in wire.tabs.into_iter().enumerate() {
        if !tab.is_object() {
            snap.warning = true;
            continue;
        }
        let Ok(kind) = serde_json::from_value::<Kind>(tab["kind"].take()) else {
            snap.warning = true;
            continue;
        };
        if matches!(&kind,Kind::Saved(link) if !link.path.is_absolute())
            || matches!(&kind,Kind::Settings(path) if !path.is_absolute())
        {
            snap.warning = true;
            continue;
        }
        let body = serde_json::from_value(tab["body"].take()).unwrap_or_else(|_| {
            snap.warning = true;
            None
        });
        if i == wire.current {
            snap.current = snap.tabs.len()
        }
        snap.tabs.push(Page {
            kind,
            body,
            live: None,
        })
    }
    Ok(snap)
}
fn valid(name: &str) -> bool {
    name.strip_prefix("preview-")
        .is_some_and(|s| s.len() == 20 && s.bytes().all(|c| c.is_ascii_alphanumeric()))
}
// A matching filename alone is never evidence of session ownership.
// Ignore drafts while reading the previous manifest to keep cleanup bounded.
fn owned_previews(dir: &Path) -> HashSet<String> {
    #[derive(Deserialize)]
    struct Manifest {
        version: u32,
        tabs: Vec<Ref>,
    }
    #[derive(Deserialize)]
    struct Ref {
        body: Option<Body>,
    }
    let Ok(file) = regular(&dir.join("session.json")) else {
        return HashSet::new();
    };
    let Ok(previous) = serde_json::from_reader::<_, Manifest>(std::io::BufReader::new(
        file.take(MAX_MANIFEST as u64 + 1),
    )) else {
        return HashSet::new();
    };
    if previous.version != 1 {
        return HashSet::new();
    }
    previous
        .tabs
        .into_iter()
        .filter_map(|r| r.body)
        .filter(|b| {
            valid(&b.file)
                && b.meta.stored <= transport::PREVIEW
                && fs::symlink_metadata(dir.join(&b.file))
                    .is_ok_and(|m| m.is_file() && m.len() == b.meta.stored as u64)
        })
        .map(|b| b.file)
        .collect()
}
impl Body {
    fn load(&self, dir: &Path) -> Result<Arc<Reply>, String> {
        if !valid(&self.file) {
            return Err("Invalid preview reference".into());
        }
        let file = regular(&dir.join(&self.file))?;
        if file.metadata().map_err(|e| e.to_string())?.len() != self.meta.stored as u64 {
            return Err("Incomplete preview".into());
        }
        READS.fetch_add(1, Ordering::Relaxed);
        self.meta.restore(file).map(Arc::new)
    }
}
/// Serializes normal window closes. A later main close retains earlier auxiliary drafts.
pub(super) type Writer = Arc<Mutex<Vec<Snapshot>>>;
fn publish(dir: &Path, snap: Snapshot, main: bool, writer: Writer) -> Result<(), String> {
    publish_with(dir, snap, main, writer, catalog::write_settings)
}
fn publish_with(
    dir: &Path,
    mut snap: Snapshot,
    main: bool,
    writer: Writer,
    commit: impl FnOnce(&Path, &[u8]) -> std::io::Result<()>,
) -> Result<(), String> {
    let mut extras = writer.lock().map_err(|_| "Session writer interrupted")?;
    if !main && snap.tabs.is_empty() {
        return Ok(());
    }
    let added = snap.tabs.len();
    let mut full = if main { snap.clone() } else { read(dir)? };
    if main {
        for other in extras.iter() {
            full.tabs.extend(other.tabs.iter().cloned())
        }
    } else {
        full.tabs.append(&mut snap.tabs)
    }
    full.version = 1;
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(dir).map_err(|e| e.to_string())?;
    if !fs::symlink_metadata(dir).is_ok_and(|m| m.is_dir()) {
        return Err("Invalid session directory".into());
    }
    let previous = owned_previews(dir);
    let private = responses_disabled(dir)?;
    let mut staged = vec![];
    let mut used = HashSet::new();
    let mut total = 0usize;
    for page in &mut full.tabs {
        if private {
            page.body = None;
            page.live = None;
            continue;
        }
        if let Some(reply) = page.live.take() {
            let mut file = tempfile::Builder::new()
                .prefix("preview-")
                .rand_bytes(20)
                .tempfile_in(dir)
                .map_err(|e| e.to_string())?;
            file.write_all(if reply.sensitive { &[] } else { &reply.preview })
                .and_then(|_| file.as_file().sync_all())
                .map_err(|e| e.to_string())?;
            let name = file
                .path()
                .file_name()
                .and_then(|s| s.to_str())
                .ok_or("Invalid preview filename")?
                .to_owned();
            if !valid(&name) {
                return Err("Unexpected preview filename".into());
            }
            page.body = Some(Body {
                file: name,
                meta: reply.previous(),
            });
            staged.push(file);
        }
        if let Some(b) = &page.body {
            if b.meta.stored > transport::PREVIEW || !valid(&b.file) {
                page.body = None;
                continue;
            }
            total += b.meta.stored;
            used.insert(b.file.clone());
        }
    }
    let mut bytes = serde_json::to_vec(&full).map_err(|e| e.to_string())?;
    if total > 512 << 20 || bytes.len() > MAX_MANIFEST && !used.is_empty() {
        // Received previews are replaceable. Prioritize user-authored drafts.
        staged.clear();
        used.clear();
        for page in &mut full.tabs {
            page.body = None
        }
        bytes = serde_json::to_vec(&full).map_err(|e| e.to_string())?;
    }
    if bytes.len() > MAX_MANIFEST {
        return Err("Temporary drafts and tab metadata exceed 16 MiB. Cancel and save requests to collections or export their bodies before closing.".into());
    }
    // Clear temporary-file semantics on Windows before making names reachable.
    let mut kept = Vec::new();
    let result = (|| {
        for f in staged {
            let (_, path) = f.keep().map_err(|e| e.to_string())?;
            kept.push(path)
        }
        commit(&dir.join("session.json"), &bytes).map_err(|e| e.to_string())
    })();
    if let Err(e) = result {
        for p in kept {
            let _ = fs::remove_file(p);
        }
        return Err(e);
    }
    if !main {
        let start = full.tabs.len() - added;
        extras.push(Snapshot {
            tabs: full.tabs[start..].to_vec(),
            ..Default::default()
        });
    }
    for name in previous.difference(&used) {
        let _ = fs::remove_file(dir.join(name));
    }
    Ok(())
}

#[derive(Default)]
pub(crate) struct State {
    pub privacy: bool,
    pub clearing: bool,
    pub root: Option<PathBuf>,
    pub main: bool,
    pub layout: Layout,
    pub(super) saving: Option<Job<Result<(), String>>>,
    pub failure: Option<String>,
    pub(super) check_after: Option<std::time::Instant>,
    pub(super) checked_tabs: usize,
    pub(super) oversized: bool,
    pub(super) measuring: Option<Job<Result<bool, String>>>,
    pub find: bool,
    pub timing: bool,
    pub ready: Option<u128>,
    pub unavailable: bool,
    pub restoring: bool,
}
impl Desktop {
    pub(crate) fn restore(&mut self, snap: Snapshot) {
        self.hidden = snap.layout.hidden;
        self.session.layout = snap.layout;
        self.session.restoring = true;
        self.expanded = snap.expanded;
        self.collapsed = snap.collapsed;
        if snap.warning {
            self.message = Some("Some session entries were unreadable".into())
        }
        if snap.tabs.is_empty() {
            return;
        }
        self.tabs = snap
            .tabs
            .into_iter()
            .map(|p| {
                let mut t = Tab {
                    previous: p.body,
                    ..Tab::temporary()
                };
                match p.kind {
                    Kind::Temporary(d) => t.draft = d,
                    Kind::Saved(l) => {
                        t.trail = l.name.clone();
                        t.pending = Some(l)
                    }
                    Kind::Settings(path) => t.settings = Some(path),
                }
                t
            })
            .collect();
        self.current = snap.current.min(self.tabs.len() - 1);
    }
    fn snapshot(&self, s: &Store, ctx: &Context) -> Snapshot {
        let mut layout = self.session.layout.clone();
        layout.hidden = self.hidden;
        ctx.input(|i| {
            layout.size = i.viewport().inner_rect.map(|r| r.size().into());
            layout.position = i.viewport().outer_rect.map(|r| [r.left(), r.top()]);
        });
        let mut snap = Snapshot {
            version: 1,
            layout,
            expanded: self.expanded.clone(),
            collapsed: self.collapsed.clone(),
            ..Default::default()
        };
        for (i, t) in self.tabs.iter().enumerate() {
            let kind = if let Some(path) = &t.settings {
                Kind::Settings(path.clone())
            } else if let Some(link) = &t.pending {
                Kind::Saved(link.clone())
            } else if let Some((path, index)) = &t.key {
                let Some(e) = s.docs.get(path).and_then(|d| d.doc.entries.get(*index)) else {
                    continue;
                };
                Kind::Saved(Link {
                    path: path.clone(),
                    ambiguous: s.docs[path]
                        .doc
                        .entries
                        .iter()
                        .filter(|v| v.fingerprint == e.fingerprint)
                        .take(2)
                        .count()
                        != 1,
                    fingerprint: e.fingerprint,
                    name: e.name.clone(),
                    method: e.draft.method.clone(),
                })
            } else {
                Kind::Temporary(t.draft.clone())
            };
            if !self.session.main
                && (self.directory.is_some() && !matches!(kind, Kind::Temporary(_))
                    || matches!(&kind,Kind::Temporary(d) if *d==Draft::default() && t.previous.is_none() && t.reply.is_none()))
            {
                continue;
            }
            if self.current == i {
                snap.current = snap.tabs.len()
            }
            snap.tabs.push(Page {
                kind,
                body: if s.privacy.cleared.is_some() {
                    None
                } else {
                    t.previous.clone()
                },
                live: if t.previous.is_none()
                    && s.privacy.cleared.is_none_or(|cut| {
                        t.reply
                            .as_ref()
                            .and_then(|r| r.as_ref().ok())
                            .is_some_and(|r| r.timestamp > cut)
                    }) {
                    t.reply.as_ref().and_then(|v| v.as_ref().ok()).cloned()
                } else {
                    None
                },
            });
        }
        snap
    }
    pub(super) fn size_warning(&mut self, ctx: &Context, s: &Store) {
        if self.session.checked_tabs != self.tabs.len() {
            self.session.checked_tabs = self.tabs.len();
            self.session.check_after = Some(std::time::Instant::now());
        }
        if let Some(over) = done(&mut self.session.measuring)
            && self.session.check_after.is_none()
        {
            self.session.oversized = over.unwrap_or(true);
        }
        if self.session.measuring.is_some() {
            return;
        }
        let Some(at) = self.session.check_after else {
            return;
        };
        if let Some(wait) = at.checked_duration_since(std::time::Instant::now()) {
            ctx.request_repaint_after(wait);
            return;
        }
        self.session.check_after = None;
        if !self.tabs.iter().any(|t| {
            t.key.is_none()
                && (t.draft.body.as_ref().is_some_and(|b| b.lazy.is_none())
                    || !t.draft.headers.is_empty()
                    || t.draft.url.len() > 65536)
        }) {
            self.session.oversized = false;
            return;
        }
        let mut snap = self.snapshot(s, ctx);
        for page in &mut snap.tabs {
            page.body = None;
            page.live = None
        }
        self.session.measuring = Some(Job::blocking(ctx, move || {
            struct Counter(usize);
            impl Write for Counter {
                fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
                    self.0 += bytes.len();
                    if self.0 > MAX_MANIFEST {
                        return Err(std::io::ErrorKind::FileTooLarge.into());
                    }
                    Ok(bytes.len())
                }
                fn flush(&mut self) -> std::io::Result<()> {
                    Ok(())
                }
            }
            Ok(serde_json::to_writer(Counter(0), &snap).is_err())
        }));
    }
    pub(super) fn save_session(&mut self, s: &Store, ctx: &Context) {
        let Some(dir) = self.session.root.clone() else {
            if self.session.unavailable {
                self.session.failure = Some("Local session storage is unavailable".into());
                self.quit = false;
                return;
            }
            self.closing = true;
            return;
        };
        if self.session.saving.is_some()
            || self.session.failure.is_some()
            || s.privacy.pending.is_some()
        {
            return;
        }
        let snap = self.snapshot(s, ctx);
        let writer = s.writer_session.clone();
        let main = self.session.main;
        self.session.saving = Some(Job::blocking(ctx, move || {
            publish(&dir, snap, main, writer)
        }));
    }
    pub(super) fn session_poll(&mut self, ctx: &Context, s: &mut Store) {
        if let Some(result) = done(&mut s.privacy.pending) {
            match result {
                Ok((disabled, clear)) => {
                    s.privacy.disabled = disabled;
                    if clear {
                        s.privacy.cleared = Some(now());
                        self.message =
                            Some("Saved session cleared. Open drafts remain in memory.".into());
                    }
                }
                Err(err) => self.message = Some(err),
            }
            s.wake();
        }
        if self.session.privacy {
            self.privacy_dialog(ctx, s)
        }
        if let Some(result) = done(&mut self.session.saving) {
            self.quit = false;
            match result {
                Ok(()) => self.closing = true,
                Err(e) => self.session.failure = Some(e),
            }
        }
        if let Some(error) = self.session.failure.clone() {
            Modal::new(Id::unique("session failure")).show(ctx, |ui| {
                ui.set_width(440.);
                ui.heading("Unable to save session");
                ui.label(error);
                ui.label(
                    "Quitting without saving can lose temporary requests and restore older tabs.",
                );
                ui.horizontal(|ui| {
                    if ui.button("Cancel").clicked() {
                        self.session.failure = None
                    }
                    if ui.button("Retry").clicked() {
                        self.session.failure = None;
                        self.quit = true
                    }
                    if ui.button("Quit without saving").clicked() {
                        self.closing = true
                    }
                });
            });
        }
        if self.session.restoring && s.index_ready() {
            self.session.restoring = false;
            self.expanded
                .retain(|p| s.global.iter().any(|e| e.path == *p));
            for p in &self.expanded {
                s.load(p, ctx)
            }
            self.bind(ctx, s);
        }
        for (i, t) in self.tabs.iter_mut().enumerate() {
            if i != self.current && t.previous.is_some() {
                t.reply = None;
                t.reading = None
            }
            if let Some(link) = &t.pending
                && let Some(file) = s.docs.get_mut(&link.path)
            {
                let mut ids = file
                    .doc
                    .entries
                    .iter()
                    .enumerate()
                    .filter(|(_, e)| e.fingerprint == link.fingerprint);
                if let Some((index, _)) = ids.next()
                    && !link.ambiguous
                    && ids.next().is_none()
                {
                    file.select(index);
                    t.key = Some((link.path.clone(), index));
                    t.trail = file.trail(index);
                    t.pending = None;
                    t.unavailable = false;
                } else {
                    t.unavailable = true;
                }
            }
        }
        let t = &mut self.tabs[self.current];
        if let Some(path) = t.pending.as_ref().map(|l| &l.path).or(t.settings.as_ref()) {
            if !s.docs.contains_key(path) && !t.unavailable {
                s.load(path, ctx);
                t.unavailable = true;
            }
        } else if t.reply.is_none()
            && let Some(body) = t.previous.as_ref()
            && let Some(root) = self.session.root.clone()
        {
            if let Some(result) = done(&mut t.reading) {
                t.reply = Some(result.map_err(|e| format!("Previous response unavailable · {e}")))
            } else if t.reading.is_none() {
                let body = body.clone();
                t.reading = Some(Job::blocking(ctx, move || body.load(&root)))
            }
        }
        if self
            .tabs
            .iter()
            .any(|t| t.pending.is_some() || t.settings.is_some())
            || s.views.get(&self.id).is_some_and(|v| {
                v.keys.len() != self.tabs.iter().filter(|t| t.key.is_some()).count()
            })
        {
            self.bind(ctx, s)
        }
    }
}

#[derive(Default)]
pub(super) struct Privacy {
    disabled: bool,
    cleared: Option<u64>,
    pending: Option<Job<Result<(bool, bool), String>>>,
}
fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
fn responses_disabled(dir: &Path) -> Result<bool, String> {
    dir.join("no-responses")
        .try_exists()
        .map_err(|e| e.to_string())
}
impl Privacy {
    pub(super) fn load(&mut self, ctx: &Context) {
        self.pending = Some(Job::blocking(ctx, || {
            Ok((responses_disabled(&root()?)?, false))
        }));
    }
}
fn change_privacy(
    dir: &Path,
    writer: Writer,
    clear: bool,
    disabled: bool,
) -> Result<(bool, bool), String> {
    let mut extra = writer.lock().map_err(|_| "Session writer interrupted")?;
    if dir.try_exists().map_err(|e| e.to_string())?
        && !fs::symlink_metadata(dir).is_ok_and(|m| m.is_dir())
    {
        return Err("Invalid session directory".into());
    }
    if clear {
        let manifest = dir.join("session.json");
        for name in owned_previews(dir) {
            fs::remove_file(dir.join(name))
                .map_err(|_| "Some previews could not be removed. Retry Clear.")?
        }
        if manifest.try_exists().map_err(|e| e.to_string())? {
            fs::remove_file(manifest).map_err(|e| e.to_string())?
        }
        extra.clear();
    } else {
        let path = dir.join("no-responses");
        if disabled {
            let mut builder = fs::DirBuilder::new();
            builder.recursive(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::DirBuilderExt;
                builder.mode(0o700);
            }
            builder.create(dir).map_err(|e| e.to_string())?;
            catalog::write_settings(&path, b"1").map_err(|e| e.to_string())?
        } else if path.try_exists().map_err(|e| e.to_string())? {
            fs::remove_file(path).map_err(|e| e.to_string())?
        }
    }
    Ok((disabled, clear))
}
impl Desktop {
    fn privacy_dialog(&mut self, ctx: &Context, s: &mut Store) {
        let mut close = ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
        let mut enabled = !s.privacy.disabled;
        let mut apply = false;
        const SUMMARY: &str = "Open tabs and temporary drafts are restored after normal quit. Literal request data is saved in plaintext.";
        const CONFIRM: &str = "Remove saved drafts, layout and responses now? Open drafts stay open and will be saved again on quit. Collection files and OS credentials are untouched.";
        const RETENTION: &str = "Applies at the next save. Protected exchanges keep status only. Other responses may contain secrets.";
        Modal::new(Id::unique("session-privacy")).show(ctx, |ui| {
            ui.set_width(460.);
            ui.heading("Session privacy");
            ui.add_space(8.);
            ui.label(SUMMARY);
            ui.add_space(8.);
            ui.add_enabled_ui(s.privacy.pending.is_none(), |ui| {
                if self.session.clearing {
                    ui.label(CONFIRM);
                    ui.horizontal(|ui| {
                        if ui.button("Cancel").clicked() {
                            self.session.clearing = false;
                        }
                        apply = ui.button("Clear saved session data").clicked();
                    });
                } else {
                    apply = ui
                        .checkbox(&mut enabled, "Restore previous responses")
                        .changed();
                    ui.weak(RETENTION);
                    ui.separator();
                    ui.horizontal(|ui| {
                        if ui.button("Clear saved session data…").clicked() {
                            self.session.clearing = true;
                        }
                        close |= ui.button("Done").clicked();
                    });
                }
            });
        });
        if apply && let Some(dir) = self.session.root.clone() {
            let writer = s.writer_session.clone();
            let clear = self.session.clearing;
            s.privacy.pending = Some(Job::blocking(ctx, move || {
                change_privacy(&dir, writer, clear, !enabled)
            }));
            close |= clear;
        }
        if close {
            self.session.privacy = false;
            self.session.clearing = false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    fn frame(app: &mut Desktop, ctx: &Context) {
        let mut output = ctx.run_ui(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1280., 800.))),
                ..Default::default()
            },
            |ui| app.draw(ui),
        );
        output.textures_delta.clear();
    }
    fn launch(root: &Path) -> (Desktop, Context) {
        let mut app = Desktop::default();
        app.session.main = true;
        app.session.root = Some(root.into());
        app.restore(read(root).unwrap());
        let ctx = Context::default();
        style::setup(&ctx);
        (app, ctx)
    }
    async fn wait(app: &mut Desktop, ctx: &Context, ready: impl Fn(&Desktop) -> bool) {
        tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                frame(app, ctx);
                if ready(app) {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(5)).await
            }
        })
        .await
        .unwrap()
    }
    async fn quit(app: &mut Desktop, ctx: &Context) {
        app.quit = true;
        wait(app, ctx, |a| a.closed).await;
    }

    #[tokio::test]
    async fn five_unlogged_sends_restore_only_last() {
        let dir = tempfile::tempdir().unwrap();
        let (mut app, ctx) = launch(dir.path());
        frame(&mut app, &ctx);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        app.tabs[0].draft.url = format!("http://{}/", listener.local_addr().unwrap());
        for i in 1..=5 {
            crate::desktop::tests::choose(&ctx, &mut app, "     Send");
            let (mut stream, _) = tokio::time::timeout(Duration::from_secs(3), listener.accept())
                .await
                .unwrap()
                .unwrap();
            let mut buf = [0; 512];
            assert!(stream.read(&mut buf).await.unwrap() > 0);
            stream
                .write_all(
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: 6\r\nConnection: close\r\n\r\nbody-{i}"
                    )
                    .as_bytes(),
                )
                .await
                .unwrap();
            wait(&mut app, &ctx, |a| a.tabs[0].active.is_none()).await;
            assert!(app.logbook.ticket().is_none());
        }
        let log: serde_json::Value = serde_json::from_str(&app.logbook.test_archive()).unwrap();
        assert_eq!(log["log"]["entries"], serde_json::json!([]));
        quit(&mut app, &ctx).await;
        for file in fs::read_dir(dir.path()).unwrap() {
            let bytes = fs::read(file.unwrap().path()).unwrap();
            let data = String::from_utf8_lossy(&bytes);
            for old in ["body-1", "body-2", "body-3", "body-4", "logbook"] {
                assert!(!data.contains(old));
            }
        }
        let (mut restored, c) = launch(dir.path());
        wait(&mut restored, &c, |a| a.tabs[0].reply.is_some()).await;
        assert_eq!(
            restored.tabs[0]
                .reply
                .as_ref()
                .unwrap()
                .as_ref()
                .unwrap()
                .preview,
            b"body-5"
        );
        assert!(restored.logbook.ticket().is_none());
    }
    #[tokio::test]
    async fn post_once_restore_without_network_and_missing_preview() {
        let dir = tempfile::tempdir().unwrap();
        let (mut a, c) = launch(dir.path());
        frame(&mut a, &c);
        assert!(c.memory(|m| m.focused()).is_some());
        assert_eq!(a.tabs[0].draft, Draft::default());
        let server = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        a.tabs[0].draft.method = "POST".into();
        a.tabs[0].draft.url = format!("http://{}/submit", server.local_addr().unwrap());
        crate::desktop::tests::choose(&c, &mut a, "Keep log");
        a.tabs[0].recording = a.logbook.ticket();
        assert!(a.tabs[0].recording.is_some());
        a.tabs[0].dispatch(&c, None);
        let (mut socket, _) = server.accept().await.unwrap();
        let mut buf = [0; 512];
        let n = socket.read(&mut buf).await.unwrap();
        assert!(buf[..n].starts_with(b"POST /submit "));
        socket.write_all(b"HTTP/1.1 201 Created\r\nContent-Type: text/plain\r\nContent-Length: 4\r\n\r\ndone").await.unwrap();
        wait(&mut a, &c, |a| a.tabs[0].reply.is_some()).await;
        a.tabs[0].draft.body = Some(Arc::new(packetkite::body::Body::parse(
            serde_json::json!({"mode":"raw","raw":"{{pending}}","custom":7}),
        )));
        a.tabs[0].draft.url.push_str("?draft={{name}}");
        a.tabs[0].draft.parse_url();
        a.tabs.push(Tab::temporary());
        a.tabs[1].draft.url = "http://127.0.0.1/next".into();
        a.current = 1;
        a.session.layout.side = true;
        a.session.layout.width = 318.;
        a.session.layout.ratios = [0.35, 0.55];
        a.hidden = true;
        quit(&mut a, &c).await;

        let (mut b, ctx) = launch(dir.path());
        frame(&mut b, &ctx);
        assert!(b.logbook.ticket().is_none());
        let archive: serde_json::Value = serde_json::from_str(&b.logbook.test_archive()).unwrap();
        assert_eq!(archive["log"]["entries"], serde_json::json!([]));
        assert_eq!(b.tabs.len(), 2);
        assert_eq!(b.current, 1);
        assert!(b.hidden && b.session.layout.side);
        assert_eq!(b.session.layout.width, 318.);
        assert_eq!(b.session.layout.ratios[0], 0.35);
        assert!((b.session.layout.ratios[1] - a.session.layout.ratios[1]).abs() < 0.01);
        assert!(b.tabs[0].reading.is_none() && b.tabs[0].reply.is_none());
        assert_eq!(b.tabs[0].draft, a.tabs[0].draft);
        b.current = 0;
        wait(&mut b, &ctx, |a| a.tabs[0].reply.is_some()).await;
        let result = b.tabs[0].reply.as_ref().unwrap().as_ref().unwrap();
        assert_eq!(result.status, 201);
        assert_eq!(result.preview, b"done");
        assert!(result.headers.contains("text/plain"));
        assert!(
            tokio::time::timeout(Duration::from_millis(150), server.accept())
                .await
                .is_err()
        );
        let file = dir.path().join(&b.tabs[0].previous.as_ref().unwrap().file);
        fs::remove_file(file).unwrap();
        let (mut missing, context) = launch(dir.path());
        missing.current = 0;
        wait(&mut missing, &context, |a| a.tabs[0].reply.is_some()).await;
        assert!(matches!(&missing.tabs[0].reply,Some(Err(e)) if e.contains("unavailable")));
        assert_eq!(missing.tabs[0].draft, a.tabs[0].draft);
    }
    #[tokio::test]
    async fn directory_window_contributes_only_unassigned_drafts() {
        let dir = tempfile::tempdir().unwrap();
        let (mut a, ctx) = launch(dir.path());
        let mut b = Desktop::new(a.shared.clone());
        b.session.root = a.session.root.clone();
        b.directory = Some(dir.path().to_owned());
        b.tabs[0].draft.url = "http://127.0.0.1/local".into();
        b.settings(dir.path().join("project.json"));
        let second = Context::default();
        style::setup(&second);
        quit(&mut b, &second).await;
        quit(&mut a, &ctx).await;
        let (restart, _) = launch(dir.path());
        assert!(restart.directory.is_none());
        assert_eq!(restart.tabs.len(), 2);
        assert_eq!(restart.tabs[1].draft, b.tabs[0].draft);
    }
    #[tokio::test]
    async fn lazy_saved_tabs_follow_unique_items_and_reject_ambiguity() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("collection.json");
        let text = include_str!("../../fixtures/postman/roundtrip.json")
            .replace("Script preservation only", "List devices");
        fs::write(&path, &text).unwrap();
        let (mut a, ctx) = launch(dir.path());
        {
            let shared = a.shared.clone();
            let mut store = shared.lock().unwrap();
            store.docs.insert(
                path.clone(),
                Collection::new(Document::open(&path).unwrap()),
            );
            a.select(&path, 0, &mut store, &ctx);
            a.select(&path, 1, &mut store, &ctx);
            a.settings(path.clone());
            a.settings(path.clone());
        }
        a.current = 0;
        quit(&mut a, &ctx).await;
        let (mut b, c) = launch(dir.path());
        frame(&mut b, &c);
        assert_eq!(b.tabs.len(), 4);
        assert!(b.shared.lock().unwrap().docs.is_empty());
        use packetkite::document::structure::{Change, Snapshot as Source, commit};
        let edit = |copy| {
            commit(
                &Source(Arc::new(Document::open(&path).unwrap()), Default::default()),
                None,
                &Change::Transfer {
                    from: vec![0, 0, 1],
                    parent: vec![0, 0],
                    at: 0,
                    copy,
                },
            )
            .unwrap();
        };
        edit(false);
        let stamp = fs::metadata(&path).unwrap().modified().unwrap();
        let bytes = fs::read(&path).unwrap();
        b.current = 1;
        wait(&mut b, &c, |b| b.tabs[1].key.is_some()).await;
        assert_eq!(b.tabs[1].key, Some((path.clone(), 1)));
        assert_eq!(b.tabs[2].key, Some((path.clone(), 0)));
        assert_eq!(fs::metadata(&path).unwrap().modified().unwrap(), stamp);
        assert_eq!(fs::read(&path).unwrap(), bytes);
        drop(b);
        edit(true);
        let (mut b, c) = launch(dir.path());
        b.current = 1;
        wait(&mut b, &c, |b| b.tabs[2].key.is_some()).await;
        assert!(b.tabs[1].key.is_none() && b.tabs[1].unavailable);
        drop(b);
        fs::remove_file(&path).unwrap();
        let (mut b, c) = launch(dir.path());
        b.current = 1;
        wait(&mut b, &c, |b| {
            b.tabs[1].unavailable && !b.shared.lock().unwrap().loading(&path)
        })
        .await;
        assert!(b.tabs[1].key.is_none() && !path.exists());
    }
    #[tokio::test]
    async fn large_response_restores_one_preview_and_shared_files_survive_close() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let (mut app, ctx) = launch(root);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        app.tabs[0].draft.url = format!("http://{}/large", listener.local_addr().unwrap());
        let worker = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut buf = [0; 1024];
            assert!(socket.read(&mut buf).await.unwrap() > 0);
            socket
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 104857600\r\n\r\n")
                .await
                .unwrap();
            let block = vec![b'x'; 65536];
            for _ in 0..1600 {
                socket.write_all(&block).await.unwrap();
            }
        });
        app.tabs[0].dispatch(&ctx, None);
        worker.await.unwrap();
        wait(&mut app, &ctx, |a| a.tabs[0].reply.is_some()).await;
        quit(&mut app, &ctx).await;
        let manifest = root.join("session.json");
        let before = fs::read(&manifest).unwrap();
        let mut snap = read(root).unwrap();
        let body = snap.tabs[0].body.as_ref().unwrap();
        assert_eq!(body.meta.bytes, 100 << 20);
        assert_eq!(body.meta.stored, transport::PREVIEW);
        let preview = root.join(&body.file);
        // Optional disposable input for the native production startup measurement.
        if let Some(target) = std::env::var_os("KITE_EXPORT_LARGE") {
            let target = PathBuf::from(target);
            fs::create_dir(&target).unwrap();
            fs::copy(&manifest, target.join("session.json")).unwrap();
            fs::copy(&preview, target.join(&body.file)).unwrap();
        }
        let staged = app.snapshot(&app.shared.lock().unwrap(), &ctx);
        assert!(
            publish_with(root, staged, true, Default::default(), |_, _| {
                Err(std::io::ErrorKind::StorageFull.into())
            })
            .is_err()
        );
        assert_eq!(fs::read(&manifest).unwrap(), before);
        assert_eq!(fs::read_dir(root).unwrap().count(), 2);
        drop(app);
        snap.tabs.resize(50, snap.tabs[0].clone());
        snap.current = 37;
        publish(root, snap, true, Default::default()).unwrap();
        let (mut restored, ctx) = launch(root);
        wait(&mut restored, &ctx, |a| a.tabs[37].reply.is_some()).await;
        assert_eq!(
            restored
                .tabs
                .iter()
                .filter(|t| t.reply.is_some() || t.reading.is_some())
                .count(),
            1
        );
        let r = restored.tabs[37].reply.as_ref().unwrap().as_ref().unwrap();
        assert_eq!(r.bytes, 100 << 20);
        assert_eq!(r.preview, vec![b'x'; transport::PREVIEW]);
        restored.tabs.remove(37);
        quit(&mut restored, &ctx).await;
        assert!(preview.is_file());
        assert_eq!(read(root).unwrap().tabs.len(), 49);
        publish(root, Snapshot::default(), true, Default::default()).unwrap();
        assert!(!preview.exists());
    }

    #[test]
    fn unrelated_preview_name_survives_publication_and_clear() {
        let dir = tempfile::tempdir().unwrap();
        let other = dir.path().join("preview-abcdefghijklmnopqrst");
        fs::write(&other, b"unrelated").unwrap();
        publish(dir.path(), Snapshot::default(), true, Default::default()).unwrap();
        change_privacy(dir.path(), Default::default(), true, false).unwrap();
        assert_eq!(fs::read(other).unwrap(), b"unrelated")
    }
    #[tokio::test]
    async fn failed_quit_keeps_the_window_and_draft() {
        let dir = tempfile::tempdir().unwrap();
        let (mut app, ctx) = launch(dir.path());
        let path = dir.path().join("not-a-directory");
        fs::write(&path, "unchanged").unwrap();
        app.session.root = Some(path.clone());
        app.tabs[0].draft.url = "http://127.0.0.1/keep".into();
        app.quit = true;
        wait(&mut app, &ctx, |a| a.session.failure.is_some()).await;
        assert!(!app.closed && !app.quit);
        assert_eq!(app.tabs[0].draft.url, "http://127.0.0.1/keep");
        assert_eq!(fs::read(path).unwrap(), b"unchanged");
    }

    #[tokio::test]
    async fn protected_echoes_and_new_tokens_never_reach_saved_files() {
        use packetkite::{
            access::{Answers, Operation, SharedJar},
            document::profile::{Auth, Profile, Variable},
        };
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let (mut app, ctx) = launch(root);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let profile = Profile {
            variables: vec![Variable {
                name: "pass".into(),
                ask: true,
                ..Default::default()
            }],
            ..Default::default()
        };
        crate::desktop::tests::choose(&ctx, &mut app, "Keep log");
        let secret = "canary-72bc3";
        let answers = Answers::from([("pass".into(), secret.into())]);
        let jar = SharedJar::default();
        for (i, kind) in [
            "basic", "apikey", "bearer", "noauth", "login", "body", "dynamic",
        ]
        .iter()
        .enumerate()
        {
            let mut draft = Draft {
                url: format!("http://{}/{}", listener.local_addr().unwrap(), kind),
                ..Default::default()
            };
            if *kind == "body" {
                draft.method = "POST".into();
                draft.body = Some(Arc::new(packetkite::body::Body::parse(
                    serde_json::json!({"mode":"raw","raw":"{{pass}}"}),
                )))
            } else if *kind == "dynamic" {
                draft.url.push_str("/{{pass}}");
                draft.headers.push(packetkite::request::Header {
                    key: "X-{{pass}}".into(),
                    value: "{{pass}}".into(),
                    disabled: false,
                });
            } else if *kind != "login" {
                draft.auth = Some(Box::new(Auth {
                    kind: kind.to_string(),
                    user: "probe".into(),
                    secret: "{{pass}}".into(),
                    query: true,
                }));
            }
            let plan = Operation::prepare(&draft, &profile, &[])
                .unwrap()
                .finish(&answers, (*kind != "login").then(|| jar.clone()))
                .unwrap();
            let capture = app.logbook.ticket().unwrap().begin(&plan, &ctx).unwrap();
            let (response, wire) = tokio::join!(transport::send(plan), async {
                let (mut socket, _) = listener.accept().await.unwrap();
                let mut wire = Vec::new();
                while !wire.ends_with(b"\r\n\r\n") {
                    wire.push(socket.read_u8().await.unwrap())
                }
                if *kind == "body" {
                    let mut bytes = vec![0; secret.len()];
                    socket.read_exact(&mut bytes).await.unwrap();
                    assert_eq!(bytes, secret.as_bytes());
                    wire.extend(bytes);
                }
                let wire = String::from_utf8(wire).unwrap();
                let body = format!("issued-51f99 {wire}");
                let cookie = if i == 0 {
                    "Set-Cookie: fixture=jar-2876; Path=/\r\n"
                } else {
                    ""
                };
                socket.write_all(format!("HTTP/1.1 200 OK\r\n{cookie}X-Echo: issued-51f99\r\nContent-Length: {}\r\n\r\n{body}",body.len()).as_bytes()).await.unwrap();
                wire
            });
            assert!(response.as_ref().unwrap().sensitive);
            capture.finish(&response).await;
            let archive = app.logbook.test_archive();
            assert!(archive.contains("Omitted for privacy"));
            let debug = format!("{response:?}");
            for secret in [
                secret,
                "cHJvYmU6Y2FuYXJ5LTcyYmMz",
                "issued-51f99",
                "jar-2876",
            ] {
                assert!(!debug.contains(secret));
                assert!(!archive.contains(secret));
            }
            match *kind {
                "basic" => assert!(wire.contains("Basic cHJvYmU6Y2FuYXJ5LTcyYmMz")),
                "apikey" => assert!(wire.contains("?probe=canary-72bc3")),
                "bearer" => assert!(wire.contains("Bearer canary-72bc3")),
                "noauth" => assert!(wire.contains("fixture=jar-2876")),
                _ => {}
            }
            if i > 0 {
                app.tabs.push(Tab::temporary());
            }
            app.tabs[i].draft = draft;
            app.tabs[i].reply = Some(Ok(Arc::new(response.unwrap())));
        }
        app.tabs[0].draft.headers.push(packetkite::request::Header {
            key: "X-User".into(),
            value: "deliberate-literal".into(),
            disabled: false,
        });
        quit(&mut app, &ctx).await;
        for file in fs::read_dir(root).unwrap() {
            let raw = fs::read_to_string(file.unwrap().path()).unwrap();
            for forbidden in [
                secret,
                "cHJvYmU6Y2FuYXJ5LTcyYmMz",
                "issued-51f99",
                "jar-2876",
            ] {
                assert!(!raw.contains(forbidden))
            }
        }
        let raw = fs::read_to_string(root.join("session.json")).unwrap();
        assert!(raw.contains("deliberate-literal") && raw.contains("{{pass}}"));
        let (mut restart, c) = launch(root);
        wait(&mut restart, &c, |app| app.tabs[0].reply.is_some()).await;
        let result = restart.tabs[0].reply.as_ref().unwrap().as_ref().unwrap();
        assert_eq!(result.status, 200);
        assert!(result.omitted && result.preview.is_empty());
        assert!(restart.shared.lock().unwrap().docs.is_empty());
        assert!(
            tokio::time::timeout(Duration::from_millis(100), listener.accept())
                .await
                .is_err()
        );
        change_privacy(root, Default::default(), false, true).unwrap();
        quit(&mut restart, &c).await;
        let snap = read(root).unwrap();
        assert_eq!(snap.tabs.len(), 7);
        assert!(snap.tabs.iter().all(|p| p.body.is_none()));
        fs::write(root.join("keep.txt"), "unrelated").unwrap();
        change_privacy(root, Default::default(), true, true).unwrap();
        assert!(
            read(root).unwrap().tabs.is_empty()
                && root.join("keep.txt").is_file()
                && responses_disabled(root).unwrap()
        );
    }
    #[test]
    fn exact_manifest_budget() {
        let dir = tempfile::tempdir().unwrap();
        let mut snap = Snapshot {
            version: 1,
            ..Default::default()
        };
        snap.tabs.push(Page {
            kind: Kind::Temporary(Draft::default()),
            body: None,
            live: None,
        });
        let base = serde_json::to_vec(&snap).unwrap().len();
        for n in [MAX_MANIFEST - 1, MAX_MANIFEST, MAX_MANIFEST + 1, 50 << 20] {
            let Kind::Temporary(d) = &mut snap.tabs[0].kind else {
                unreachable!()
            };
            d.url = "x".repeat(n - base);
            let result = publish(dir.path(), snap.clone(), true, Default::default());
            assert_eq!(result.is_ok(), n <= MAX_MANIFEST);
            let old = read(dir.path()).unwrap();
            let Kind::Temporary(stored) = &old.tabs[0].kind else {
                unreachable!()
            };
            assert_eq!(stored.url.len(), n.min(MAX_MANIFEST) - base);
        }
    }
    #[test]
    fn invalid_entries_and_failed_publication() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let manifest = root.join("session.json");
        for bad in ["{", r#"{"version":2,"tabs":[]}"#] {
            fs::write(&manifest, bad).unwrap();
            assert!(read(root).is_err());
        }
        let good=br#"{"version":1,"tabs":[42,null,{"kind":{"Temporary":{"method":"POST","url":"literal","headers":[]}}}]}"#;
        fs::write(&manifest, good).unwrap();
        let s = read(root).unwrap();
        assert_eq!(s.tabs.len(), 1);
        assert!(s.warning);
        for kind in [
            std::io::ErrorKind::StorageFull,
            std::io::ErrorKind::PermissionDenied,
            std::io::ErrorKind::Interrupted,
        ] {
            assert!(
                publish_with(
                    root,
                    Snapshot::default(),
                    true,
                    Default::default(),
                    |_, _| Err(kind.into())
                )
                .is_err()
            );
            assert_eq!(fs::read(&manifest).unwrap(), good);
        }
    }
}
