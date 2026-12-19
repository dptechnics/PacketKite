#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]
#![forbid(unsafe_code)]
mod desktop;
use eframe::egui;
fn main() -> Result<(), Box<dyn std::error::Error>> {
    #[cfg(feature = "review")]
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
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_active(!cfg!(feature = "review"))
            .with_clamp_size_to_monitor_size(!cfg!(feature = "review"))
            .with_icon(desktop::style::icon())
            .with_inner_size(size)
            .with_min_inner_size([820., 520.]),
        ..Default::default()
    };
    eframe::run_native(
        "PacketKite",
        options,
        Box::new(move |cc| {
            desktop::style::setup(&cc.egui_ctx);
            let mut app = desktop::Desktop::default();
            if let Some(theme) = theme {
                app.appearance.attach(&cc.egui_ctx, theme);
            }
            #[cfg(feature = "review")]
            let app = desktop::review::Probe::new(app, start, &cc.egui_ctx);
            Ok(Box::new(app))
        }),
    )?;
    Ok(())
}
