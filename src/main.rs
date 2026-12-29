#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]
#![deny(unsafe_code)]
mod desktop;
#[cfg(all(feature = "glow", not(feature = "software")))]
mod glow;
mod launch;
#[cfg(feature = "software")]
mod software;
#[cfg(not(any(feature = "glow", feature = "software")))]
compile_error!("Enable glow or software");

use launch::{Command, Ticket};
use std::sync::{Arc, Mutex};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
type Theme = tokio::sync::oneshot::Receiver<std::io::Result<egui::ThemePreference>>;
#[derive(Default)]
struct Inbox {
    commands: Vec<Ticket>,
    notify: Option<Box<dyn Fn() + Send>>,
}
type Bus = Arc<Mutex<Inbox>>;
struct Session {
    shared: desktop::Shared,
    restore: Option<std::result::Result<desktop::session::Snapshot, String>>,
    theme: Option<Theme>,
    #[cfg_attr(not(feature = "review"), allow(dead_code))]
    start: std::time::Instant,
    inbox: Bus,
    viewport: egui::ViewportBuilder,
}
impl Session {
    fn connect(&self, notify: impl Fn() + Send + 'static) {
        if let Ok(mut inbox) = self.inbox.lock() {
            notify();
            inbox.notify = Some(Box::new(notify));
        }
    }
    fn commands(&self) -> Vec<Ticket> {
        self.inbox
            .lock()
            .map(|mut i| std::mem::take(&mut i.commands))
            .unwrap_or_default()
    }
    fn app(&mut self, ctx: &egui::Context, cmd: Command) -> App {
        desktop::style::setup(ctx);
        if let Some(theme) = self.theme.take()
            && let Ok(mut store) = self.shared.lock()
        {
            store.init(ctx, theme);
        }
        let mut inner = desktop::Desktop::new(self.shared.clone());
        if !cfg!(feature = "review") || std::env::var_os("KITE_PROBE").is_none() {
            match desktop::session::root() {
                Ok(path) => inner.session.root = Some(path),
                Err(e) => {
                    inner.session.unavailable = true;
                    inner.message = Some(e)
                }
            }
            if let Some(result) = self.restore.take() {
                inner.session.main = true;
                match result {
                    Ok(snap) => inner.restore(snap),
                    Err(e) => inner.message = Some(format!("Session unavailable · {e}")),
                }
            }
        }
        inner.session.timing = std::env::var_os("PACKETKITE_LOG_READY").is_some();
        inner.open(cmd, ctx);
        #[cfg(feature = "review")]
        let inner = desktop::review::Probe::new(inner, self.start, ctx);
        App { inner }
    }
}
struct App {
    #[cfg(feature = "review")]
    inner: desktop::review::Probe,
    #[cfg(not(feature = "review"))]
    inner: desktop::Desktop,
}
impl App {
    fn window(&mut self) -> &mut desktop::Desktop {
        #[cfg(feature = "review")]
        {
            &mut self.inner.app
        }
        #[cfg(not(feature = "review"))]
        {
            &mut self.inner
        }
    }
    fn input(&mut self, _input: &mut egui::RawInput) {
        #[cfg(feature = "review")]
        self.inner.input(_input);
    }
    fn draw(&mut self, ui: &mut egui::Ui) {
        self.inner.draw(ui)
    }
}
fn acknowledge(msg: &str) {
    if std::env::var_os("PACKETKITE_LAUNCH").is_some() {
        use std::io::Write;
        let _ = writeln!(std::io::stdout(), "{msg}");
    }
}
fn main() -> Result<()> {
    #[cfg(windows)]
    if std::env::args_os()
        .nth(1)
        .is_some_and(|s| s == desktop::logbook::har::PICKER)
    {
        return Ok(desktop::logbook::har::pick_windows()?);
    }
    let result = run();
    if let Err(e) = &result {
        acknowledge(&e.to_string());
    }
    result
}
fn run() -> Result<()> {
    let start = std::time::Instant::now();
    let command = Command::parse()?;
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()?;
    let _guard = runtime.enter();
    let inbox = Bus::default();
    let queue = inbox.clone();
    let _leader = if !cfg!(feature = "review") || std::env::var_os("KITE_PROBE").is_none() {
        let Some(leader) = launch::join(&launch::directory()?, &command, move |ticket| {
            if let Ok(mut inbox) = queue.lock() {
                inbox.commands.push(ticket);
                if let Some(f) = &inbox.notify {
                    f();
                }
            }
        })?
        else {
            acknowledge("ready");
            return Ok(());
        };
        Some(leader)
    } else {
        None
    };
    let theme = (!cfg!(feature = "review") || std::env::var_os("KITE_PROBE").is_none())
        .then(desktop::appearance::Appearance::preload);
    #[cfg(feature = "review")]
    let size = desktop::review::size();
    #[cfg(not(feature = "review"))]
    let size = [1280., 800.];
    let viewport = egui::ViewportBuilder::default()
        .with_title("PacketKite")
        .with_active(!cfg!(feature = "review"))
        .with_clamp_size_to_monitor_size(!cfg!(feature = "review"))
        .with_icon(desktop::style::icon())
        .with_inner_size(size)
        .with_min_inner_size([820., 520.]);
    let restore = (matches!(command, Command::Global)
        && (!cfg!(feature = "review") || std::env::var_os("KITE_PROBE").is_none()))
    .then(|| desktop::session::root().and_then(|p| desktop::session::read(&p)));
    let mut viewport = viewport;
    if let Some(Ok(snap)) = &restore {
        if let Some([w, h]) = snap.layout.size {
            viewport = viewport.with_inner_size([w.clamp(820., 4096.), h.clamp(520., 2160.)])
        }
        if let Some(pos) = snap.layout.position {
            viewport = viewport.with_position(pos)
        }
    }
    let session = Session {
        restore,
        shared: Default::default(),
        theme,
        start,
        inbox,
        viewport,
    };
    #[cfg(feature = "software")]
    {
        #[cfg(feature = "review")]
        desktop::review::sample(&session.shared)?;
        software::run(session, command)?;
    }
    #[cfg(all(feature = "glow", not(feature = "software")))]
    glow::run(session, command)?;
    Ok(())
}
