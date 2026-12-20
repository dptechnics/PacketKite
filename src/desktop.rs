use egui::*;
pub mod appearance;
mod editor;
mod response;
pub mod style;
use packetkite::{
    request::Draft,
    transport::{self, Reply},
};
use std::sync::mpsc::{Receiver, sync_channel};
use style::{PAD, colors, heading};
use tokio::task::JoinHandle;

mod collection;
#[cfg(feature = "review")]
mod exercise;
#[cfg(feature = "review")]
pub mod review;
use collection::Collection;
use packetkite::document::Document;

/// A single-use mailbox. Dropping it invalidates stale completions.
struct Job<T> {
    result: Receiver<T>,
    task: JoinHandle<()>,
}
impl<T: Send + 'static> Job<T> {
    fn spawn(ctx: &egui::Context, work: impl Future<Output = T> + Send + 'static) -> Self {
        let ctx = ctx.clone();
        let (tx, result) = sync_channel(1);
        #[cfg(feature = "review")]
        let counter = review::Active::new(&review::JOBS);
        let task = tokio::spawn(async move {
            #[cfg(feature = "review")]
            let _counter = counter;
            let _ = tx.send(work.await);
            ctx.request_repaint();
        });
        Self { result, task }
    }
}
impl<T> Drop for Job<T> {
    fn drop(&mut self) {
        self.task.abort()
    }
}

mod operations;
mod organize;
mod sidebar;
mod store;
mod tabs;
#[cfg(test)]
mod tests;
use crate::launch::Command;
use packetkite::catalog::{self, Reference};
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};
pub(crate) use store::Shared;
use store::{Binding, Key as RequestKey, Store};

fn unique() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}
impl<T: Send + 'static> Job<Result<T, String>> {
    fn blocking(ctx: &Context, work: impl FnOnce() -> Result<T, String> + Send + 'static) -> Self {
        Self::spawn(ctx, async move {
            tokio::task::spawn_blocking(work)
                .await
                .map_err(|e| e.to_string())?
        })
    }
}
fn done<T>(job: &mut Option<Job<T>>) -> Option<T> {
    let value = job.as_ref()?.result.try_recv().ok()?;
    *job = None;
    Some(value)
}

#[derive(Default)]
struct Tab {
    id: u64,
    key: Option<RequestKey>,
    trail: String,
    draft: Draft,
    active: Option<Job<Result<Reply, String>>>,
    reply: Option<Result<Reply, String>>,
    headers: bool,
    page: usize,
    started: bool,
    save_as: bool,
    skip_scripts: bool,
}
impl Tab {
    fn temporary() -> Self {
        Self {
            id: unique(),
            ..Default::default()
        }
    }
    fn dispatch(&mut self, ctx: &Context, mut target: Option<(&mut Collection, usize)>) {
        self.reply = None;
        self.page = 0;
        self.headers = false;
        let plan = match target.as_mut() {
            Some((f, id)) => f.plan(*id, self.skip_scripts),
            None => self.draft.plan(),
        };
        match plan {
            Ok(plan) => {
                self.active = Some(Job::spawn(ctx, transport::send(plan)));
                if let Some((f, _)) = target {
                    f.save(ctx)
                }
            }
            Err(e) => self.reply = Some(Err(e)),
        }
    }
    fn editor(&mut self, ui: &mut Ui, store: &mut Store, modal: bool) {
        let ctx = ui.ctx().clone();
        let popup = Popup::is_any_open(&ctx) || modal;
        let shortcut = !popup && ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Enter));
        let c = colors(ui);
        let limit = (ui.available_height() - 170.).max(204.);
        let panel = Panel::top(Id::unique(("editor", self.id)))
            .frame(style::frame(c.paper, PAD, 8))
            .default_size(if self.key.is_some() { 286. } else { 222. })
            .size_range(200.0..=limit)
            .resizable(true)
            .show(ui, |ui| {
                ui.set_min_height(ui.available_height());
                let busy = self.active.is_some();
                let mut file = self
                    .key
                    .as_ref()
                    .and_then(|(p, i)| store.docs.get_mut(p).map(|f| (f, *i)));
                let before = file.as_ref().map(|(f, _)| f.generation);
                let send = if let Some((f, id)) = file.as_mut() {
                    f.edit(ui, *id, busy, &self.trail, &mut self.skip_scripts)
                } else {
                    ui.label(heading("New request"));
                    ui.add_space(4.);
                    let (send, save, _) =
                        editor::editor(ui, &mut self.draft, !self.started, busy, None);
                    self.save_as = save
                        || (!popup && ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::S)));
                    send
                };
                if !self.started {
                    ctx.request_repaint();
                    self.started = true;
                }
                if busy {
                    if send || (!popup && ctx.input(|i| i.key_pressed(egui::Key::Escape))) {
                        self.active = None;
                        self.reply = Some(Err("Cancelled".into()));
                    }
                } else if send || shortcut {
                    self.dispatch(&ctx, file.take());
                }
                if let Some((p, _)) = &self.key
                    && store.docs.get(p).map(|f| f.generation) != before
                {
                    store.wake()
                }
            });
        let grip = Rect::from_center_size(panel.response.rect.center_bottom(), vec2(34., 4.));
        CentralPanel::default()
            .frame(style::frame(c.paper, PAD, 2))
            .show(ui, |ui| self.result(ui));
        ui.painter().rect_filled(grip, 2., c.border);
    }
}

type Picker = Job<Result<Option<Command>, String>>;
pub(crate) struct Desktop {
    pub(crate) id: u64,
    shared: Shared,
    tabs: Vec<Tab>,
    current: usize,
    pub(crate) directory: Option<PathBuf>,
    local: Vec<Reference>,
    local_active: bool,
    expanded: HashSet<PathBuf>,
    collapsed: HashSet<(PathBuf, usize)>,
    scan: Option<Job<Result<Vec<Reference>, String>>>,
    opening: Option<Picker>,
    locating: Option<PathBuf>,
    pub(crate) message: Option<String>,
    hidden: bool,
    closing: bool,
    prompt: Option<tabs::Prompt>,
    quit: bool,
    organize: organize::Organizer,
    about: bool,
    pub(crate) closed: bool,
    pub(crate) launch: Option<Command>,
}
impl Default for Desktop {
    fn default() -> Self {
        Self {
            id: unique(),
            shared: Shared::default(),
            tabs: vec![Tab::temporary()],
            current: 0,
            directory: None,
            local: Vec::new(),
            local_active: false,
            expanded: Default::default(),
            collapsed: Default::default(),
            scan: None,
            opening: None,
            locating: None,
            message: None,
            hidden: false,
            closing: false,
            prompt: None,
            quit: false,
            organize: Default::default(),
            about: false,
            closed: false,
            launch: None,
        }
    }
}
impl Drop for Desktop {
    fn drop(&mut self) {
        if let Ok(mut store) = self.shared.lock() {
            store.views.remove(&self.id);
            store.collect();
            store.wake();
        }
    }
}
impl Desktop {
    pub(crate) fn new(shared: Shared) -> Self {
        let mut this = Self::default();
        this.shared = shared;
        this
    }
    pub(crate) fn open(&mut self, cmd: Command, ctx: &Context) {
        match cmd {
            Command::Directory(p) => {
                self.directory = Some(p.clone());
                self.local_active = true;
                self.scan = Some(Job::blocking(ctx, move || catalog::scan(&p)));
            }
            Command::File(entry) => {
                self.organize.context = entry.path.parent().map(Path::to_owned);
                self.hidden = false;
                self.local_active = false;
                let shared = self.shared.clone();
                if let Ok(mut store) = shared.lock() {
                    if !entry.openapi {
                        store.load(&entry.path, ctx);
                        self.expanded.insert(entry.path.clone());
                    }
                    self.updates(&mut store, ctx);
                    store.add(entry, ctx);
                    self.bind(ctx, &mut store);
                }
            }
            _ => {}
        }
        ctx.request_repaint();
    }
    fn bind(&self, ctx: &Context, store: &mut Store) {
        let binding = Binding {
            ctx: ctx.clone(),
            viewport: ctx.viewport_id(),
            keys: self.tabs.iter().filter_map(|t| t.key.clone()).collect(),
            expanded: self.expanded.clone(),
            running: vec![],
            updates: store
                .views
                .get_mut(&self.id)
                .map(|v| std::mem::take(&mut v.updates))
                .unwrap_or_default(),
        };
        store.views.insert(self.id, binding);
    }
    fn poll(&mut self, ctx: &Context) {
        for tab in &mut self.tabs {
            if let Some(reply) = done(&mut tab.active) {
                tab.reply = Some(reply)
            }
        }
        if let Some(result) = done(&mut self.scan) {
            match result {
                Ok(list) => self.local = list,
                Err(e) => self.message = Some(e),
            }
        }
        if let Some(result) = done(&mut self.opening) {
            let locating = self.locating.take();
            match result {
                Ok(Some(Command::File(entry))) if locating.is_some() => {
                    if let Some(old) = locating
                        && let Ok(mut store) = self.shared.lock()
                    {
                        store.replace(&old, entry, ctx);
                    }
                }
                Ok(Some(cmd @ Command::Directory(_))) => self.launch = Some(cmd),
                Ok(Some(cmd)) => self.open(cmd, ctx),
                Err(e) => self.message = Some(e),
                _ => {}
            }
        }
    }
    pub(crate) fn draw(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        self.poll(&ctx);
        let shared = self.shared.clone();
        let Ok(mut store) = shared.lock() else {
            ui.label("Workspace unavailable");
            return;
        };
        if store
            .views
            .get(&self.id)
            .is_none_or(|v| v.viewport != ctx.viewport_id())
        {
            self.bind(&ctx, &mut store)
        }
        if ctx.input(|i| {
            i.events
                .iter()
                .any(|e| matches!(e, Event::WindowFocused(true)))
        }) {
            store.rescan()
        }
        store.poll(&ctx);
        self.updates(&mut store, &ctx);
        for f in &mut self.local {
            if let Some(doc) = store.docs.get(&f.path) {
                f.name = doc.doc.name.clone();
                f.missing = matches!(
                    doc.disk,
                    Some(packetkite::document::structure::Disk::Missing)
                );
            }
        }
        self.organizer(&ctx, &mut store);
        self.updates(&mut store, &ctx);
        let before = self.expanded.len();
        self.expanded
            .retain(|p| store.global.iter().chain(&self.local).any(|e| e.path == *p));
        if before != self.expanded.len() {
            self.bind(&ctx, &mut store);
            store.collect();
        }
        if let Some(mode) = store.preference
            && mode != ctx.options(|o| o.theme_preference)
        {
            ctx.set_theme(mode);
        }
        if let Some(err) = store.appearance.poll(&ctx) {
            self.message = Some(err)
        }
        if ctx.input(|i| i.viewport().close_requested()) && !self.closing {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.quit = !store.working() && !self.organize.modal();
        }
        let c = colors(ui);
        self.toolbar(ui, &mut store);
        let mode = ctx.options(|o| o.theme_preference);
        if store.preference != Some(mode) {
            store.preference = Some(mode);
            store.wake();
        }
        Panel::bottom("status")
            .frame(style::frame(c.chrome, PAD, 0))
            .exact_size(28.)
            .show(ui, |ui| {
                ui.horizontal_centered(|ui| {
                    ui.colored_label(c.accent, "●");
                    ui.label(if self.tabs[self.current].active.is_some() {
                        "Sending…"
                    } else {
                        "Ready"
                    });
                    ui.separator();
                    ui.label("Direct connection");
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label("Redirects off");
                    });
                });
            });
        if let Some(msg) = self.message.as_ref().or(store.error.as_ref()) {
            let mut dismiss = false;
            Panel::top("error").show(ui, |ui| {
                ui.horizontal(|ui| {
                    dismiss = ui.button("Dismiss").clicked();
                    ui.colored_label(ui.visuals().error_fg_color, msg);
                });
            });
            if dismiss && self.message.take().is_none() {
                store.error = None;
                store.wake();
            }
        }
        if store.ops.retry.is_some() && !store.working() {
            Panel::top("retry-action").show(ui, |ui| {
                ui.label("Structural change pending");
                if ui.button("Retry structural save").clicked()
                    && let Some(work) = store.ops.retry.clone()
                {
                    store.submit(
                        &ctx,
                        work,
                        operations::Target {
                            window: self.id,
                            ..Default::default()
                        },
                    );
                }
            });
        }

        if !self.hidden {
            self.sidebar(ui, &mut store);
        }
        self.tab_bar(ui, &mut store);
        self.confirm(&ctx, &mut store);
        let modal = self.prompt.is_some() || self.organize.modal();
        let tab = &mut self.tabs[self.current];
        let frozen = store.frozen(tab.id, tab.key.as_ref());
        ui.push_id(tab.id, |ui| {
            if frozen {
                ui.disable()
            }
            tab.editor(ui, &mut store, modal || frozen)
        });
        if std::mem::take(&mut tab.save_as) {
            self.first_save(self.current, false, &store);
            ctx.request_repaint();
        }
        if let Some(view) = store.views.get_mut(&self.id) {
            view.running = self
                .tabs
                .iter()
                .filter_map(|t| Some((t.key.clone()?, t.active.as_ref()?.task.abort_handle())))
                .collect();
        }
        if self.closing {
            self.closed = true;
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
    }
}
