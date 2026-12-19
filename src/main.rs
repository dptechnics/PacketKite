#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]
#![forbid(unsafe_code)]
mod desktop;
#[cfg(feature = "software")]
mod software;
#[cfg(not(any(feature = "glow", feature = "software")))]
compile_error!("Enable glow or software");

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
type Theme = tokio::sync::oneshot::Receiver<std::io::Result<egui::ThemePreference>>;

struct App {
    #[cfg(feature = "review")]
    inner: desktop::review::Probe,
    #[cfg(not(feature = "review"))]
    inner: desktop::Desktop,
}

impl App {
    fn new(ctx: &egui::Context, theme: Option<Theme>, _start: std::time::Instant) -> Self {
        desktop::style::setup(ctx);
        let mut inner = desktop::Desktop::default();
        if let Some(theme) = theme {
            inner.appearance.attach(ctx, theme);
        }
        #[cfg(feature = "review")]
        let inner = desktop::review::Probe::new(inner, _start, ctx);
        Self { inner }
    }
    fn input(&mut self, _input: &mut egui::RawInput) {
        #[cfg(feature = "review")]
        self.inner.input(_input);
    }
    fn draw(&mut self, ui: &mut egui::Ui) {
        self.inner.draw(ui)
    }
}

#[cfg(all(feature = "glow", not(feature = "software")))]
impl eframe::App for App {
    fn raw_input_hook(&mut self, _: &egui::Context, input: &mut egui::RawInput) {
        self.input(input)
    }
    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        self.draw(ui)
    }
}

fn main() -> Result<()> {
    let start = std::time::Instant::now();
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()?;
    let _guard = runtime.enter();
    let theme = (!cfg!(feature = "review")).then(desktop::appearance::Appearance::preload);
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
    #[cfg(feature = "software")]
    software::run(viewport, theme, start)?;
    #[cfg(all(feature = "glow", not(feature = "software")))]
    eframe::run_native(
        "PacketKite",
        eframe::NativeOptions {
            viewport,
            ..Default::default()
        },
        Box::new(move |cc| Ok(Box::new(App::new(&cc.egui_ctx, theme, start)))),
    )?;
    Ok(())
}
