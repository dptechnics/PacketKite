//! Release-only synthetic workloads. No system input, external requests or clipboard calls.
use super::{Collection, Desktop, Document};
use egui::{Context, Event, RawInput, ViewportCommand};
use std::{
    io::{Read, Write},
    time::Instant,
};

#[derive(Default)]
pub(super) struct Exercise {
    begin: Option<Instant>,
    ticks: Vec<u64>,
    last_step: u64,
    sent: bool,
}
pub(super) fn tree(app: &mut Desktop) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("tree.json");
    let mut doc: serde_json::Value =
        serde_json::from_str(include_str!("../../fixtures/postman/roundtrip.json")).unwrap();
    let items = (0..1000).map(|i| {
        serde_json::json!({
            "name": format!("Request {i:04} Δ"),
            "request": {"method":"GET","url":"http://127.0.0.1/"}
        })
    });
    doc["item"] = serde_json::Value::Array(items.collect());
    std::fs::write(&path, doc.to_string()).unwrap();
    let entry = packetkite::catalog::inspect(&path).unwrap();
    app.expanded.insert(entry.path.clone());
    let mut s = app.shared.lock().unwrap();
    s.docs.insert(
        entry.path.clone(),
        Collection::new(Document::open(&entry.path).unwrap()),
    );
    s.global.push(entry);
    dir
}
fn receive(app: &mut Desktop, ctx: &Context) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    app.tabs[0].draft.url = format!("http://{}/large", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        let (mut socket, _) = listener.accept().unwrap();
        let _ = socket.read(&mut [0; 4096]).unwrap();
        socket
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 104857600\r\n\r\n")
            .unwrap();
        let mut block = [b'x'; 65536];
        for line in block.chunks_mut(64) {
            line[63] = b'\n';
        }
        for _ in 0..1600 {
            socket.write_all(&block).unwrap();
        }
    });
    app.tabs[0].dispatch(ctx, None);
}
impl Exercise {
    pub(super) fn input(&mut self, mode: &str, input: &mut RawInput) {
        let Some(begin) = self.begin else { return };
        input.focused = true;
        let ms = begin.elapsed().as_millis() as u64;
        let step = ms / 16 + 1;
        if step == self.last_step {
            return;
        }
        self.last_step = step;
        match mode {
            "typing" => input.events.push(Event::Text("x".into())),
            "tree" | "body" => {
                let tree = mode == "tree";
                let distance = if tree { 80. } else { 18. };
                let period = if tree { 10000 } else { 2200 };
                let direction = if (ms / period).is_multiple_of(2) {
                    -1.
                } else {
                    1.
                };
                input.events.push(Event::PointerMoved(egui::pos2(
                    if tree { 106. } else { 540. },
                    if tree { 300. } else { 680. },
                )));
                input.events.push(Event::MouseWheel {
                    source: egui::MouseWheelSource::Wheel,
                    unit: egui::MouseWheelUnit::Point,
                    delta: egui::vec2(0., direction * distance),
                    modifiers: Default::default(),
                    phase: egui::TouchPhase::Move,
                });
            }
            _ => {}
        }
    }
    pub(super) fn run(&mut self, mode: &str, ctx: &Context, app: &mut Desktop, start: Instant) {
        if start.elapsed().as_secs() < 2 {
            ctx.request_repaint_after(std::time::Duration::from_millis(50));
            return;
        }
        let begin = *self.begin.get_or_insert_with(Instant::now);
        let us = begin.elapsed().as_micros() as u64;
        self.ticks.push(us);
        if matches!(mode, "body" | "receive") && !self.sent {
            self.sent = true;
            receive(app, ctx);
        }
        if mode == "theme" {
            ctx.set_theme(if (us / 200_000).is_multiple_of(2) {
                egui::Theme::Dark
            } else {
                egui::Theme::Light
            });
        }
        if mode == "resize" {
            let d = ((us / 16000 % 60) as f32 - 30.).abs() * 5.;
            ctx.send_viewport_cmd(ViewportCommand::InnerSize(egui::vec2(1280. - d, 800. - d)));
        }
        let done = if mode == "receive" {
            app.tabs[0].reply.is_some()
        } else {
            us >= if mode == "tree" {
                60_000_000
            } else {
                10_000_000
            }
        };
        if done || us > 65_000_000 {
            if matches!(mode, "body" | "receive") {
                let r = app.tabs[0].reply.as_ref().unwrap().as_ref().unwrap();
                assert_eq!((r.bytes, r.preview.len()), (104857600, 524288));
            }
            if mode == "typing" {
                assert!(app.tabs[0].draft.url.len() > 100);
            }
            let path = format!(".local/m1a/{}.json", std::process::id());
            std::fs::write(path, serde_json::to_vec(&self.ticks).unwrap()).unwrap();
            ctx.send_viewport_cmd(ViewportCommand::Close);
        } else if mode != "receive" {
            ctx.request_repaint_after(std::time::Duration::from_millis(16));
        }
    }
}
