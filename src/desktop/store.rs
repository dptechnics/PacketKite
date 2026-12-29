//! One UI-thread store per process. Workers receive snapshots, never a UI lock.
use super::{Collection, Document, Job, appearance::Appearance};
use egui::{Context, ThemePreference, ViewportId};
use packetkite::catalog::{self, Reference};
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};
pub(crate) type Shared = Arc<Mutex<Store>>;
pub(super) type Key = (PathBuf, usize);
pub(super) struct Binding {
    pub ctx: Context,
    pub viewport: ViewportId,
    pub keys: Vec<Key>,
    pub running: Vec<(Key, tokio::task::AbortHandle)>,
    pub updates: Vec<Arc<super::operations::Update>>,
    pub expanded: HashSet<PathBuf>,
}
#[derive(Default)]
pub(crate) struct Store {
    pub(super) updates: super::updates::Updates,
    pub(super) vault: super::vault::Vault,
    pub(super) jars: HashMap<PathBuf, packetkite::access::SharedJar>,
    pub(super) privacy: super::session::Privacy,
    pub(super) writer_session: super::session::Writer,
    pub(super) ops: super::operations::Operations,
    pub(super) global: Vec<Reference>,
    pub(super) docs: HashMap<PathBuf, Collection>,
    pub(super) views: HashMap<u64, Binding>,
    pub(super) appearance: Appearance,
    pub(super) preference: Option<ThemePreference>,
    pub(super) error: Option<String>,
    index: Option<PathBuf>,
    restoring: Option<Job<Result<Vec<Reference>, String>>>,
    loading: HashMap<PathBuf, Job<Result<Document, String>>>,
    revision: u64,
    writer: Arc<Mutex<u64>>,
    writing: Option<Job<Result<(), String>>>,
}
impl Store {
    pub(crate) fn init(&mut self, ctx: &Context, theme: crate::Theme) {
        self.appearance.attach(ctx, theme);
        self.privacy.load(ctx);
        self.preference = Some(ctx.options(|o| o.theme_preference));
        match super::appearance::config_path() {
            Ok(path) => {
                let path = path.with_file_name("global.json");
                self.index = Some(path.clone());
                self.restoring = Some(Job::blocking(ctx, move || catalog::restore(&path)));
            }
            Err(e) => self.error = Some(e.to_string()),
        }
    }
    pub(super) fn wake(&self) {
        for view in self.views.values() {
            view.ctx.request_repaint_of(view.viewport);
        }
    }
    pub(super) fn other(&self, window: u64, key: &Key) -> bool {
        self.views
            .iter()
            .any(|(id, v)| *id != window && v.keys.contains(key))
    }
    pub(super) fn collect(&mut self) {
        self.docs.retain(|p, c| {
            c.saving()
                || c.dirty()
                || c.structural_error
                || self
                    .views
                    .values()
                    .any(|v| v.expanded.contains(p) || v.keys.iter().any(|(path, _)| path == p))
        });
        // Keep only session state when a collection is no longer in use.
        self.jars.retain(|_, jar| {
            Arc::strong_count(jar) > 1
                || jar.try_lock().map_or(true, |j| {
                    j.disabled || j.store.iter_unexpired().next().is_some()
                })
        });
    }
    pub(super) fn add(&mut self, entry: Reference, ctx: &Context) {
        if let Some(old) = self.global.iter_mut().find(|f| f.path == entry.path) {
            if *old == entry {
                return;
            }
            *old = entry;
        } else {
            self.global.push(entry)
        }
        self.persist(ctx);
    }
    pub(super) fn replace(&mut self, path: &Path, entry: Reference, ctx: &Context) {
        if path != entry.path && self.global.iter().any(|f| f.path == entry.path) {
            self.error = Some("This file is already in Global.".into());
            return;
        }
        if let Some(old) = self.global.iter_mut().find(|f| f.path == path) {
            *old = entry;
            self.persist(ctx)
        }
    }
    pub(super) fn reorder(&mut self, from: &Path, to: &Path, ctx: &Context) {
        if from != to
            && let Some(i) = self.global.iter().position(|f| f.path == from)
            && let Some(j) = self.global.iter().position(|f| f.path == to)
        {
            let item = self.global.remove(i);
            self.global.insert(j, item);
            self.persist(ctx);
        }
    }
    pub(super) fn persist(&mut self, ctx: &Context) {
        self.wake();
        let Some(index) = self.index.clone() else {
            return;
        };
        if self.restoring.is_some() {
            return;
        }
        let files = self.global.clone();
        let writer = self.writer.clone();
        self.revision += 1;
        let revision = self.revision;
        let task = tokio::task::spawn_blocking(move || {
            let mut last = writer
                .lock()
                .map_err(|_| "Global writer interrupted".to_string())?;
            if *last < revision {
                *last = revision;
                catalog::persist(&index, &files)?;
            }
            Ok(())
        });
        self.writing = Some(Job::spawn(ctx, async move {
            task.await.map_err(|e| e.to_string())?
        }));
    }
    pub(super) fn index_ready(&self) -> bool {
        self.restoring.is_none()
    }
    pub(super) fn loading(&self, path: &Path) -> bool {
        self.loading.contains_key(path)
    }
    pub(super) fn load(&mut self, path: &Path, ctx: &Context) {
        if !self.docs.contains_key(path) && !self.loading.contains_key(path) {
            let source = path.to_owned();
            self.loading.insert(
                source.clone(),
                Job::blocking(ctx, move || Document::open(&source)),
            );
        }
    }
    pub(super) fn poll(&mut self, ctx: &Context) {
        if let Some(result) = super::done(&mut self.restoring) {
            match result {
                Ok(mut saved) => {
                    let changed = !self.global.is_empty();
                    for entry in self.global.drain(..) {
                        if let Some(old) = saved.iter_mut().find(|f| f.path == entry.path) {
                            *old = entry
                        } else {
                            saved.push(entry)
                        }
                    }
                    self.global = saved;
                    if changed {
                        self.persist(ctx)
                    }
                }
                Err(e) => {
                    self.index = None;
                    self.error = Some(format!(
                        "Global index unavailable. Changes are temporary. {e}"
                    ))
                }
            }
            self.wake()
        }
        if let Some(Err(e)) = super::done(&mut self.writing) {
            self.error = Some(format!("Global list not saved · {e}"));
            self.wake()
        }
        let mut changed = false;
        self.loading.retain(|p, j| {
            if let Ok(result) = j.result.try_recv() {
                match result {
                    Ok(doc) => {
                        self.docs
                            .entry(p.clone())
                            .or_insert_with(|| Collection::new(doc));
                    }
                    Err(e) => {
                        if let Some(item) = self.global.iter_mut().find(|f| f.path == *p) {
                            item.missing = true;
                        }
                        self.error = Some(format!("{} · {e}", p.display()));
                    }
                }
                changed = true;
                false
            } else {
                true
            }
        });
        for f in self.docs.values_mut() {
            let revision = f.generation;
            f.poll(ctx);
            if revision != f.generation {
                self.ops.rescan = true;
            }
            changed |= revision != f.generation;
        }
        self.operations(ctx);
        for (path, file) in &mut self.docs {
            file.vault = self.vault.clone();
            file.jar = self.jars.entry(path.clone()).or_default().clone();
        }
        if changed {
            self.collect();
            self.wake()
        }
    }
}
