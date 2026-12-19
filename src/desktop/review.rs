//! Opt-in release probes only. Never activate the window or inject system input.
use super::{Collection, Desktop, Document};
use std::io::{Read, Write};

fn scale() -> f32 {
    std::env::var("KITE_SCALE")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(1.)
}
pub fn size() -> [f32; 2] {
    let s = scale();
    if std::env::var_os("KITE_TALL").is_some() {
        return [1280. * s, 832. * s];
    }
    if std::env::var_os("KITE_SMALL").is_some() {
        [1024. * s, 700. * s]
    } else {
        [1280. * s, 800. * s]
    }
}
fn write_png(image: &egui::ColorImage) -> Result<(), Box<dyn std::error::Error>> {
    let file = std::fs::File::create(".local/capture.png")?;
    let mut encoder = png::Encoder::new(file, image.width() as u32, image.height() as u32);
    encoder.set_color(png::ColorType::Rgba);
    let mut writer = encoder.write_header()?;
    writer.write_image_data(image.as_raw())?;
    writer.finish()?;
    Ok(())
}
fn fixture(app: &mut Desktop, ctx: &egui::Context, mode: &str) -> tempfile::TempDir {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port().to_string();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("devices.json");
    let source = include_str!("../../fixtures/postman/roundtrip.json").replace("18080", &port);
    std::fs::write(&path, &source).unwrap();
    let mut file = Collection::new(Document::open(&path).unwrap());
    file.select(Some(0));
    file.edits.get_mut(&0).unwrap().headers[0].value = "walter-02".into();
    if mode == "conflict" {
        std::fs::write(&path, "external").unwrap();
    }
    app.file = Some(file);
    std::thread::spawn(move || {
        let (mut socket, _) = listener.accept().unwrap();
        let mut buf = [0; 4096];
        let n = socket.read(&mut buf).unwrap();
        assert!(String::from_utf8_lossy(&buf[..n]).contains("walter-02"));
        let body = "{\n  \"devices\": [\n    {\n      \"id\": \"walter-02\",\n      \"name\": \"Weather station\",\n      \"online\": true,\n      \"battery_mv\": 4120\n    }\n  ],\n  \"total\": 1\n}";
        write!(
            socket,
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        )
        .unwrap();
    });
    app.dispatch(ctx);
    dir
}
use eframe::egui;
use std::time::{Duration, Instant};
pub struct Probe {
    app: Desktop,
    _temp: Option<tempfile::TempDir>,
    start: Instant,
    mode: String,
    first: Option<u128>,
    reported: bool,
}
impl Probe {
    pub fn new(mut app: Desktop, start: Instant, ctx: &egui::Context) -> Self {
        let mode = std::env::var("KITE_PROBE").unwrap_or_default();
        let mut temp = None;
        if matches!(mode.as_str(), "launch" | "populated" | "conflict") {
            ctx.set_pixels_per_point(scale());
            ctx.set_theme(if std::env::var_os("KITE_DARK").is_some() {
                egui::Theme::Dark
            } else {
                egui::Theme::Light
            });
            if mode != "launch" {
                temp = Some(fixture(&mut app, ctx, &mode));
            }
        }
        Self {
            app,
            _temp: temp,
            start,
            mode,
            first: None,
            reported: false,
        }
    }
}
impl eframe::App for Probe {
    fn raw_input_hook(&mut self, _: &egui::Context, input: &mut egui::RawInput) {
        if self.mode == "launch" {
            input.focused = true;
        }
    }
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        match self.mode.as_str() {
            "empty" => {}
            "label" => {
                ui.label("Renderer baseline");
            }
            _ => self.app.ui(ui, frame),
        }
        if matches!(self.mode.as_str(), "launch" | "populated" | "conflict") {
            if self.reported {
                self.app.closing = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            } else if self.start.elapsed().as_millis() > 950
                && self.app.active.is_none()
                && !self.app.file.as_ref().is_some_and(Collection::saving)
            {
                self.reported = true;
                ctx.request_screenshot(|img| {
                    write_png(&img).unwrap();
                });
            }
            ctx.request_repaint_after(Duration::from_millis(100));
            return;
        }
        let idle = self.mode == "idle";
        if self.first.is_none() {
            if ctx.memory(|m| m.focused().is_some())
                || matches!(self.mode.as_str(), "empty" | "label")
            {
                self.first = Some(self.start.elapsed().as_micros());
            }
            ctx.request_repaint();
        } else if !self.reported && ctx.cumulative_frame_nr() > 0 {
            let elapsed = self.start.elapsed().as_micros();
            self.reported = true;
            println!(
                "{},{},{}",
                self.first.unwrap_or_default(),
                elapsed,
                ctx.pixels_per_point()
            );
            if self.mode == "once" {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            } else {
                ctx.request_repaint_after(Duration::from_secs(if idle { 76 } else { 17 }));
            }
        }
        if self.start.elapsed().as_secs() >= if idle { 76 } else { 17 } {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }
}
