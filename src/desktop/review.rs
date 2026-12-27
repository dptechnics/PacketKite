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
fn write_png(second: bool, image: &egui::ColorImage) -> Result<(), Box<dyn std::error::Error>> {
    let file = std::fs::File::create(if second {
        ".local/pair-second.png"
    } else {
        ".local/capture.png"
    })?;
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
    let path = path.canonicalize().unwrap();
    let mut file = Collection::new(Document::open(&path).unwrap());
    file.select(0);
    file.edits.get_mut(&0).unwrap().headers[0].value = "walter-02".into();
    if mode == "conflict" {
        std::fs::write(&path, "external").unwrap();
    }
    let shared = app.shared.clone();
    let mut s = shared.lock().unwrap();
    let entry =
        packetkite::catalog::inspect(&path).unwrap_or_else(|_| packetkite::catalog::Reference {
            path: path.clone(),
            name: file.doc.name.clone(),
            openapi: false,
            missing: false,
        });
    s.global.push(entry);
    app.expanded.insert(path.clone());
    s.docs.insert(path.clone(), file);
    app.select(&path, 0, &mut s, ctx);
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
    app.tabs[app.current].dispatch(ctx, Some((s.docs.get_mut(&path).unwrap(), 0)));
    dir
}

use std::time::{Duration, Instant};
pub struct Probe {
    lab: Option<super::Job<packetkite::tls::fixture::Lab>>,
    panel_start: Option<Instant>,
    pub(crate) app: Desktop,
    _temp: Option<tempfile::TempDir>,
    start: Instant,
    mode: String,
    scene: String,
    steps: usize,
    switches: Vec<u128>,
    first: Option<u128>,
    reported: bool,
    second: bool,
    exercise: super::exercise::Exercise,
    #[cfg(not(feature = "software"))]
    children: Vec<std::sync::Arc<std::sync::Mutex<Desktop>>>,
}
impl Probe {
    pub fn new(mut app: Desktop, start: Instant, ctx: &egui::Context) -> Self {
        let mode = std::env::var("KITE_PROBE").unwrap_or_default();
        let scene = std::env::var("KITE_SCENE")
            .ok()
            .filter(|_| std::path::Path::new("disposable.flag").exists())
            .unwrap_or_default();
        if scene == "seed" && std::path::Path::new("disposable.flag").exists() {
            let path = std::path::Path::new("devices.json").canonicalize().unwrap();
            let shared = app.shared.clone();
            let mut store = shared.lock().unwrap();
            store.docs.insert(
                path.clone(),
                Collection::new(Document::open(&path).unwrap()),
            );
            store.add(packetkite::catalog::inspect(&path).unwrap(), ctx);
            app.expanded.insert(path.clone());
            app.tabs[0].draft.url = "http://127.0.0.1:18080/status".into();
            app.tabs[0].draft.method = "POST".into();
            app.settings(path.clone());
            app.select(&path, 0, &mut store, ctx);
        }
        let mut temp = None;
        let mut second = false;
        if mode.starts_with("edit-")
            || matches!(
                mode.as_str(),
                "global" | "tabs" | "local" | "close" | "pair" | "missing"
            )
        {
            ctx.set_theme(egui::Theme::Light);
            let (dir, first) = workspace(&mut app, ctx, &mode);
            temp = dir;
            second = !first;
        }
        if matches!(mode.as_str(), "native-create" | "native-save-as") {
            let dir = tempfile::Builder::new()
                .prefix("PacketKite-Lab-")
                .tempdir()
                .unwrap();
            app.directory = Some(dir.path().to_owned());
            let source = (mode == "native-save-as").then(|| dir.path().join("devices.json"));
            app.chooser(ctx, source, None);
            temp = Some(dir);
        }
        if mode == "tree" {
            temp = Some(super::exercise::tree(&mut app));
        }
        if mode == "selection" {
            app.tabs[0].draft.url = "http://127.0.0.1/Δ/Été/東京".into();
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
            lab: None,
            panel_start: None,
            start,
            mode,
            scene,
            steps: 0,
            switches: Vec::new(),
            first: None,
            reported: false,
            second,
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
        if matches!(self.mode.as_str(), "edit-menu" | "edit-drag")
            && self.start.elapsed().as_millis() > 250
        {
            input.focused = true;
            let drag = self.mode == "edit-drag";
            let pos = if drag {
                egui::pos2(95., 162.)
            } else {
                egui::pos2(82., 101.)
            };
            let button = if drag {
                egui::PointerButton::Primary
            } else {
                egui::PointerButton::Secondary
            };
            if self.first.is_none() {
                input.events.push(egui::Event::PointerMoved(pos));
                input.events.push(egui::Event::PointerButton {
                    pos,
                    button,
                    pressed: true,
                    modifiers: Default::default(),
                });
                self.first = Some(0);
            } else if self.first == Some(0) {
                if drag {
                    input
                        .events
                        .push(egui::Event::PointerMoved(egui::pos2(100., 256.)))
                } else {
                    input.events.push(egui::Event::PointerButton {
                        pos,
                        button,
                        pressed: false,
                        modifiers: Default::default(),
                    })
                }
                self.first = Some(1);
            }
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
        if self.mode.is_empty() {
            if !self.scene.is_empty() {
                self.session_scene(&ctx)
            }
            return;
        }
        if self.mode.starts_with("native-") {
            if !self.app.organize.modal() {
                assert!(
                    self.app.message.is_none() && self.app.shared.lock().unwrap().global.is_empty()
                );
                assert_eq!(
                    std::fs::read_dir(self._temp.as_ref().unwrap().path())
                        .unwrap()
                        .count(),
                    0
                );
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            return;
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
                assert!(
                    self.app.shared.lock().unwrap().docs.is_empty() && self.app.message.is_none()
                );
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
        if self.mode.starts_with("edit-")
            || matches!(
                self.mode.as_str(),
                "launch"
                    | "populated"
                    | "conflict"
                    | "selection"
                    | "global"
                    | "tabs"
                    | "local"
                    | "close"
                    | "pair"
                    | "missing"
            )
        {
            if self.reported {
                self.app.closing = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            } else if self.start.elapsed().as_millis() > 950
                && self.app.tabs[self.app.current].active.is_none()
                && !self
                    .app
                    .shared
                    .lock()
                    .unwrap()
                    .docs
                    .values()
                    .any(Collection::saving)
            {
                self.reported = true;
                let second = self.second;
                ctx.request_screenshot(move |img| {
                    write_png(second, &img).unwrap();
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

// Captures are opt-in and use only disposable source files. A pair shares one Store.
fn workspace(
    app: &mut Desktop,
    ctx: &egui::Context,
    mode: &str,
) -> (Option<tempfile::TempDir>, bool) {
    use packetkite::catalog;
    let shared = app.shared.clone();
    let mut store = shared.lock().unwrap();
    let first = store.global.is_empty();
    let mut temp = None;
    if first {
        let dir = tempfile::Builder::new()
            .prefix("PacketKite-Lab-")
            .tempdir()
            .unwrap();
        let source: serde_json::Value =
            serde_json::from_str(include_str!("../../fixtures/postman/roundtrip.json")).unwrap();
        let mut doc = source.clone();
        let item = &mut doc["item"][0]["item"][0]["item"];
        item[1]["name"] = "Device health".into();
        item[1].as_object_mut().unwrap().remove("event");
        let req = |name: &str, path: &str| serde_json::json!({"name":name,"request":{"method":"GET","url":format!("http://127.0.0.1:18080/{path}")}});
        doc["item"][0]["item"].as_array_mut().unwrap().push(serde_json::json!({"name":"Telemetry","item":[req("Latest readings","latest"),req("Sensor history","history")]}));
        doc["item"].as_array_mut().unwrap().push(serde_json::json!({"name":"Gateway","item":[req("List gateways","gateways"),req("Gateway status","status")]}));
        for (name, file) in [
            ("BlueCherry", "bluecherry"),
            ("Walter", "walter"),
            ("Gateway tools", "gateway"),
        ] {
            doc["info"]["name"] = name.into();
            let path = if mode == "edit-hints" && file != "gateway" {
                let folder = dir.path().join(name);
                std::fs::create_dir(&folder).unwrap();
                doc["info"]["name"] = "REST API".into();
                folder.join("api.json")
            } else {
                dir.path().join(format!("{file}.json"))
            };
            std::fs::write(&path, doc.to_string()).unwrap();
            let entry = catalog::inspect(&path).unwrap();
            if file == "bluecherry" {
                let file = Collection::new(Document::open(&entry.path).unwrap());
                store.docs.insert(entry.path.clone(), file);
            }
            store.global.push(entry);
        }
        std::fs::write(
            dir.path().join("devices.yml"),
            include_str!("../../fixtures/openapi/clean.yaml"),
        )
        .unwrap();
        if mode == "local" {
            app.local = catalog::scan(dir.path()).unwrap();
            app.local_active = true;
            app.directory = Some(dir.path().to_owned());
        }
        if mode == "missing" {
            let entry = &mut store.global[1];
            entry.missing = true;
            entry.path = "D:/Projects/Walter/walter.json".into();
        }
        temp = Some(dir);
    }
    let path = store.global[0].path.clone();
    app.expanded.insert(path.clone());
    if matches!(mode, "tabs" | "close" | "pair") {
        app.select(&path, 2, &mut store, ctx);
        if first {
            app.select(&path, 4, &mut store, ctx);
        }
    }
    app.select(&path, 0, &mut store, ctx);
    if mode == "pair" || mode == "close" {
        let f = store.docs.get_mut(&path).unwrap();
        f.edits.get_mut(&0).unwrap().headers[0].value = "walter-02".into();
        if mode == "close" {
            f.edits.get_mut(&2).unwrap().url.push_str("?limit=10");
            app.request_close(app.current, &mut store, ctx);
        } else if first {
            app.launch = Some(super::Command::New);
        }
    }
    use super::organize::Dialog;
    match mode {
        "edit-save" | "edit-folder" => {
            app.current = 0;
            app.tabs[0].draft.url = "http://127.0.0.1:18080/devices/status".into();
            app.first_save(0, false, &store);
            if let Some(Dialog::Save { name, parent, .. }) = &mut app.organize.dialog {
                *name = "Device status".into();
                if mode == "edit-folder" {
                    *parent = vec![0, 0]
                }
            }
        }
        "edit-create" => {
            let p = temp.as_ref().unwrap().path().join("walter.v2.json");
            store.submit(
                ctx,
                super::operations::Work::Create(p, None, None),
                super::operations::Target {
                    window: app.id,
                    ..Default::default()
                },
            );
        }
        "edit-delete" => {
            app.select(&path, 2, &mut store, ctx);
            store
                .docs
                .get_mut(&path)
                .unwrap()
                .edits
                .get_mut(&0)
                .unwrap()
                .headers[0]
                .value = "pending".into();
            app.organize.dialog = Some(Dialog::Delete(path, vec![0], String::new()));
        }
        "edit-external" | "edit-recover" => {
            store
                .docs
                .get_mut(&path)
                .unwrap()
                .edits
                .get_mut(&0)
                .unwrap()
                .headers[0]
                .value = "local-edit".into();
            let bytes = std::fs::read_to_string(&path)
                .unwrap()
                .replace("walter-01", "disk-edit");
            std::fs::write(&path, bytes).unwrap();
            if mode == "edit-recover" {
                app.organize.dialog = Some(Dialog::Resolve(path, None));
            }
        }
        "edit-dark" => {
            ctx.set_theme(egui::Theme::Dark);
            let other = store.global[1].path.clone();
            app.expanded.insert(other.clone());
            store.docs.insert(
                other.clone(),
                Collection::new(Document::open(&other).unwrap()),
            );
            app.select(&other, 2, &mut store, ctx);
            app.select(&path, 4, &mut store, ctx);
        }
        _ => {}
    }
    (temp, first)
}

use std::sync::atomic::{AtomicU64, Ordering};
pub(super) static JOBS: AtomicU64 = AtomicU64::new(0);
pub(super) static WATCHERS: AtomicU64 = AtomicU64::new(0);
pub(super) static DIRS: AtomicU64 = AtomicU64::new(0);
pub(super) struct Active(&'static AtomicU64);
impl Active {
    pub(super) fn new(count: &'static AtomicU64) -> Self {
        count.fetch_add(1, Ordering::Relaxed);
        Self(count)
    }
}
impl Drop for Active {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Relaxed);
    }
}

/// Most recently created window's initial surface, for the isolated Win64 ownership test.
#[cfg(feature = "software")]
pub(crate) static FIRST_BUFFER: std::sync::atomic::AtomicUsize =
    std::sync::atomic::AtomicUsize::new(0);

/// Opt-in review harness. Sample outside the UI thread and store lock.
#[cfg(feature = "software")]
pub(crate) fn sample(shared: &super::Shared) -> std::io::Result<()> {
    if std::env::var_os("KITE_COUNTS").is_none() {
        return Ok(());
    }
    let weak = std::sync::Arc::downgrade(shared);
    std::thread::Builder::new()
        .name("review counts".into())
        .spawn(move || {
            let ownership = std::env::var_os("KITE_SURFACE_TEST").is_some()
                && std::path::Path::new("disposable.flag").is_file();
            let Ok(mut log) = std::fs::File::create_new("counts.csv") else {
                return;
            };
            loop {
                std::thread::sleep(Duration::from_millis(50));
                let (views, rows, entries, jars, credentials) = {
                    let Some(store) = weak.upgrade() else { return };
                    let Ok(s) = store.try_lock() else { continue };
                    (
                        s.views.len(),
                        s.docs.values().map(|d| d.rows.len()).sum::<usize>(),
                        s.global.len(),
                        s.jars.len(),
                        s.vault.count(),
                    )
                };
                let load = |v: &AtomicU64| v.load(Ordering::Relaxed);
                let extra = if ownership {
                    format!(",{}", FIRST_BUFFER.load(Ordering::Relaxed))
                } else {
                    String::new()
                };
                if writeln!(
                    log,
                    "{views},{},{},{},{},{rows},{entries},{},{jars},{credentials}{extra}",
                    packetkite::document::live_documents(),
                    load(&WATCHERS),
                    load(&DIRS),
                    load(&JOBS),
                    packetkite::transport::preview_bytes()
                )
                .is_err()
                {
                    return;
                }
            }
        })?;
    Ok(())
}

impl Probe {
    fn session_scene(&mut self, ctx: &egui::Context) {
        if self.scene == "seed" {
            return;
        }
        if self.scene.starts_with("body-") && !self.body_scene(ctx) {
            return;
        }
        if self.scene.ends_with("-tls") && !self.tls_scene(ctx) {
            return;
        }
        if self.scene == "switch" {
            if self.reported {
                return;
            }
            if let Some(result) = &self.app.tabs[self.app.current].reply {
                assert!(result.is_ok());
                if self.steps > 0 {
                    self.switches.push(self.start.elapsed().as_micros());
                }
                self.start = Instant::now();
                self.steps += 1;
                if self.steps <= 100 {
                    self.app.current = (self.app.current + 1) % self.app.tabs.len();
                } else if std::path::Path::new("disposable.flag").is_file() {
                    self.reported = true;
                    self.app.tabs.clear();
                    self.app.tabs.push(super::Tab::temporary());
                    self.app.current = 0;
                    let shared = self.app.shared.clone();
                    let mut store = shared.lock().unwrap();
                    self.app.bind(ctx, &mut store);
                    store.collect();
                    let mut times = std::fs::File::create_new("latency.csv").unwrap();
                    writeln!(times, "switch,elapsed_us").unwrap();
                    for (i, us) in self.switches.iter().enumerate() {
                        writeln!(times, "{},{us}", i + 1).unwrap();
                    }
                    drop(times);
                    std::fs::write(
                        "switched.txt",
                        super::session::READS.load(Ordering::Relaxed).to_string(),
                    )
                    .unwrap();
                }
                ctx.request_repaint_after(Duration::from_millis(100));
            }
            return;
        }
        if self.steps == 0
            && matches!(
                self.scene.as_str(),
                "variables"
                    | "collection-auth"
                    | "folder-auth"
                    | "cookies"
                    | "ask"
                    | "privacy"
                    | "override"
                    | "api-key"
                    | "masked"
                    | "authenticated"
                    | "access-dark"
            )
        {
            let scene = self.scene.as_str();
            let tab = &mut self.app.tabs[self.app.current];
            match scene {
                "variables" => tab.panel.page = 1,
                "collection-auth" => tab.panel.page = 2,
                "folder-auth" => tab.panel.folder(vec![0, 0]),
                "privacy" => self.app.session.privacy = true,
                "ask" => super::vault::example_prompt(tab, ctx),
                "cookies" => {
                    tab.panel.page = 3;
                    let store = self.app.shared.lock().unwrap();
                    let Some(file) = tab.settings.as_ref().and_then(|p| store.docs.get(p)) else {
                        ctx.request_repaint();
                        return;
                    };
                    let mut jar = file.jar.lock().unwrap();
                    let url = url::Url::parse("https://127.0.0.1/devices").unwrap();
                    for c in [
                        "session=mock; HttpOnly; Secure; Path=/",
                        "device=mock; Path=/devices",
                        "view=mock; Path=/",
                    ] {
                        jar.receive(&url, c)
                    }
                }
                "authenticated" => {
                    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
                    let address = listener.local_addr().unwrap();
                    std::thread::spawn(move || {
                        let (mut socket, _) = listener.accept().unwrap();
                        let mut raw = vec![];
                        while !raw.ends_with(b"\r\n\r\n") {
                            let mut byte = [0];
                            socket.read_exact(&mut byte).unwrap();
                            raw.push(byte[0]);
                        }
                        assert!(
                            String::from_utf8_lossy(&raw)
                                .contains("authorization: Bearer synthetic")
                        );
                        let body = "{\n  \"authenticated\": true,\n  \"devices\": 2\n}";
                        write!(socket,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",body.len()).unwrap();
                    });
                    tab.draft = packetkite::request::Draft {
                        url: format!("http://{address}/devices"),
                        auth: Some(Box::new(packetkite::document::profile::Auth {
                            kind: "bearer".into(),
                            secret: "synthetic".into(),
                            ..Default::default()
                        })),
                        ..Default::default()
                    };
                    tab.dispatch(ctx, None);
                }
                _ => {}
            }
            self.steps = 1;
            ctx.request_repaint();
        }
        if self.scene == "search" {
            self.app.organize.searching = true;
            self.app.organize.filter = "devices".into();
        }
        if self.scene == "structured"
            && self.steps == 0
            && let Some((path, index)) = &self.app.tabs[self.app.current].key
            && let Ok(mut store) = self.app.shared.lock()
            && let Some(file) = store.docs.get_mut(path)
        {
            let d = file.edits.get_mut(index).unwrap();
            d.params[1].value = Some("weather%20station".into());
            d.rebuild_url();
            self.steps = 1;
        }
        if !self.reported && self.start.elapsed().as_millis() > 850 {
            self.reported = true;
            ctx.request_screenshot(|img| write_png(false, &img).unwrap());
        }
        if !self.reported {
            ctx.request_repaint_after(Duration::from_millis(80))
        }
    }
}

impl Probe {
    fn tls_scene(&mut self, ctx: &egui::Context) -> bool {
        use packetkite::{
            tls::{
                Exchange, Policy, Version,
                fixture::{Lab, Scenario},
            },
            transport,
        };
        let scene = self.scene.as_str();
        let client = matches!(scene, "client-tls" | "mtls-tls" | "password-tls");
        let tab = &mut self.app.tabs[self.app.current];
        if self.steps == 0 {
            if self.lab.is_none() {
                self.lab = Some(super::Job::spawn(
                    ctx,
                    Lab::start(Scenario {
                        client,
                        bad_name: scene == "failure-tls",
                        ..Default::default()
                    }),
                ));
            }
            if tab.pending.is_some() {
                ctx.request_repaint();
                return false;
            }
            if let Some(owner) = tab
                .settings
                .as_ref()
                .or_else(|| tab.key.as_ref().map(|k| &k.0))
                && !self.app.shared.lock().unwrap().docs.contains_key(owner)
            {
                ctx.request_repaint();
                return false;
            }
            let Some(lab) = super::done(&mut self.lab) else {
                return false;
            };
            let owner = tab
                .settings
                .clone()
                .or_else(|| tab.key.as_ref().map(|k| k.0.clone()))
                .unwrap_or_default();
            let bind = |role, name: &str| {
                super::tls_ui::save_binding(&owner, role, &lab.dir.path().join(name)).unwrap()
            };
            let mut p = Policy {
                ca: Some(bind("CA", "Lab Δ root.der")),
                custom_only: Some(true),
                ..Default::default()
            };
            if client {
                p.client = Some(true);
                p.cert = Some(bind("Client certificate", "device.pem"));
                p.key = Some(bind("Private key", "device.key"));
            }
            self.steps = 1;
            if scene == "password-tls" {
                tab.draft.url = "https://localhost:8443/devices".into();
                super::vault::example_prompt(tab, ctx);
            } else if !owner.as_os_str().is_empty() {
                let mut store = self.app.shared.lock().unwrap();
                let file = store.docs.get_mut(&owner).unwrap();
                let mut profile = file.doc.profile.clone();
                if scene != "collection-tls" {
                    profile.tls = Some(Box::new(p));
                }
                file.edits.profile = Some(Box::new(profile));
                tab.panel.page = 4;
                if let Some((_, id)) = &tab.key {
                    let draft = file.edits.get_mut(id).unwrap();
                    draft.url = lab.origin.clone() + "/devices";
                    draft.parse_url();
                    if scene != "inherit-tls" {
                        draft.tls = Some(Box::new(Policy {
                            min: Some(Version::V13),
                            client: Some(false),
                            hostname: (scene == "warning-tls").then_some(false),
                            exchange: Some(Exchange::RequireHybrid),
                            ..Default::default()
                        }));
                    }
                }
            } else {
                if scene == "hybrid-tls" {
                    p.exchange = Some(Exchange::RequireHybrid);
                }
                tab.draft = packetkite::request::Draft {
                    url: lab.origin.clone() + "/devices",
                    tls: Some(Box::new(p.clone())),
                    ..Default::default()
                };
                let mut plan = tab.draft.plan().unwrap();
                plan.bind_tls(
                    lab.origin.clone(),
                    super::tls_ui::files(&owner, &p).unwrap(),
                    tab.inspector.trace.clone(),
                    None,
                );
                tab.active = Some(super::Job::spawn(ctx, async move {
                    let result = transport::send(plan).await;
                    drop(lab);
                    result
                }));
                self.steps = 2;
            }
            ctx.request_repaint();
            return false;
        }
        if self.steps == 2 {
            let Some(reply) = &tab.reply else {
                return false;
            };
            assert_eq!(reply.is_err(), scene == "failure-tls");
            if scene != "https-tls" {
                tab.inspector.open = true;
                self.panel_start = Some(Instant::now());
            }
            self.steps = 3;
            ctx.request_repaint();
            return false;
        }
        if let Some(t) = self.panel_start.take() {
            std::fs::write("panel-us.txt", t.elapsed().as_micros().to_string()).unwrap();
        }
        true
    }
}

impl Probe {
    fn body_scene(&mut self, ctx: &egui::Context) -> bool {
        use packetkite::{
            body::{Body, Field, Mode},
            request::Draft,
        };
        let scene = self.scene.trim_start_matches("body-");
        let tab = &mut self.app.tabs[self.app.current];
        if self.steps == 0 {
            let json = r#"{
  "station": "Brussels",
  "sensor": { "id": "TH-04", "online": true },
  "readings": [21.5, 21.8, 22.1],
  "unit": "°C"
}"#;
            let xml = r#"<?xml version="1.0"?>
<device xmlns="urn:packetkite:sensors" id="TH-04">
  <reading unit="C">21.5</reading>
  <state>online</state>
</device>"#;
            let cbor = [b"\xa4\x66device\x69walter-01\x6btemperature\xf9\x4d\x70\x66packet\x44\x00\xff\x80\x12\x67samples\x9f\x18\x7b\x19\x01\xc8\xff".as_slice()].concat();
            let binary = b"PacketKite telemetry\0\x01\x02\x03\xff\x80\x7f\x10".repeat(12);
            let mut b = Body {
                mode: Mode::Json,
                text: json.into(),
                ..Default::default()
            };
            match scene {
                "error" => {
                    b.text = b.text.replace("21.8", "21.8,");
                    tab.tls_controls.body.message =
                        packetkite::body::data::json(&b.text, false, &Default::default())
                            .unwrap_err()
                }
                "xml" => {
                    b.mode = Mode::Xml;
                    b.text = xml.into()
                }
                "text" => {
                    b.mode = Mode::Text;
                    b.text="station,device,temperature,unit\nBrussels,TH-04,21.5,C\nGhent,TH-12,22.0,C\nLeuven,TH-09,20.8,C".into()
                }
                "form" | "multipart" | "file" => {
                    b = Body {
                        mode: match scene {
                            "file" => Mode::File,
                            "multipart" => Mode::Multipart,
                            _ => Mode::Form,
                        },
                        ..Default::default()
                    };
                    if scene != "file" {
                        for (k, v) in [
                            ("device", "TH-04"),
                            ("tag", "room & air"),
                            ("tag", "temperature"),
                        ] {
                            b.rows.push(Field {
                                key: k.into(),
                                value: v.into(),
                                ..Default::default()
                            })
                        }
                    }
                    if scene != "form" {
                        let path = std::env::current_dir().unwrap().join("telemetry.bin");
                        std::fs::write(&path, &binary).unwrap();
                        let token =
                            super::tls_ui::save_binding(std::path::Path::new(""), "Upload", &path)
                                .unwrap();
                        tab.tls_controls
                            .body
                            .labels
                            .insert(token.clone(), format!("telemetry.bin · {} B", binary.len()));
                        b.rows.push(Field {
                            file: true,
                            key: "sample".into(),
                            token,
                            mime: "application/octet-stream".into(),
                            ..Default::default()
                        });
                    }
                }
                "hex" | "inspector" | "cbor" => {
                    b = Body {
                        mode: if scene == "cbor" {
                            Mode::Cbor
                        } else {
                            Mode::Hex
                        },
                        bytes: if scene == "cbor" {
                            cbor.clone()
                        } else {
                            binary.clone()
                        },
                        ..Default::default()
                    };
                }
                "graphql" => {
                    b.mode = Mode::Graphql;
                    b.operation = "Station".into();
                    b.variables = r#"{"id":"TH-04"}"#.into();
                    b.text="query Station($id: ID!) {\n  device(id: $id) {\n    name\n    temperature\n    humidity\n  }\n}".into()
                }
                _ => {}
            }
            if scene.starts_with("edit-") && std::path::Path::new("disposable.flag").exists() {
                let text = std::fs::read_to_string("template.json").unwrap();
                b = Body::source(&text);
            }
            if scene == "request-range" {
                b.mode = Mode::Text;
                b.text = "Temperature · sensor TH-04 · Brussels · +21.5 °C\n".repeat(1300)
            }
            if scene == "oversized" || scene == "save-failure" {
                b.mode = Mode::Text;
                b.text = "Weather station TH-04\n".repeat(800000)
            }
            let (mime, payload) = match scene {
                "unicode" => (
                    "text/plain",
                    "ÉTÉ à Bruxelles   été à Liège   Été à Namur\n"
                        .repeat(12)
                        .into_bytes(),
                ),
                "progress" | "failure" => (
                    "text/plain",
                    b"PacketKite synthetic download\n".repeat(65536),
                ),
                "partial" => ("application/octet-stream", vec![65; 2 << 20]),
                "structured-large" => (
                    "application/json",
                    format!(r#"{{"station":"TH-04","notes":"{}"}}"#, "x".repeat(5 << 20))
                        .into_bytes(),
                ),
                "cross" | "selection" => (
                    "application/octet-stream",
                    (0..131072).map(|i| i as u8).collect(),
                ),
                "xml-tree" => ("application/xml", xml.as_bytes().to_vec()),
                "expanded" | "linked" | "float" | "byte-string" | "nested" | "small" | "dark"
                | "wide" | "side" => ("application/cbor", cbor.clone()),
                "xml-view" => ("application/xml", xml.as_bytes().to_vec()),
                "binary" => ("application/octet-stream", binary),
                "large" => ("application/octet-stream", vec![0x41; 100 << 20]),
                "raw" => (
                    "text/plain",
                    b"Temperature log\n08:00   21.5 C\n08:15   21.8 C\n08:30   22.1 C\n".to_vec(),
                ),
                "cbor-view" => ("application/cbor", cbor),
                "image" => {
                    let image = image::RgbImage::from_fn(420, 180, |x, y| {
                        let v = 90. + (x as f32 * 0.04).sin() * 44.;
                        if (v - y as f32).abs() < 2. {
                            image::Rgb([14u8, 141, 129])
                        } else if x % 30 == 0 || y % 30 == 0 {
                            image::Rgb([199, 217, 225])
                        } else {
                            image::Rgb([240, 247, 251])
                        }
                    });
                    let mut out = std::io::Cursor::new(Vec::new());
                    image.write_to(&mut out, image::ImageFormat::Png).unwrap();
                    ("image/png", out.into_inner())
                }
                _ => ("application/json", json.as_bytes().to_vec()),
            };
            let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let address = l.local_addr().unwrap();
            let extra = if scene == "partial" {
                "Set-Cookie: synthetic=demo\r\n"
            } else {
                ""
            };
            let slow = scene == "progress";
            let short = scene == "failure";
            std::thread::spawn(move || {
                let (mut s, _) = l.accept().unwrap();
                let mut head = vec![];
                while !head.ends_with(b"\r\n\r\n") {
                    let mut c = [0];
                    s.read_exact(&mut c).unwrap();
                    head.push(c[0])
                }
                write!(
                    s,
                    "HTTP/1.1 200 OK\r\nContent-Type: {mime}\r\n{extra}Content-Length: {}\r\n\r\n",
                    payload.len()
                )
                .unwrap();
                if slow || short {
                    let _ = s.write_all(&payload[..1 << 20]);
                    if slow {
                        std::thread::sleep(std::time::Duration::from_secs(4))
                    }
                } else {
                    s.write_all(&payload).unwrap();
                }
            });
            let url = format!("http://{address}/sensors/TH-04");
            tab.draft = Draft {
                method: "POST".into(),
                url: url.clone(),
                body: Some(std::sync::Arc::new(b)),
                ..Default::default()
            };
            let plan = Draft {
                url,
                ..Default::default()
            }
            .plan()
            .unwrap();
            let mut plan = plan;
            if matches!(scene, "progress" | "failure")
                && std::path::Path::new("disposable.flag").exists()
            {
                plan.save_to(std::path::PathBuf::from(".local/review-download"));
                plan.uploads(vec![], tab.progress.clone());
            }
            tab.active = Some(super::Job::spawn(ctx, packetkite::transport::send(plan)));
            tab.viewer.mode = match scene {
                "tree" | "structured" | "structured-large" | "xml-tree" => 4,
                "search" => 2,
                _ => 0,
            };
            if scene == "cross" || scene == "selection" {
                tab.viewer.seed_range(scene == "cross")
            }
            if scene == "unicode" {
                tab.viewer.mode = 2;
                tab.viewer.search = true;
                tab.viewer.key = "été".into();
                tab.viewer.review_hit(0, 5)
            }
            if scene == "search" {
                tab.viewer.search = true;
                tab.viewer.key = "Brussels".into();
                tab.viewer
                    .review_hit(json.find("Brussels").unwrap() as u64, 8);
            }
            self.steps = 1;
            ctx.request_repaint();
            return false;
        }
        if scene == "progress" && tab.progress.3.get().is_some() {
            return true;
        }
        if scene == "save-failure" && self.steps == 1 && tab.reply.is_some() {
            self.app.quit = true;
        }
        if scene == "cbor" {
            tab.tls_controls.body.kind = 7;
            tab.tls_controls.body.compose = "{1: 3300, 2: 22.5, 3: h'00ff80'}".into();
        }
        if scene == "inspector" {
            tab.tls_controls.body.grid.show = true
        }
        if !matches!(tab.reply, Some(Ok(_))) {
            ctx.request_repaint_after(Duration::from_millis(40));
            return false;
        }
        if self.steps == 1 {
            self.start = Instant::now();
            self.steps += 1
        }
        true
    }
}
