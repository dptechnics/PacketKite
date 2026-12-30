//! A window owns all recording slots. Clearing drops them, so a late worker
//! can never insert a completion into a new recording.
use super::{Job, done, unique};
use egui::*;
use packetkite::body::store::Pack;
use packetkite::{
    request::Plan,
    transport::{
        Reply,
        capture::{Request, Response},
    },
};
use std::{
    sync::{Arc, OnceLock, Weak},
    time::Instant,
};
use time::OffsetDateTime;
pub(crate) mod har;
#[cfg(test)]
mod tests;

const LIMIT: usize = 256;
#[derive(Default)]
struct Slot {
    pack: Pack,
    entry: OnceLock<Entry>,
}
struct Entry {
    id: u64,
    at: OffsetDateTime,
    start: Instant,
    request: Request,
    result: OnceLock<Outcome>,
}
struct Outcome {
    ms: u64,
    reply: Result<Response, &'static str>,
}
pub(super) struct Ticket(Weak<Slot>);
pub(super) struct Recording(Weak<Slot>, Context);
impl Ticket {
    pub(super) fn begin(self, plan: &Plan, ctx: &Context) -> Option<Recording> {
        let slot = self.0.upgrade()?;
        slot.entry
            .set(Entry {
                id: unique(),
                at: OffsetDateTime::now_utc(),
                start: Instant::now(),
                request: Request::capture(plan),
                result: OnceLock::new(),
            })
            .ok()?;
        ctx.request_repaint();
        Some(Recording(self.0, ctx.clone()))
    }
}
impl Recording {
    pub(super) async fn finish(self, result: &Result<Reply, String>) {
        if let Some(slot) = self.0.upgrade()
            && let Some(e) = slot.entry.get()
        {
            let ms = e.start.elapsed().as_millis() as u64;
            let reply = match result {
                Ok(r) => Ok(e.request.response(r, &slot.pack).await),
                Err(message) => Err(if message.to_ascii_lowercase().contains("timed out") {
                    "Timed out"
                } else if message.contains("DNS") {
                    "DNS or connection failed"
                } else if message.starts_with("TLS") {
                    "TLS failed"
                } else if message.contains("edirect") {
                    "Redirect stopped"
                } else {
                    "HTTP request failed"
                }),
            };
            let _ = e.result.set(Outcome { ms, reply });
        }
    }
}
impl Drop for Recording {
    fn drop(&mut self) {
        if let Some(slot) = self.0.upgrade()
            && let Some(e) = slot.entry.get()
        {
            let _ = e.result.set(Outcome {
                ms: e.start.elapsed().as_millis() as u64,
                reply: Err("Cancelled"),
            });
            self.1.request_repaint();
        }
    }
}

#[derive(Default)]
pub(super) struct PanelState {
    pack: Pack,
    offset: u64,
    open: bool,
    height: Option<f32>,
    resizing: Option<(f32, f32)>,
    keep: bool,
    rows: Vec<Arc<Slot>>,
    selected: Option<u64>,
    pending: bool,
    reading: Option<Job<Result<String, String>>>,
    details: String,
    exporting: Option<Job<Result<bool, String>>>,
    notice: String,
}
impl PanelState {
    pub(super) fn ticket(&mut self) -> Option<Ticket> {
        if !self.keep {
            return None;
        }
        self.rows
            .retain(|s| s.entry.get().is_some() || Arc::weak_count(s) > 0);
        if self.rows.len() >= LIMIT {
            self.keep = false;
            self.notice = "Recording stopped at 256. Clear to make room.".into();
            return None;
        }
        let slot = Arc::new(Slot {
            pack: self.pack.clone(),
            ..Default::default()
        });
        let ticket = Ticket(Arc::downgrade(&slot));
        self.rows.push(slot);
        Some(ticket)
    }
    #[cfg(test)]
    pub(super) fn test_archive(&self) -> String {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("redacted.har");
        har::write(&path, &self.rows).unwrap();
        std::fs::read_to_string(path).unwrap()
    }
    fn clear(&mut self) {
        self.rows.clear();
        self.pack = Pack::default();
        self.offset = 0;
        self.pending = false;
        self.selected = None;
        self.reading = None;
        self.details.clear();
        self.notice.clear();
    }
    fn inspect(&mut self, ctx: &Context, slot: Arc<Slot>) {
        let Some(e) = slot.entry.get() else { return };
        if self.selected != Some(e.id) {
            self.offset = 0;
        }
        let offset = self.offset;
        self.selected = Some(e.id);
        self.pending = e.result.get().is_none();
        self.details.clear();
        self.reading = Some(Job::blocking(ctx, move || har::inspect(&slot, offset)));
    }
    pub(super) fn show(&mut self, ui: &mut Ui) {
        if let Some(result) = done(&mut self.exporting) {
            self.notice = match result {
                Ok(true) => "HAR exported".into(),
                Ok(false) => String::new(),
                Err(e) => e,
            }
        }
        if let Some(result) = done(&mut self.reading) {
            self.details = result.unwrap_or_else(|e| e)
        }
        let mut rows: Vec<_> = self
            .rows
            .iter()
            .filter_map(|s| Some((s, s.entry.get()?)))
            .collect();
        rows.sort_by_key(|(_, e)| (e.start, e.id));
        let mut clear = false;
        let mut inspect = rows
            .iter()
            .find(|(_, e)| self.pending && self.selected == Some(e.id) && e.result.get().is_some())
            .map(|(s, _)| Arc::clone(s));
        let panel = Panel::bottom(if self.open {
            "http-logbook"
        } else {
            "http-logbook-bar"
        });
        let max_height = (ui.available_height() * 0.55).max(154.);
        let height = self.height.unwrap_or(205.).clamp(154., max_height);
        let panel = panel
            .resizable(false)
            .exact_size(if self.open { height } else { 30. });
        panel.show(ui, |ui| {
            if self.open { ui.set_min_height(ui.available_height()); }
            ui.horizontal(|ui| {
                let arrow = if self.open { "▼" } else { ">" };
                let title = format!("{arrow} Logbook ({})", rows.len());
                if ui.selectable_label(self.open, title).clicked() {
                    self.open = !self.open;
                    ui.ctx().request_repaint();
                }
                ui.checkbox(&mut self.keep, "Keep log")
                    .on_hover_text("Record future HTTP requests in this window until it closes. Stops at 256 entries. Review redacted data before sharing.");
                clear = ui.add_enabled(!rows.is_empty(),Button::new("Clear log")).on_disabled_hover_text("The log is empty.").clicked();
                let ready = rows.iter().any(|(_, e)| e.result.get().is_some());
                let button = ui.add_enabled(ready && self.exporting.is_none(), Button::new("Export HAR…"));
                if button.on_disabled_hover_text(if self.exporting.is_some(){"Export in progress."}else if !self.keep && rows.is_empty(){"Enable Keep log and send a request before exporting."}else{"Waiting for a completed request."}).on_hover_text("Export completed entries. Review before sharing. Bodies may contain sensitive data.").clicked() {
                    let complete = rows.iter().filter(|(_, e)| e.result.get().is_some())
                        .map(|(s, _)| Arc::clone(s)).collect();
                    self.notice.clear();
                    self.exporting = Some(Job::spawn(ui.ctx(), har::choose(complete)))
                }
                if self.exporting.is_some() {ui.spinner();}
                ui.add(Label::new(&self.notice).truncate()).on_hover_text(&self.notice);
            });
            if !self.open {return}
            let (rect,grip)=ui.allocate_exact_size(vec2(ui.available_width(),9.),Sense::drag());
            let grip=grip.on_hover_cursor(CursorIcon::ResizeVertical).on_hover_text("Drag to resize Logbook");
            let color=ui.style().interact(&grip).fg_stroke.color;
            ui.painter().hline(rect.x_range(),rect.center().y,ui.visuals().widgets.noninteractive.bg_stroke);
            ui.painter().rect_filled(Rect::from_center_size(rect.center(),vec2(40.,4.)),2.,color);
            let (pressed,down,position)=ui.input(|i|(i.pointer.primary_pressed(),i.pointer.primary_down(),i.pointer.interact_pos()));
            if !down { self.resizing=None; }
            if let Some(pos)=position {
                if pressed && rect.contains(pos) && ui.is_enabled() {
                    self.resizing=Some((pos.y,height));
                }
                if let Some((origin,size))=self.resizing {
                    let next=(size+origin-pos.y).clamp(154.,max_height);
                    if next!=height {self.height=Some(next);ui.ctx().request_repaint();}
                }
            }
            if rows.is_empty() {
                ui.weak(if self.keep {"Recording future requests in this window. History is discarded on close."} else {"Enable Keep log to inspect future requests here. History is discarded on close."});
                return
            }
            ui.columns(2, |cols| {
                cols[0].monospace("UTC       Method  Status   Duration       Size  URL");
                ScrollArea::vertical().id_salt("records").show_rows(&mut cols[0],22.,rows.len(),|ui,range| {
                    for i in range {
                        let (s,e)=rows[i];
                        let button=Button::selectable(self.selected==Some(e.id),RichText::new(e.line()).monospace());
                        if ui.add_sized([ui.available_width(),22.],button.truncate())
                            .on_hover_text(&e.request.url).clicked(){inspect=Some(s.clone())}
                    }
                });
                let ui=&mut cols[1];
                if self.reading.is_some(){ui.spinner();}
                else if self.selected.is_none(){ui.weak("Select an exchange to inspect its redacted request and response.");}
                else{
                    if let Some((s,e))=rows.iter().find(|(_,e)|Some(e.id)==self.selected)
                        && let Some(body)=e.result.get().and_then(|r|r.reply.as_ref().ok()).and_then(|r|r.body.as_ref())
                        && body.size()>har::PAGE {
                        ui.horizontal(|ui|{
                            if ui.add_enabled(self.offset>0,Button::new("Previous")).clicked(){self.offset=self.offset.saturating_sub(har::PAGE);inspect=Some((*s).clone());}
                            if ui.add_enabled(self.offset+har::PAGE<body.size(),Button::new("Next")).clicked(){self.offset+=har::PAGE;inspect=Some((*s).clone());}
                            ui.label(format!("Page {} / {}",self.offset/har::PAGE+1,body.size().div_ceil(har::PAGE)));
                        });
                    }
                    ScrollArea::both().id_salt(("exchange",self.selected,self.offset)).show(ui,|ui|{ui.monospace(&self.details);});}
            });
        });
        if clear {
            self.clear()
        } else if let Some(s) = inspect {
            self.inspect(ui.ctx(), s)
        }
    }
}
impl Entry {
    fn line(&self) -> String {
        let (status, duration, size) = match self.result.get() {
            None => ("Pending".to_owned(), String::new(), String::new()),
            Some(r) => {
                let (code, size) = match &r.reply {
                    Ok(v) => (
                        if v.interrupted.is_some() {
                            format!("{} !", v.status)
                        } else {
                            v.status.to_string()
                        },
                        format!("{} B", v.bytes),
                    ),
                    Err(reason) => (
                        if *reason == "Cancelled" {
                            "Cancel"
                        } else if *reason == "Timed out" {
                            "Timeout"
                        } else {
                            "Error"
                        }
                        .into(),
                        String::new(),
                    ),
                };
                (code, format!("{} ms", r.ms), size)
            }
        };
        format!(
            "{:02}:{:02}:{:02}  {:7} {:7} {:>8} {:>10}  {}",
            self.at.hour(),
            self.at.minute(),
            self.at.second(),
            self.request.method,
            status,
            duration,
            size,
            self.request.url
        )
    }
}
