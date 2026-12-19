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

use std::time::{Duration, Instant};
pub struct Probe {
    app: Desktop,
    _temp: Option<tempfile::TempDir>,
    start: Instant,
    mode: String,
    first: Option<u128>,
    reported: bool,
    exercise: super::exercise::Exercise,
    #[cfg(not(feature = "software"))]
    children: Vec<std::sync::Arc<std::sync::Mutex<Desktop>>>,
}
impl Probe {
    pub fn new(mut app: Desktop, start: Instant, ctx: &egui::Context) -> Self {
        let mode = std::env::var("KITE_PROBE").unwrap_or_default();
        let mut temp = None;
        if mode == "tree" {
            temp = Some(super::exercise::tree(&mut app));
        }
        if mode == "selection" {
            app.draft.url = "http://127.0.0.1/Δ/Été/東京".into();
        }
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
            exercise: Default::default(),
            #[cfg(not(feature = "software"))]
            children: Vec::new(),
        }
    }
}
impl Probe {
    pub fn input(&mut self, input: &mut egui::RawInput) {
        if self.mode == "picker" && self.start.elapsed().as_secs() >= 2 && self.first.is_none() {
            input.focused = true;
            input.events.push(egui::Event::Key {
                key: egui::Key::O,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::COMMAND,
            });
            self.first = Some(0);
        }
        self.exercise.input(&self.mode, input);
        if matches!(self.mode.as_str(), "launch" | "typing" | "selection") {
            input.focused = true;
            if self.mode == "selection"
                && self.start.elapsed().as_millis() > 500
                && self.first.is_none()
            {
                input.events.push(egui::Event::Key {
                    key: egui::Key::A,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::COMMAND,
                });
                self.first = Some(0);
            }
        }
    }
    pub fn draw(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        match self.mode.as_str() {
            "empty" => {}
            "label" => {
                ui.label("Renderer baseline");
            }
            _ => self.app.draw(ui),
        }
        if self.mode == "multi" {
            #[cfg(not(feature = "software"))]
            {
                let extra = match self.start.elapsed().as_secs() / 5 {
                    1 => 1,
                    2 => 2,
                    3 => 4,
                    _ => 0,
                };
                self.children.resize_with(extra, Default::default);
                for (i, child) in self.children.iter().enumerate() {
                    let child = child.clone();
                    ctx.show_viewport_deferred(
                        egui::ViewportId::from_hash_of(("review", i)),
                        egui::ViewportBuilder::default()
                            .with_title("PacketKite review")
                            .with_active(false)
                            .with_inner_size([1280., 800.]),
                        move |ui, _| {
                            if let Ok(mut child) = child.lock() {
                                child.draw(ui);
                            }
                        },
                    );
                }
                ctx.request_repaint_after(Duration::from_millis(250));
            }
            return;
        }
        if self.mode == "picker" {
            if self.app.opening.is_some() {
                self.reported = true;
            } else if self.reported {
                assert!(self.app.file.is_none() && self.app.message.is_none());
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            ctx.request_repaint_after(Duration::from_millis(100));
            return;
        }
        if matches!(
            self.mode.as_str(),
            "typing" | "theme" | "tree" | "body" | "resize" | "receive"
        ) {
            self.exercise
                .run(&self.mode, &ctx, &mut self.app, self.start);
            return;
        }
        if matches!(
            self.mode.as_str(),
            "launch" | "populated" | "conflict" | "selection"
        ) {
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
                if std::env::var_os("KITE_TIMING").is_some() {
                    std::fs::write(
                        ".local/m1a/launch.txt",
                        format!("{},{elapsed}", self.first.unwrap_or_default()),
                    )
                    .unwrap();
                }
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
