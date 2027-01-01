use egui::*;
pub mod appearance;
mod editor;
mod find;
pub(crate) mod logbook;
mod response;
mod settings;
mod socket;
pub mod style;
mod updates;
mod vault;
use packetkite::{
    request::Draft,
    transport::{self, Reply},
};
use std::sync::mpsc::{Receiver, sync_channel};
use style::{PAD, colors, heading};
use tokio::task::JoinHandle;

mod auth_ui;
mod body_ui;
mod bytes_ui;
mod collection;
#[cfg(feature = "review")]
mod exercise;
mod inspect;
mod inspector;
mod raw;
#[cfg(feature = "review")]
pub mod review;
mod selection;
mod tls_ui;
mod viewer;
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
pub(crate) mod session;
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
    socket: socket::PanelState,
    recording: Option<logbook::Ticket>,
    viewer: viewer::Viewer,
    progress: packetkite::body::wire::Progress,
    tls_controls: tls_ui::Controls,
    inspector: inspector::Inspector,
    pool: transport::Pool,
    id: u64,
    inbox: Option<vault::Inbox>,
    prompt: Option<vault::Prompt>,
    key: Option<RequestKey>,
    trail: String,
    draft: Draft,
    active: Option<Job<Result<Reply, String>>>,
    reply: Option<Result<std::sync::Arc<Reply>, String>>,
    previous: Option<session::Body>,
    reading: Option<Job<Result<std::sync::Arc<Reply>, String>>>,
    pending: Option<session::Link>,
    settings: Option<PathBuf>,
    panel: settings::PanelState,
    unavailable: bool,
    response_view: response::View,
    page: usize,
    started: bool,
    save_as: bool,
}
impl Tab {
    fn temporary() -> Self {
        Self {
            id: unique(),
            ..Default::default()
        }
    }
    fn dispatch(&mut self, ctx: &Context, mut target: Option<(&mut Collection, usize)>) {
        self.viewer = Default::default();
        self.inspector = Default::default();
        self.previous = None;
        self.reading = None;
        self.reply = None;
        self.page = 0;
        self.response_view = Default::default();
        let plan = match target.as_mut() {
            Some((f, id)) => f.plan(*id),
            None => packetkite::access::Pending::capture(&self.draft, &Default::default(), &[]),
        };
        match plan {
            Ok(plan) => {
                self.start_access(ctx, plan, target.as_ref().map(|(f, _)| &**f));
                if let Some((f, _)) = target {
                    f.save(ctx)
                }
            }
            Err(e) => {
                self.tls_controls.download = false;
                self.reply = Some(Err(e))
            }
        }
    }
    fn editor(
        &mut self,
        ui: &mut Ui,
        store: &mut Store,
        modal: bool,
        layout: &mut session::Layout,
        check_after: &mut Option<std::time::Instant>,
        logbook: &mut logbook::PanelState,
    ) {
        let ctx = ui.ctx().clone();
        if let Some((path, id)) = &self.key
            && let Some(file) = store.docs.get_mut(path)
            && file.edits.get(id).is_some_and(|d| d.socket.is_some())
        {
            let generation = file.generation;
            self.socket_editor(ui, file, *id, modal);
            if generation != file.generation {
                store.wake()
            }
            return;
        }
        let popup = Popup::is_any_open(&ctx) || modal;
        let shortcut = !popup && ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Enter));
        let c = colors(ui);
        let side = layout.side && ui.available_width() >= 680.;
        if layout.side && !side {
            ui.weak("Stacked to fit. Hide the sidebar or widen the window for side by side.");
        }
        let space = if side {
            ui.available_width()
        } else {
            ui.available_height()
        };
        let ratio = &mut layout.ratios[usize::from(side)];
        let min = if side { 400. } else { 200. };
        let limit = (space - if side { 265. } else { 170. }).max(min);
        let panel = if side {
            Panel::left("request-horizontal")
        } else {
            Panel::top("request-vertical")
        }
        .frame(style::frame(c.paper, PAD, 8))
        .default_size((space * *ratio).clamp(min, limit))
        .size_range(min..=limit)
        .resizable(true)
        .show(ui, |ui| {
            if side {
                ui.set_min_width(ui.available_width())
            } else {
                ui.set_min_height(ui.available_height())
            }
            let busy = self.active.is_some();
            let mut file = self
                .key
                .as_ref()
                .and_then(|(p, i)| store.docs.get_mut(p).map(|f| (f, *i)));
            let before = file.as_ref().map(|(f, _)| f.generation);
            let send = if let Some((f, id)) = file.as_mut() {
                f.edit(ui, *id, busy, &self.trail, &mut self.tls_controls)
            } else {
                ui.label(heading("New request"));
                ui.add_space(4.);
                self.tls_controls.vault.get_or_insert_with(Default::default);
                let (send, save, changed) = editor::editor(
                    ui,
                    &mut self.draft,
                    !self.started,
                    busy,
                    None,
                    None,
                    &mut self.tls_controls,
                );
                if changed {
                    *check_after =
                        Some(std::time::Instant::now() + std::time::Duration::from_millis(600));
                    ctx.request_repaint_after(std::time::Duration::from_millis(605));
                }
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
                self.recording = logbook.ticket();
                self.dispatch(&ctx, file.take());
                self.recording = None;
            }
            if let Some((p, _)) = &self.key
                && store.docs.get(p).map(|f| f.generation) != before
            {
                store.wake()
            }
        });
        let rect = panel.response.rect;
        *ratio =
            ((if side { rect.width() } else { rect.height() }) / space.max(1.)).clamp(0.1, 0.9);
        let grip = if side {
            Rect::from_center_size(rect.right_center(), vec2(4., 34.))
        } else {
            Rect::from_center_size(rect.center_bottom(), vec2(34., 4.))
        };
        CentralPanel::default()
            .frame(style::frame(c.paper, PAD, 2))
            .show(ui, |ui| self.result(ui));
        ui.painter().rect_filled(grip, 2., c.border);
    }
}

type Picker = Job<Result<Option<Command>, String>>;
pub(crate) struct Desktop {
    logbook: logbook::PanelState,
    pub(crate) id: u64,
    pub(crate) session: session::State,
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
    search: find::Search,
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
            logbook: Default::default(),
            session: Default::default(),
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
            search: Default::default(),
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
                    {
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
            expanded: self
                .expanded
                .iter()
                .cloned()
                .chain(self.tabs.iter().filter_map(|t| {
                    t.pending
                        .as_ref()
                        .map(|l| l.path.clone())
                        .or_else(|| t.settings.clone())
                }))
                .collect(),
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
        for (i, tab) in self.tabs.iter_mut().enumerate() {
            if i != self.current {
                tab.viewer.inactive()
            }
            if let Some(reply) = done(&mut tab.active) {
                tab.progress = Default::default();
                tab.reply = Some(reply.map(std::sync::Arc::new))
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
        if self.opening.is_none()
            && !self.closing
            && let Some(path) =
                ctx.input(|i| i.raw.dropped_files.first().map(|f| f.path().to_owned()))
        {
            self.opening = Some(Job::blocking(&ctx, move || Command::path(&path).map(Some)))
        }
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
        self.session_poll(&ctx, &mut store);
        if self.session.saving.is_some() || self.closing {
            if self.closing {
                self.closed = true;
                ctx.send_viewport_cmd(ViewportCommand::Close);
            } else {
                if ctx.input(|i| i.viewport().close_requested()) {
                    ctx.send_viewport_cmd(ViewportCommand::CancelClose)
                }
                CentralPanel::default().show(ui, |ui| {
                    ui.centered_and_justified(|ui| ui.label("Saving session…"));
                });
            }
            return;
        }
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
        if store.index_ready() {
            self.expanded
                .retain(|p| store.global.iter().chain(&self.local).any(|e| e.path == *p));
        }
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
            self.quit = !self.session.privacy
                && !self.tabs.iter().any(|t| t.prompt.is_some())
                && !store.working()
                && !self.organize.modal();
        }
        let c = colors(ui);
        let asking = self.tabs.iter_mut().any(|t| t.ask(&ctx));
        if asking {
            ui.disable();
        }
        let had_popup = asking
            || self.session.privacy
            || Popup::is_any_open(&ctx)
            || self.about
            || self.prompt.is_some()
            || self.organize.modal()
            || self.session.failure.is_some();
        if !Popup::is_any_open(&ctx)
            && self.about
            && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape))
        {
            self.about = false;
        } else if !had_popup
            && self.organize.searching
            && !self.hidden
            && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape))
        {
            self.organize.searching = false;
            self.organize.filter.clear();
        }
        self.toolbar(ui, &mut store);
        store.updates.request(&ctx, false);
        if store.updates.poll() {
            store.wake()
        }
        store.updates.show(ui);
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
                    ui.label(if self.tabs[self.current].socket.channel.is_some() {
                        "WebSocket"
                    } else if self.tabs[self.current].active.is_some() {
                        "Sending…"
                    } else {
                        "Ready"
                    });
                    ui.separator();
                    ui.label("Direct connection");
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let t = &self.tabs[self.current];
                        let d = t
                            .key
                            .as_ref()
                            .and_then(|(p, id)| store.docs.get(p)?.edits.get(id))
                            .unwrap_or(&t.draft);
                        if t.settings.is_none() && d.socket.is_none() {
                            ui.label(if !d.redirects {
                                "Redirects off"
                            } else if matches!(d.method.as_str(), "GET" | "HEAD")
                                && !d.has_active_body()
                            {
                                "Redirects on"
                            } else {
                                "Redirects require review"
                            })
                            .on_hover_text("Change redirect behavior in the request Settings tab.");
                        }
                    });
                });
            });
        self.logbook.show(ui);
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
        self.size_warning(&ctx, &store);
        if self.session.oversized {
            ui.colored_label(
                ui.visuals().warn_fg_color,
                "Open drafts cannot be restored within 16 MiB. Save or export before quitting.",
            );
        }
        self.tab_bar(ui, &mut store);
        if !asking {
            self.confirm(&ctx, &mut store);
        }
        let modal = had_popup
            || self.prompt.is_some()
            || self.organize.modal()
            || self.session.failure.is_some()
            || self.session.saving.is_some();
        let tab = &mut self.tabs[self.current];
        let frozen = store.frozen(tab.id, tab.key.as_ref());
        ui.push_id(tab.id, |ui| {
            if frozen || self.session.saving.is_some() {
                ui.disable()
            }
            if let Some(path) = tab.settings.as_ref().or_else(||tab.pending.as_ref().map(|l|&l.path)) {
                let show_settings = tab.settings.is_some();
                CentralPanel::default().frame(style::frame(c.paper,24,20)).show(ui,|ui|{
                    if show_settings && store.docs.contains_key(path) {
                        if tab.panel.show(ui,path,&mut store,&self.local) {
                            self.expanded.insert(path.clone());
                            self.hidden=false;
                            self.local_active = !store.global.iter().any(|e|e.path==*path);
                            self.organize.rename(path.clone(),vec![],store.docs[path].doc.name.clone());
                            ctx.request_repaint();
                        }
                    } else if store.loading(path) || !tab.unavailable {
                        ui.spinner();
                        ui.label("Opening collection…");
                    } else {
                        ui.heading(if show_settings {"Collection unavailable"} else {"Request unavailable"});
                        ui.label("The file is missing, changed or ambiguous. Select the item again to open it safely.");
                        ui.label(path.display().to_string());
                        if ui.button("Retry").clicked() {
                            tab.unavailable=false;
                            ctx.request_repaint();
                        }
                    }
                });
            } else {
                tab.editor(ui, &mut store, modal || frozen,&mut self.session.layout,&mut self.session.check_after,&mut self.logbook)
            }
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
        let tab = &self.tabs[self.current];
        if self.session.timing && tab.started && store.index_ready() && store.appearance.ready() {
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos();
            let first = *self.session.ready.get_or_insert(now);
            if tab.previous.is_none() || tab.reply.is_some() {
                self.session.timing = false;
                let reads = session::READS.load(Ordering::Relaxed);
                let documents = store.docs.len();
                let lookups = vault::LOOKUPS.load(Ordering::Relaxed);
                if let Some(dir) = self.session.root.clone() {
                    tokio::task::spawn_blocking(move || {
                        use std::io::Write;
                        if let Ok(mut f) =
                            std::fs::File::create_new(dir.with_file_name("startup.csv"))
                        {
                            let _ = writeln!(f, "{first},{now},{reads},{documents},{lookups}");
                        }
                    });
                }
            }
        }
        if self.closing {
            self.closed = true;
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
    }
}
