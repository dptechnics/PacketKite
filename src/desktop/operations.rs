//! One structural transaction at a time. Scalar saves on unrelated files remain independent.
use super::*;
use packetkite::document::structure::{self, Change, Disk, Revision, Snapshot};
use std::{collections::HashMap, sync::Arc};

#[derive(Clone)]
pub(super) enum Work {
    Edit(PathBuf, Option<PathBuf>, Change),
    Create(PathBuf, Option<(String, Draft)>, Option<PathBuf>),
    Restore(PathBuf, Disk),
}
impl Work {
    fn paths(&self) -> Vec<PathBuf> {
        let mut v = match self {
            Work::Edit(src, dst, _) => std::iter::once(src).chain(dst).cloned().collect(),
            Work::Restore(p, _) => vec![p.clone()],
            Work::Create(_, _, source) => source.iter().cloned().collect(),
        };
        v.sort();
        v
    }
}
#[derive(Clone, Default)]
pub(super) struct Target {
    pub window: u64,
    pub tab: Option<u64>,
    pub close: bool,
    pub quit: bool,
}
struct Transaction {
    work: Work,
    target: Target,
    result: Option<Job<Result<Vec<Revision>, String>>>,
}
pub(super) struct Update {
    keys: HashMap<RequestKey, Option<RequestKey>>,
    new: Option<RequestKey>,
    created: Option<PathBuf>,
    target: Target,
}
#[derive(Default)]
pub(super) struct Operations {
    task: Option<Transaction>,
    pub retry: Option<Work>,
    pub incomplete: Option<String>,
    pub epoch: u64,
    checks: HashMap<PathBuf, (Arc<Document>, Job<Option<Disk>>)>,
    monitor: Option<Monitor>,
    pub rescan: bool,
}
impl Binding {
    /// Cancel jobs for confirmed deletions even if this native window is minimized.
    fn remap(&mut self, update: &Update) {
        self.keys.retain_mut(|key| match update.keys.get(key) {
            Some(Some(new)) => {
                *key = new.clone();
                true
            }
            Some(None) => false,
            None => true,
        });
        self.running
            .retain_mut(|(key, job)| match update.keys.get(key) {
                Some(Some(new)) => {
                    *key = new.clone();
                    true
                }
                Some(None) => {
                    job.abort();
                    false
                }
                None => true,
            });
    }
}
impl Collection {
    fn snapshot(&self) -> Snapshot {
        Snapshot(self.doc.clone(), self.edits.clone())
    }
}
impl Store {
    pub(super) fn frozen(&self, id: u64, key: Option<&RequestKey>) -> bool {
        let Some(t) = &self.ops.task else {
            return false;
        };
        if t.target.tab == Some(id) {
            return true;
        }
        if let (Work::Edit(path, _, Change::Delete(at)), Some((p, i))) = (&t.work, key)
            && path == p
        {
            return self.docs[path]
                .rows
                .iter()
                .any(|r| r.request() == Some(*i) && r.at.starts_with(at));
        }
        false
    }
    pub(super) fn working(&self) -> bool {
        self.ops.task.is_some()
    }
    pub(super) fn submit(&mut self, ctx: &Context, work: Work, target: Target) -> bool {
        if self.working() {
            self.error = Some("Finish the pending collection operation first.".into());
            return false;
        }
        if let Work::Create(p, ..) = &work
            && (self.docs.contains_key(p) || self.global.iter().any(|e| e.path == *p))
        {
            self.error = Some("Choose a separate file outside the open collections.".into());
            return false;
        }
        let paths = work.paths();
        for p in &paths {
            let Some(f) = self.docs.get(p) else {
                self.error = Some("Reopen the collection first.".into());
                return false;
            };
            if matches!(work, Work::Edit(..)) && f.disk.is_some() {
                self.error = Some("Resolve the disk conflict first.".into());
                return false;
            }
        }
        for p in paths {
            if let Some(f) = self.docs.get_mut(&p) {
                f.reserved = true;
            }
        }
        self.ops.task = Some(Transaction {
            work,
            target,
            result: None,
        });
        self.advance(ctx);
        self.wake();
        true
    }
    fn advance(&mut self, ctx: &Context) {
        let Some(mut task) = self.ops.task.take() else {
            return;
        };
        let paths = task.work.paths();
        if task.result.is_none() {
            if paths.iter().any(|p| self.docs[p].writing()) {
                self.ops.task = Some(task);
                return;
            }
            let snapshots = paths
                .iter()
                .map(|p| (p.clone(), self.docs[p].snapshot()))
                .collect::<HashMap<_, _>>();
            let work = task.work.clone();
            task.result = Some(Job::blocking(ctx, move || match work {
                Work::Edit(src, dst, op) => {
                    structure::commit(&snapshots[&src], dst.as_ref().map(|p| &snapshots[p]), &op)
                }
                Work::Restore(p, disk) => {
                    structure::recover(&snapshots[&p], &disk).map(|d| vec![d])
                }
                Work::Create(p, request, source) => {
                    let doc = structure::create(
                        &p,
                        request.as_ref().map(|(n, d)| (n.as_str(), d)),
                        source.as_ref().map(|p| &snapshots[p]),
                    )?;
                    Ok(vec![Revision {
                        origins: vec![None; doc.entries.len()],
                        doc,
                    }])
                }
            }));
        }
        let Some(result) = done(&mut task.result) else {
            self.ops.task = Some(task);
            return;
        };
        let mut deferred = vec![];
        for p in &paths {
            if let Some(f) = self.docs.get_mut(p) {
                f.reserved = false;
                if std::mem::take(&mut f.deferred) {
                    deferred.push(p.clone())
                }
            }
        }
        match result {
            Ok(revisions) => {
                if revisions.len() == 2 && !deferred.is_empty() {
                    deferred = paths;
                }
                let created = matches!(task.work, Work::Create(..));
                let select = matches!(
                    task.work,
                    Work::Edit(_, _, Change::Insert(_, _, Some(_))) | Work::Create(_, Some(_), _)
                );
                self.install(ctx, revisions, task.target, created, select);
            }
            Err(e) => {
                if e.starts_with("Move incomplete") {
                    self.ops.incomplete = Some(e.clone())
                }
                let msg = match &task.work {
                    Work::Edit(_, _, Change::Delete(_)) => format!("Deletion rolled back. {e}"),
                    Work::Edit(p, None, _) if task.target.tab.is_none() => {
                        if let Some(f) = self.docs.get_mut(p) {
                            f.structural_error = true;
                            f.failure = Some(e.clone())
                        }
                        self.ops.retry = Some(task.work.clone());
                        format!("Not saved · {e}")
                    }
                    _ => e,
                };
                self.error = Some(msg);
            }
        }
        {
            for p in deferred {
                if let Some(f) = self.docs.get_mut(&p) {
                    f.save(ctx)
                }
            }
        }
        self.ops.rescan = true;
        self.wake();
    }
    fn install(
        &mut self,
        ctx: &Context,
        revisions: Vec<Revision>,
        target: Target,
        created: bool,
        select: bool,
    ) {
        let mut update = Update {
            keys: HashMap::new(),
            new: None,
            created: None,
            target,
        };
        let mut old = HashMap::new();
        for r in &revisions {
            let path = &r.doc.path;
            if let Some(f) = self.docs.remove(path) {
                for i in f.edits.keys() {
                    update.keys.insert((path.clone(), *i), None);
                }
                old.insert(path.clone(), f);
            }
        }
        let mut persist = false;
        for r in revisions {
            let path = r.doc.path.clone();
            let mut file = Collection::new(r.doc);
            if created {
                self.add(
                    Reference {
                        path: path.clone(),
                        name: file.doc.name.clone(),
                        missing: false,
                        openapi: file.doc.is_openapi(),
                    },
                    ctx,
                );
                update.created = Some(path.clone());
            }
            if let Some(entry) = self.global.iter_mut().find(|e| e.path == path) {
                persist |= entry.name != file.doc.name;
                entry.name = file.doc.name.clone();
                entry.missing = false;
            }
            for (i, key) in r.origins.into_iter().enumerate() {
                if let Some(key) = key {
                    if let Some(draft) = old.get_mut(&key.0).and_then(|f| f.edits.remove(&key.1)) {
                        file.edits.insert(i, draft);
                        update.keys.insert(key, Some((path.clone(), i)));
                    }
                } else if select {
                    update.new = Some((path.clone(), i));
                    file.select(i)
                }
            }
            self.docs.insert(path, file);
        }
        if persist {
            self.persist(ctx)
        }
        let update = Arc::new(update);
        for (&id, v) in &mut self.views {
            v.remap(&update);
            if id == update.target.window {
                if let Some(k) = &update.new {
                    v.keys.push(k.clone());
                }
                if let Some(p) = &update.created {
                    v.expanded.insert(p.clone());
                }
            }
            v.updates.push(update.clone());
        }
        if self.ops.retry.as_ref().is_some_and(|op| {
            op.paths()
                .iter()
                .any(|p| self.docs.get(p).is_none_or(|f| !f.structural_error))
        }) {
            self.ops.retry = None;
        }
        self.ops.epoch += 1;
        self.wake();
    }
    pub(super) fn reload(&mut self, ctx: &Context, p: &Path) {
        let Some(f) = self.docs.get(p) else { return };
        if f.saving() {
            return;
        }
        if let Some(Disk::Changed(doc)) = &f.disk {
            let origins = structure::reload(&f.doc, doc);
            let doc = doc.clone();
            self.install_arc(ctx, doc, origins);
        }
    }
    fn install_arc(&mut self, ctx: &Context, doc: Arc<Document>, origins: Vec<Option<RequestKey>>) {
        let path = doc.path.clone();
        let mut update = Update {
            keys: HashMap::new(),
            new: None,
            created: None,
            target: Target::default(),
        };
        let Some(old) = self.docs.remove(&path) else {
            return;
        };
        for id in old.edits.keys() {
            update.keys.insert((path.clone(), *id), None);
        }
        let mut f = Collection::from_arc(doc);
        for (i, k) in origins.into_iter().enumerate() {
            if let Some(k) = k
                && update.keys.contains_key(&k)
            {
                f.select(i);
                update.keys.insert(k, Some((path.clone(), i)));
            }
        }
        if let Some(entry) = self.global.iter_mut().find(|e| e.path == path) {
            entry.missing = false;
            entry.name = f.doc.name.clone();
            self.persist(ctx);
        }
        self.docs.insert(path, f);
        let update = Arc::new(update);
        for v in self.views.values_mut() {
            v.remap(&update);
            v.updates.push(update.clone());
        }
        if self.ops.retry.as_ref().is_some_and(|op| {
            op.paths()
                .iter()
                .any(|p| self.docs.get(p).is_none_or(|f| !f.structural_error))
        }) {
            self.ops.retry = None;
        }
        self.ops.epoch += 1;
        self.wake();
    }
    pub(super) fn rescan(&mut self) {
        self.ops.rescan = true;
    }
    pub(super) fn operations(&mut self, ctx: &Context) {
        self.advance(ctx);
        if self.docs.is_empty() {
            if let Some(w) = &mut self.ops.monitor {
                w.update(&self.docs, ctx);
            }
            self.ops.checks.clear();
            return;
        }
        if self.ops.monitor.is_none() {
            self.ops.monitor = Some(Monitor::new());
        }
        let Some(monitor) = self.ops.monitor.as_mut() else {
            return;
        };
        if monitor.update(&self.docs, ctx) {
            self.ops.rescan = true;
        }
        let mut finished = vec![];
        self.ops.checks.retain(|p, (doc, job)| {
            if let Ok(result) = job.result.try_recv() {
                finished.push((p.clone(), doc.clone(), result));
                false
            } else {
                true
            }
        });
        for (p, doc, disk) in finished {
            let Some(f) = self.docs.get_mut(&p) else {
                continue;
            };
            if !Arc::ptr_eq(&f.doc, &doc) || f.saving() {
                self.ops.rescan = !f.saving();
                continue;
            }
            if let Some(entry) = self.global.iter_mut().find(|e| e.path == p) {
                entry.missing = matches!(disk, Some(Disk::Missing))
            }
            let was = f.disk.is_some();
            f.disk = disk;
            if f.disk.is_some() || was {
                f.generation += 1;
                f.failure = f
                    .disk
                    .as_ref()
                    .map(|d| match d {
                        Disk::Missing => "File missing".into(),
                        Disk::Changed(_) => "File changed on disk".into(),
                        Disk::Invalid(e) => e.clone(),
                    })
                    .or_else(|| {
                        f.structural_error
                            .then(|| "Structural change pending".into())
                    });
                if !f.dirty()
                    && matches!(f.disk, Some(Disk::Changed(_)))
                    && !f.structural_error
                    && !self.working()
                {
                    self.reload(ctx, &p);
                }
                self.wake();
            }
        }
        if self.ops.checks.is_empty() && std::mem::take(&mut self.ops.rescan) {
            for (p, f) in &self.docs {
                if self.ops.checks.contains_key(p) || f.saving() {
                    continue;
                }
                let doc = f.doc.clone();
                self.ops.checks.insert(
                    p.clone(),
                    (
                        doc.clone(),
                        Job::spawn(ctx, async move {
                            tokio::task::spawn_blocking(move || structure::inspect(&doc))
                                .await
                                .unwrap_or_else(|e| Some(Disk::Invalid(e.to_string())))
                        }),
                    ),
                );
            }
        }
    }
}

struct Monitor {
    files: HashSet<PathBuf>,
    signal: Arc<std::sync::Mutex<Option<Context>>>,
    send: std::sync::mpsc::Sender<HashSet<PathBuf>>,
    changed: std::sync::mpsc::Receiver<()>,
}
impl Monitor {
    fn new() -> Self {
        use notify::Watcher;
        let (send, recv) = std::sync::mpsc::channel::<HashSet<PathBuf>>();
        let (tx, changed) = sync_channel(1);
        let signal = Arc::new(std::sync::Mutex::new(None::<Context>));
        let wake = signal.clone();
        let _ = std::thread::Builder::new()
            .name("collection watch".into())
            .spawn(move || {
                let names = Arc::new(std::sync::Mutex::new(HashSet::<std::ffi::OsString>::new()));
                let watch_names = names.clone();
                let notify = move || {
                    if tx.try_send(()).is_ok() {
                        let context = wake.lock().ok().and_then(|guard| guard.clone());
                        if let Some(ctx) = context {
                            ctx.request_repaint();
                        }
                    }
                };
                let ready = notify.clone();
                let Ok(mut watcher) =
                    notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
                        if event.is_ok_and(|e| {
                            !e.kind.is_access()
                                && (e.paths.is_empty()
                                    || e.paths.iter().any(|p| {
                                        p.file_name().is_some_and(|n| {
                                            watch_names.lock().is_ok_and(|set| set.contains(n))
                                        })
                                    }))
                        }) {
                            notify();
                        }
                    })
                else {
                    return;
                };
                #[cfg(feature = "review")]
                let _watcher = review::Active::new(&review::WATCHERS);
                let mut active = HashSet::<PathBuf>::new();
                for files in recv {
                    if let Ok(mut set) = names.lock() {
                        *set = files
                            .iter()
                            .filter_map(|p| p.file_name().map(ToOwned::to_owned))
                            .collect();
                    }
                    let dirs = files
                        .iter()
                        .filter_map(|p| p.parent().map(Path::to_owned))
                        .collect::<HashSet<_>>();
                    for p in active.difference(&dirs) {
                        let _ = watcher.unwatch(p);
                    }
                    for p in dirs.difference(&active) {
                        let _ = watcher.watch(p, notify::RecursiveMode::NonRecursive);
                    }
                    if !dirs.is_empty() {
                        ready();
                    }
                    #[cfg(feature = "review")]
                    review::DIRS.store(dirs.len() as u64, Ordering::Relaxed);
                    active = dirs;
                }
            });
        Self {
            signal,
            files: Default::default(),
            send,
            changed,
        }
    }
    fn update(&mut self, docs: &HashMap<PathBuf, Collection>, ctx: &Context) -> bool {
        if self.files.len() != docs.len() || docs.keys().any(|p| !self.files.contains(p)) {
            self.files = docs.keys().cloned().collect();
            if let Ok(mut signal) = self.signal.lock() {
                *signal = (!docs.is_empty()).then(|| ctx.clone());
            }
            let _ = self.send.send(self.files.clone());
        }
        self.changed.try_recv().is_ok()
    }
}
impl Desktop {
    pub(super) fn updates(&mut self, s: &mut Store, ctx: &Context) {
        let Some(binding) = s.views.get_mut(&self.id) else {
            return;
        };
        let changes = std::mem::take(&mut binding.updates);
        if changes.is_empty() {
            return;
        }
        self.collapsed.clear();
        self.prompt = None;
        self.organize.edit = None;
        self.organize.selected = None;
        if matches!(
            self.organize.dialog,
            Some(super::organize::Dialog::Delete(..) | super::organize::Dialog::Resolve(..))
        ) {
            self.organize.dialog = None;
            self.message = Some("The tree changed. Select the item again.".into());
        }
        if let Some(super::organize::Dialog::Save { parent, .. }) = &mut self.organize.dialog {
            parent.clear();
        }
        egui::DragAndDrop::clear_payload(ctx);
        for update in changes {
            let active = self.tabs[self.current].id;
            self.tabs.retain_mut(|tab| {
                if let Some(key) = tab.key.as_ref().and_then(|k| update.keys.get(k)) {
                    if key.is_none() {
                        return false;
                    }
                    tab.key = key.clone();
                }
                true
            });
            if self.tabs.is_empty() {
                self.tabs.push(Tab::temporary());
            }
            self.current = self.tabs.iter().position(|t| t.id == active).unwrap_or(0);
            if update.target.window == self.id {
                if let Some(path) = &update.created {
                    self.expanded.insert(path.clone());
                    self.local_active = false;
                    self.hidden = false;
                    self.organize
                        .rename(path.clone(), vec![], s.docs[path].doc.name.clone());
                }
                if let Some((path, id)) = &update.new {
                    self.expanded.insert(path.clone());
                    if let Some(i) = self
                        .tabs
                        .iter()
                        .position(|t| Some(t.id) == update.target.tab)
                    {
                        self.tabs[i].key = Some((path.clone(), *id));
                        if update.target.close {
                            self.remove_tab_view(i);
                            self.quit = update.target.quit;
                        }
                    } else if update.target.tab.is_none() {
                        self.select(path, *id, s, ctx)
                    }
                }
            }
        }
        for tab in &mut self.tabs {
            if let Some((p, i)) = &tab.key
                && let Some(f) = s.docs.get(p)
            {
                tab.trail = f.trail(*i);
            }
        }
        self.bind(ctx, s);
        ctx.request_repaint();
    }
}

#[tokio::test]
async fn beta3_save_close_preserves_active_tab() {
    let mut app = Desktop::default();
    let mut store = Store::default();
    let ctx = Context::default();
    app.tabs = (0..4).map(|_| Tab::temporary()).collect();
    app.current = 2;
    let active = app.tabs[2].id;
    app.bind(&ctx, &mut store);
    store.views.get_mut(&app.id).unwrap().updates.push(
        Update {
            keys: HashMap::new(),
            new: Some(("collection.json".into(), 0)),
            created: None,
            target: Target {
                window: app.id,
                tab: Some(app.tabs[0].id),
                close: true,
                quit: false,
            },
        }
        .into(),
    );
    app.updates(&mut store, &ctx);
    assert_eq!(app.tabs.len(), 3);
    assert_eq!(app.tabs[app.current].id, active);
}
