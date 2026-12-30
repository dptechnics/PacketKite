//! Connection settings are shared edits. All activity and composer state belong to this tab.
use super::*;
use packetkite::ws::{self, Config, Event, Message, layout};
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use tokio::sync::Semaphore;
static HISTORY: Semaphore = Semaphore::const_new(16 * 1024 * 1024);
struct Row {
    id: u64,
    page: std::sync::atomic::AtomicUsize,
    session: u64,
    event: Event,
    time: String,
    _permit: tokio::sync::SemaphorePermit<'static>,
}
#[derive(Default)]
struct History {
    rows: VecDeque<Arc<Row>>,
    used: usize,
    evicted: usize,
    open: bool,
    session: u64,
}
const TIMELINE_ROWS: usize = 32;
fn timeline_range(rows: &[Arc<Row>], through: Option<u64>) -> std::ops::Range<usize> {
    let end = through
        .map_or(rows.len(), |id| rows.partition_point(|r| r.id <= id))
        .max(rows.len().min(TIMELINE_ROWS));
    end.saturating_sub(TIMELINE_ROWS)..end
}
impl History {
    fn push(&mut self, event: Event) {
        if event.code == 0 {
            self.open = event.label.starts_with("Open");
            if self.open {
                self.session = unique()
            }
        }
        let n = event.bytes.len().max(1);
        while self.rows.len() >= 1000 || self.used + n > ws::LIMIT {
            if let Some(row) = self.rows.pop_front() {
                self.used -= row.event.bytes.len().max(1);
                self.evicted += 1
            } else {
                break;
            }
        }
        let Ok(permit) = HISTORY.try_acquire_many(n as u32) else {
            self.evicted += 1;
            return;
        };
        self.used += n;
        self.rows.push_back(Arc::new(Row {
            id: unique(),
            page: Default::default(),
            session: self.session,
            event,
            time: time::OffsetDateTime::now_utc().time().to_string(),
            _permit: permit,
        }))
    }
}
#[derive(Default)]
pub(super) struct PanelState {
    pub channel: Option<ws::Channel>,
    pub pending: Option<(ws::Session, Config)>,
    history: Arc<Mutex<History>>,
    composer: Message,
    layout_name: String,
    error: String,
    filter: String,
    inspect: usize,
    through: Option<u64>,
    pressed: Option<u64>,
    file: Option<Job<Result<Option<String>, String>>>,
}
fn line(ui: &mut Ui, label: &str, v: &mut String) {
    ui.horizontal(|ui| {
        ui.label(label);
        ui.add(TextEdit::singleline(v).desired_width(f32::INFINITY));
    });
}
fn designer(ui: &mut Ui, c: &mut Config) {
    if ui.button("Load gateway layout").clicked() {
        c.layout = layout::gateway()
    }
    let mut remove = None;
    let mut up = None;
    for (i, f) in c.layout.iter_mut().enumerate() {
        ui.push_id(i, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.add(TextEdit::singleline(&mut f.name).desired_width(105.));
                ComboBox::from_id_salt("type")
                    .selected_text(&f.kind)
                    .show_ui(ui, |ui| {
                        for k in [
                            "u8",
                            "constant",
                            "length BE",
                            "length LE",
                            "latin1",
                            "utf8",
                            "hex",
                            "json",
                        ] {
                            ui.selectable_value(&mut f.kind, k.into(), k);
                        }
                    });
                if i > 0 && ui.button("Up").clicked() {
                    up = Some(i)
                }
                if ui.button("Remove").clicked() {
                    remove = Some(i)
                }
            });
            if f.kind == "u8" {
                line(ui, "Labels (1=One,2=Two)", &mut f.labels)
            }
            if f.kind == "constant" {
                line(ui, "Fixed hex", &mut f.constant)
            }
        });
    }
    if let Some(i) = remove {
        c.layout.remove(i);
    }
    if let Some(i) = up {
        c.layout.swap(i, i - 1)
    }
    if ui.button("Add field").clicked() {
        c.layout.push(layout::Field {
            kind: "u8".into(),
            ..Default::default()
        })
    }
    ui.weak("Length is calculated from the next field. Latin1 rejects lossy characters.");
}
impl PanelState {
    fn compose(
        &mut self,
        ui: &mut Ui,
        c: &mut Config,
        busy: bool,
        doc: &packetkite::document::Document,
    ) {
        ui.horizontal_wrapped(|ui| {
            for (key, name) in [
                ("raw", "Raw WebSocket"),
                ("socket.io", "Socket.IO"),
                ("custom", "Custom Binary"),
            ] {
                ui.add_enabled_ui(!busy, |ui| {
                    ui.selectable_value(&mut c.protocol, key.into(), name);
                });
            }
        });
        ui.collapsing("Protocol and retry settings",|ui|{
 line(ui,"Subprotocols",&mut c.subprotocols);
 ui.checkbox(&mut c.reconnect,"Reconnect after loss");
 ui.horizontal_wrapped(|ui|{
 ui.label("Interval");ui.add(DragValue::new(&mut c.interval_ms).range(100..=86400000).suffix(" ms"));
 ui.label("Attempts (0 unlimited)");ui.add(DragValue::new(&mut c.attempts));
 });
 if c.protocol=="socket.io"{
 line(ui,"Engine.IO path",&mut c.path);line(ui,"Namespace",&mut c.namespace);
 line(ui,"Auth JSON",&mut c.namespace_auth);
 ui.weak("Direct WebSocket only. Use {{token}} in JSON strings and enable Ask on use. Literal values are saved.");
 }
 });
        if c.protocol == "custom" {
            ui.collapsing("Design record layout", |ui| {
                ui.add_enabled_ui(!busy, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.label("Collection layouts");
                        for (name, fields) in &doc.layouts {
                            if ui.selectable_label(c.layout_ref == *name, name).clicked() {
                                c.layout.clone_from(fields);
                                c.layout_ref.clone_from(name)
                            }
                        }
                    });
                    if c.layout_ref.is_empty() {
                        line(ui, "New layout name", &mut self.layout_name);
                        let name = self.layout_name.trim();
                        if ui
                            .add_enabled(
                                !name.is_empty()
                                    && name.len() <= 256
                                    && !doc.layouts.contains_key(name)
                                    && !c.layout.is_empty(),
                                Button::new("Share on save"),
                            )
                            .clicked()
                        {
                            c.layout_ref = name.into()
                        }
                    } else {
                        ui.label(format!("Using {}", c.layout_ref));
                        if ui.button("Detach editable copy").clicked() {
                            c.layout_ref.clear()
                        }
                    }
                    ui.add_enabled_ui(c.layout_ref.is_empty(), |ui| designer(ui, c));
                });
            });
        }
        let mut remove = None;
        for (i, m) in c.messages.iter_mut().enumerate() {
            ui.push_id(i, |ui| {
                ui.horizontal_wrapped(|ui| {
                    if ui.button(&m.name).clicked() {
                        self.composer = m.clone()
                    }
                    ui.checkbox(&mut m.on_connect, "On connect").on_hover_text(
                        "Automatically send this message after a manual connection.",
                    );
                    ui.checkbox(&mut m.on_reconnect, "On reconnect")
                        .on_hover_text(
                            "Automatically send this message after a lost connection recovers.",
                        );
                    if ui
                        .small_button("Replace")
                        .on_hover_text("Replace with composer")
                        .clicked()
                    {
                        let (a, b) = (m.on_connect, m.on_reconnect);
                        *m = self.composer.clone();
                        m.on_connect = a;
                        m.on_reconnect = b;
                    }
                    if ui.small_button("×").clicked() {
                        remove = Some(i)
                    }
                })
            });
        }
        if let Some(i) = remove {
            c.messages.remove(i);
        }
        ui.separator();
        let m = &mut self.composer;
        line(ui, "Name", &mut m.name);
        if c.protocol == "custom" {
            for f in &c.layout {
                if f.kind.starts_with("length") || f.kind == "constant" {
                    continue;
                }
                let value = m.values.entry(f.name.clone()).or_default();
                line(ui, &f.name, value);
                if f.kind == "u8" {
                    ui.horizontal_wrapped(|ui| {
                        for label in f
                            .labels
                            .split(',')
                            .filter_map(|s| s.split_once('=').map(|p| p.1))
                        {
                            ui.selectable_value(value, label.into(), label);
                        }
                    });
                }
            }
        } else {
            if c.protocol == "socket.io" {
                line(ui, "Event", &mut m.event);
                ui.checkbox(&mut m.ack, "Request acknowledgement")
                    .on_hover_text("Ask the server to acknowledge this Socket.IO event.");
                ui.label("Attachments · one hex payload per line");
                ui.text_edit_multiline(&mut m.attachment);
                ui.label("Arguments as a JSON array");
            } else {
                ui.horizontal_wrapped(|ui| {
                    for k in ["text", "json", "hex", "cbor"] {
                        ui.selectable_value(&mut m.kind, k.into(), k);
                    }
                    if ui
                        .add_enabled(self.file.is_none(), Button::new("From file…"))
                        .clicked()
                    {
                        self.file = Some(Job::blocking(ui.ctx(), || {
                            use std::io::Read;
                            let Some(path) = rfd::FileDialog::new().pick_file() else {
                                return Ok(None);
                            };
                            let mut b = vec![];
                            std::fs::File::open(path)
                                .and_then(|f| f.take(ws::LIMIT as u64 + 1).read_to_end(&mut b))
                                .map_err(|e| e.to_string())?;
                            if b.len() > ws::LIMIT {
                                return Err("File exceeds 4 MiB".into());
                            }
                            Ok(Some(ws::hex(&b)))
                        }))
                    }
                });
                if let Some(done) = done(&mut self.file) {
                    match done {
                        Ok(Some(v)) => {
                            m.kind = "hex".into();
                            m.data = v
                        }
                        Ok(None) => {}
                        Err(e) => self.error = e,
                    }
                }
            }
            if m.data.len() <= 65536 {
                ui.add(
                    TextEdit::multiline(&mut m.data)
                        .desired_width(f32::INFINITY)
                        .desired_rows(3)
                        .code_editor(),
                );
            } else {
                ui.label(format!("{} characters · large input", m.data.len()));
                if ui.button("Clear composer").clicked() {
                    m.data.clear()
                }
            }
        }
        if c.protocol != "socket.io" && m.data.len() <= 65536 {
            match m.payload(c) {
                Ok((_, b)) => {
                    ui.monospace(format!(
                        "{} bytes   {}",
                        b.len(),
                        ws::hex(&b[..b.len().min(128)])
                    ));
                    if c.protocol == "custom"
                        && let Ok(fields) = layout::decode(&c.layout, &b)
                    {
                        for f in &c.layout {
                            if f.kind.starts_with("length") {
                                ui.label(format!("{}   {}", f.name, fields[&f.name]));
                            }
                        }
                    }
                }
                Err(e) => {
                    ui.colored_label(ui.visuals().warn_fg_color, e);
                }
            }
        }
        ui.horizontal(|ui| {
            if ui.button("Add named message").clicked() {
                let mut saved = m.clone();
                saved.on_connect = false;
                saved.on_reconnect = false;
                c.messages.push(saved)
            }
            let ready = self.history.lock().is_ok_and(|h| h.open);
            if ui.add_enabled(ready, Button::new("Send message")).clicked()
                && let Some(ch) = &self.channel
            {
                if ch.send.try_send(m.clone()).is_err() {
                    self.error = "Busy or disconnected".into()
                } else {
                    self.error.clear()
                }
            }
        });
        if !self.error.is_empty() {
            ui.colored_label(ui.visuals().warn_fg_color, &self.error);
        }
    }
    fn timeline(&mut self, ui: &mut Ui, c: &mut Config) {
        let Ok(mut h) = self.history.lock() else {
            return;
        };
        ui.horizontal_wrapped(|ui| {
            ui.heading("Timeline");
            ui.checkbox(&mut c.controls, "Control frames")
                .on_hover_text("Show protocol messages such as ping and pong.");
            ui.checkbox(&mut c.scroll, "Auto-scroll");
            if ui.button("Clear").clicked() {
                h.rows.clear();
                h.used = 0;
                h.evicted = 0
            }
            ui.label(format!("{} evicted", h.evicted));
            for (i, n) in ["Text", "Hex", "JSON"].iter().enumerate() {
                ui.selectable_value(&mut self.inspect, i, *n);
            }
        });
        let current = h.session;
        let ready = h.open;
        let mut rows = h
            .rows
            .iter()
            .filter(|row| c.controls || !row.event.control)
            .cloned()
            .collect::<Vec<_>>();
        drop(h);
        line(ui, "Filter", &mut self.filter);
        let inspect = self.inspect;
        let preview = |row: &Row| {
            let e = &row.event;
            let pages = e.bytes.len().div_ceil(4096);
            let page = row
                .page
                .load(std::sync::atomic::Ordering::Relaxed)
                .min(pages.saturating_sub(1));
            let b = &e.bytes[page * 4096..e.bytes.len().min((page + 1) * 4096)];
            let mut text = match inspect {
                1 => ws::hex(b),
                2 => serde_json::from_slice::<serde_json::Value>(b)
                    .and_then(|v| serde_json::to_string_pretty(&v))
                    .unwrap_or_else(|_| String::from_utf8_lossy(b).into_owned()),
                _ => String::from_utf8_lossy(b).into_owned(),
            };
            if c.protocol == "custom" && e.code == 2 {
                let decoded = if b.len() == e.bytes.len() {
                    layout::decode(&c.layout, b)
                        .map(|v| format!("{v:?}"))
                        .unwrap_or_else(|e| e)
                } else {
                    "Large record".into()
                };
                text = format!("{decoded}\n{text}");
            }

            (page, pages, text)
        };
        if !self.filter.is_empty() {
            rows.retain(|row| row.event.code == 0 || preview(row).2.contains(&self.filter));
        }
        let mut range = timeline_range(&rows, self.through);
        if rows.len() > TIMELINE_ROWS {
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(range.start > 0, Button::new("Older"))
                    .clicked()
                {
                    self.through = Some(rows[range.start - 1].id);
                }
                if ui
                    .add_enabled(range.end < rows.len(), Button::new("Newer"))
                    .clicked()
                {
                    self.through = rows.get(range.end + TIMELINE_ROWS - 1).map(|row| row.id)
                }
                if ui.button("Latest").clicked() {
                    self.through = None
                }
                ui.label(format!(
                    "{}–{} of {}",
                    range.start + 1,
                    range.end,
                    rows.len()
                ));
            });
            range = timeline_range(&rows, self.through);
        } else {
            self.through = None
        }
        // Recycle a fixed set of egui IDs. Latch the event identity on
        // press so a moving timeline can never redirect a release.
        let pressed = ui.input(|i| i.pointer.any_pressed());
        if pressed {
            self.pressed = None
        }
        ScrollArea::vertical()
            .id_salt("messages")
            .stick_to_bottom(c.scroll)
            .show(ui, |ui| {
                for (slot, row) in rows[range].iter().enumerate() {
                    let e = &row.event;
                    let (mut page, pages, text) = preview(row);
                    let mut clicked = |r: Response| {
                        if pressed && r.is_pointer_button_down_on() {
                            self.pressed = Some(row.id)
                        }
                        r.clicked()
                            && (!r.clicked_by(PointerButton::Primary)
                                || self.pressed == Some(row.id)
                                || r.has_focus()
                                    && r.ctx.input(|i| {
                                        i.key_pressed(Key::Enter) || i.key_pressed(Key::Space)
                                    }))
                    };
                    ui.push_id(slot, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.weak(&row.time);
                            ui.strong(&e.label);
                            if e.code != 0 {
                                ui.label(format!("{} B", e.bytes.len()));
                                if let Some(id) = e
                                    .label
                                    .strip_prefix("Event ")
                                    .and_then(|v| v.parse::<u64>().ok())
                                    && ready
                                    && row.session == current
                                    && let Some(ch) = self.channel.as_ref()
                                    && clicked(ui.button("ACK []"))
                                    && ch
                                        .send
                                        .try_send(Message {
                                            reply_id: Some(id),
                                            data: "[]".into(),
                                            ..Default::default()
                                        })
                                        .is_err()
                                {
                                    self.error = "Busy or disconnected".into()
                                }
                                if clicked(ui.small_button("Copy preview")) {
                                    ui.ctx().copy_text(text.clone())
                                }
                                if c.protocol == "raw"
                                    && matches!(e.code, 1 | 2)
                                    && clicked(ui.small_button("Load to resend"))
                                {
                                    self.composer.kind =
                                        if e.code == 1 { "text" } else { "hex" }.into();
                                    self.composer.data = if e.code == 1 {
                                        String::from_utf8_lossy(&e.bytes).into_owned()
                                    } else {
                                        ws::hex(&e.bytes)
                                    };
                                }
                            }
                        });
                        if !text.is_empty() {
                            ui.monospace(text);
                        }
                        if pages > 1 {
                            ui.horizontal(|ui| {
                                if clicked(ui.add_enabled(page > 0, Button::new("Previous"))) {
                                    page -= 1
                                }
                                ui.label(format!("Page {} of {pages}", page + 1));
                                if clicked(ui.add_enabled(page + 1 < pages, Button::new("Next"))) {
                                    page += 1
                                }
                                row.page.store(page, std::sync::atomic::Ordering::Relaxed)
                            });
                        }
                    });
                }
            });
    }
}
impl Tab {
    pub(super) fn socket_editor(
        &mut self,
        ui: &mut Ui,
        f: &mut Collection,
        id: usize,
        modal: bool,
    ) {
        self.started = true;
        let ctx = ui.ctx().clone();
        let busy = self.active.is_some();
        if !busy && let Some(Err(e)) = self.reply.take() {
            self.socket.channel = None;
            if let Ok(mut h) = self.socket.history.lock() {
                h.push(Event {
                    label: e,
                    code: 0,
                    bytes: vec![],
                    control: false,
                })
            }
        }
        let Some(d) = f.edits.requests.get_mut(&id) else {
            return;
        };
        let before = d.clone();
        let mut connect = false;
        let mut save = false;
        Panel::top("ws-head").show(ui, |ui| {
            ui.label(&self.trail);
            ui.horizontal(|ui| {
                if ui
                    .button(if busy { "Disconnect" } else { "Connect" })
                    .clicked()
                {
                    connect = true
                }
                if ui.button("Save").clicked() {
                    save = true
                }
                if ui
                    .add(TextEdit::singleline(&mut d.url).desired_width(f32::INFINITY))
                    .changed()
                {
                    d.method = if d.url.starts_with("wss:") {
                        "WSS"
                    } else {
                        "WS"
                    }
                    .into()
                }
            });
            if f.doc.entries[id].scripts {
                super::collection::script_notice(ui);
            }
        });
        let profile = f.edits.profile.as_deref().unwrap_or(&f.doc.profile);
        Panel::left("ws-composer")
            .default_size(410.)
            .resizable(true)
            .show(ui, |ui| {
                ScrollArea::vertical().show(ui, |ui| {
                    ui.collapsing("Upgrade headers, authentication and TLS", |ui| {
                        let mut remove = None;
                        for (i, h) in d.headers.iter_mut().enumerate() {
                            ui.horizontal(|ui| {
                                let mut include = !h.disabled;
                                if ui
                                    .checkbox(&mut include, "On")
                                    .on_hover_text("Include this header when connecting")
                                    .changed()
                                {
                                    h.disabled = !include
                                }
                                ui.add(TextEdit::singleline(&mut h.key).desired_width(110.));
                                ui.add(TextEdit::singleline(&mut h.value).desired_width(155.));
                                if ui.small_button("×").clicked() {
                                    remove = Some(i)
                                }
                            });
                        }
                        if let Some(i) = remove {
                            d.headers.remove(i);
                        }
                        if ui.button("Add header").clicked() {
                            d.headers.push(Default::default())
                        }
                        auth_ui::request(ui, d, profile, &f.doc.entries[id].folder);
                        self.tls_controls.owner = f.doc.path.clone();
                        self.tls_controls.vault = Some(f.vault.clone());
                        self.tls_controls
                            .edit(ui, &mut d.tls, profile.tls.as_deref(), true);
                    });
                    if let Some(c) = d.socket.as_mut() {
                        self.socket.compose(ui, c, busy, &f.doc)
                    }
                });
            });
        if let Some(c) = d.socket.as_mut() {
            CentralPanel::default().show(ui, |ui| self.socket.timeline(ui, c));
        }
        if *d != before {
            f.generation += 1
        }
        if save || !modal && ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::S)) {
            f.save(&ctx)
        }
        if connect {
            if busy {
                if let Some(ch) = self.socket.channel.take() {
                    ch.disconnect()
                }
                if self.prompt.is_some()
                    || self.inbox.is_some()
                        && self.socket.history.lock().is_ok_and(|h| h.rows.is_empty())
                {
                    self.active = None;
                    self.reply = Some(Err("Disconnected".into()))
                }
            } else if let Some(cfg) = f.edits[&id].socket.clone() {
                let history = self.socket.history.clone();
                let repaint = ctx.clone();
                let (channel, session) = ws::channel(move |event| {
                    if let Ok(mut h) = history.lock() {
                        h.push(event)
                    }
                    repaint.request_repaint()
                });
                self.socket.channel = Some(channel);
                self.socket.pending = Some((session, *cfg));
                self.dispatch(&ctx, Some((f, id)));
                self.socket.pending = None;
            }
            ctx.request_repaint()
        }
    }
}

#[test]
fn history_budget_releases() {
    let mut h = History::default();
    let event = |n| Event {
        label: "Received".into(),
        code: 2,
        bytes: vec![1; n],
        control: false,
    };
    for _ in 0..10000 {
        h.push(event(20))
    }
    assert_eq!((h.rows.len(), h.evicted), (1000, 9000));
    let rows = h.rows.iter().cloned().collect::<Vec<_>>();
    assert_eq!(timeline_range(&rows, None), 968..1000);
    assert_eq!(timeline_range(&rows, Some(rows[967].id)), 936..968);
    assert_eq!(timeline_range(&rows, Some(0)), 0..32);
    drop(rows);
    h.push(event(ws::LIMIT));
    assert_eq!(h.rows.len(), 1);
    let mut more: Vec<History> = (0..4).map(|_| History::default()).collect();
    for t in &mut more {
        t.push(event(ws::LIMIT))
    }
    assert_eq!(more[3].evicted, 1);
    drop(h);
    more[3].push(event(ws::LIMIT));
    assert_eq!(more[3].rows.len(), 1);
}
