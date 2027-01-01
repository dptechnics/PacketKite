//! One connect intent owns one handshake, stream or retry timer.
use super::{Config, LIMIT, Message, frame};
use crate::request::Plan;
use serde_json::{Value, json};
use std::collections::BTreeSet;
use tokio::io::AsyncWriteExt;
use tokio::{
    sync::{mpsc, oneshot},
    time::{Duration, Instant, sleep, sleep_until, timeout},
};
pub struct Event {
    pub label: String,
    pub code: u8,
    pub bytes: Vec<u8>,
    pub control: bool,
}
pub struct Channel {
    pub send: mpsc::Sender<Message>,
    stop: oneshot::Sender<()>,
}
impl Channel {
    pub fn disconnect(self) {
        let _ = self.stop.send(());
    }
}
pub struct Session {
    messages: mpsc::Receiver<Message>,
    stop: oneshot::Receiver<()>,
    report: Box<dyn Fn(Event) + Send + Sync>,
}
pub fn channel(report: impl Fn(Event) + Send + Sync + 'static) -> (Channel, Session) {
    let (send, messages) = mpsc::channel(1);
    let (tx, stop) = oneshot::channel();
    (
        Channel { send, stop: tx },
        Session {
            messages,
            stop,
            report: Box::new(report),
        },
    )
}
type Result<T> = std::result::Result<T, String>;
struct Protocol {
    ready: bool,
    opened: bool,
    heartbeat: Duration,
    deadline: Instant,
    next: u64,
    acks: BTreeSet<u64>,
    replies: BTreeSet<u64>,
    attachments: usize,
    total: usize,
}
impl Protocol {
    fn new() -> Self {
        Self {
            ready: false,
            opened: false,
            heartbeat: Duration::ZERO,
            deadline: Instant::now() + Duration::from_secs(15),
            next: 0,
            acks: Default::default(),
            replies: Default::default(),
            attachments: 0,
            total: 0,
        }
    }
    fn event(&mut self, c: &Config, m: &Message) -> Result<(String, Vec<Vec<u8>>)> {
        if m.data.len() > LIMIT {
            return Err("Event exceeds 4 MiB".into());
        }
        let mut args: Vec<&serde_json::value::RawValue> =
            serde_json::from_str(&m.data).map_err(|_| "Enter event arguments as a JSON array")?;
        let mut parts = vec![];
        if m.reply_id.is_none() {
            if m.event.is_empty() {
                return Err("Event name required".into());
            }
            parts.push(Value::String(m.event.clone()).to_string())
        }
        parts.extend(args.drain(..).map(|v| v.get().to_owned()));
        let mut files = vec![];
        let mut total = m.data.len();
        for line in m.attachment.lines().filter(|l| !l.trim().is_empty()) {
            if files.len() == 16
                || line.bytes().filter(u8::is_ascii_hexdigit).count() > (LIMIT - total) * 2
            {
                return Err("Too many attachments or event too large".into());
            }
            let file = crate::body::data::hex(line)?;
            total += file.len();
            parts.push(json!({"_placeholder":true,"num":files.len()}).to_string());
            files.push(file);
        }
        let prefix = match (m.reply_id.is_some(), files.is_empty()) {
            (false, true) => "42".into(),
            (true, true) => "43".into(),
            (false, false) => format!("45{}-", files.len()),
            (true, false) => format!("46{}-", files.len()),
        };
        let id = if let Some(id) = m.reply_id {
            if !self.replies.remove(&id) {
                return Err("Acknowledgement is no longer pending".into());
            }
            id.to_string()
        } else if m.ack {
            if self.acks.len() >= 256 {
                return Err("Too many pending acknowledgements".into());
            }
            self.next += 1;
            self.acks.insert(self.next);
            self.next.to_string()
        } else {
            String::new()
        };
        let packet = format!("{prefix}{}{id}[{}]", c.prefix(), parts.join(","));
        if packet.len() + files.iter().map(Vec::len).sum::<usize>() > LIMIT {
            return Err("Event too large".into());
        }
        Ok((packet, files))
    }
    fn receive(&mut self, c: &Config, op: u8, b: &[u8]) -> Result<String> {
        if op == 2 {
            if self.attachments == 0 {
                return Err("Unexpected binary attachment".into());
            }
            self.attachments -= 1;
            self.total += b.len();
            if self.total > LIMIT {
                return Err("Attachment set exceeds 4 MiB".into());
            }
            return Ok(format!("Binary attachment · {} left", self.attachments));
        }
        let s = std::str::from_utf8(b).map_err(|_| "Invalid packet")?;
        let mut s = s.strip_prefix('4').ok_or("Unsupported Engine.IO packet")?;
        let kind = s.as_bytes().first().copied().ok_or("Missing packet type")?;
        if !kind.is_ascii_digit() {
            return Err("Invalid Socket.IO packet".into());
        }
        s = &s[1..];
        if self.attachments != 0 {
            return Err("Missing attachments".into());
        }
        if matches!(kind, b'5' | b'6') {
            let (n, tail) = s.split_once('-').ok_or("Missing attachment count")?;
            self.attachments = n
                .parse()
                .ok()
                .filter(|v| (1..=16).contains(v))
                .ok_or("Invalid attachment count")?;
            self.total = b.len();
            s = tail;
        }
        let rest = s
            .strip_prefix(&c.prefix())
            .filter(|s| !s.starts_with('/'))
            .ok_or("Unexpected namespace")?;
        let json = rest.trim_start_matches(|c: char| c.is_ascii_digit());
        let id = &rest[..rest.len() - json.len()];
        match kind {
            b'4' => Err("Paused · namespace CONNECT_ERROR".into()),
            b'0' if !self.ready
                && id.is_empty()
                && serde_json::from_str::<Value>(json).is_ok_and(|v| v["sid"].is_string()) =>
            {
                self.ready = true;
                Ok("Namespace accepted".into())
            }
            b'1' => Err("Paused · namespace disconnected".into()),
            b'2' | b'5'
                if self.ready
                    && serde_json::from_str::<Vec<Value>>(json)
                        .is_ok_and(|a| a.first().is_some_and(Value::is_string)) =>
            {
                if !id.is_empty() {
                    let n = id.parse().map_err(|_| "Invalid event ID")?;
                    if self.replies.len() >= 256 {
                        self.replies.pop_first();
                    }
                    self.replies.insert(n);
                }
                Ok(format!("Event {id}"))
            }
            b'3' | b'6'
                if self.ready
                    && id.parse().is_ok_and(|n| self.acks.remove(&n))
                    && serde_json::from_str::<Vec<Value>>(json).is_ok() =>
            {
                Ok(format!("Acknowledged {id}"))
            }
            _ => Err("Unexpected Socket.IO packet".into()),
        }
    }
}
async fn write(w: &mut (impl AsyncWriteExt + Unpin), op: u8, data: &[u8]) -> Result<()> {
    timeout(Duration::from_secs(10), frame::write(w, op, data))
        .await
        .map_err(|_| "Write timed out")?
        .map_err(|e| e.to_string())
}
impl Session {
    fn log(&self, label: impl Into<String>, code: u8, bytes: Vec<u8>, control: bool) {
        (self.report)(Event {
            label: label.into(),
            code,
            bytes,
            control,
        })
    }
    fn status(&self, label: impl Into<String>) {
        self.log(label, 0, vec![], false)
    }
    pub async fn run(mut self, plan: Plan, c: Config) -> String {
        let mut attempt = 0u32;
        let mut lost = None;
        let mut connected = false;
        loop {
            self.status(if attempt == 0 {
                "Connecting".into()
            } else {
                format!("Retry {attempt}")
            });
            let outcome = tokio::select! {
            biased;
            _=&mut self.stop=>return "Disconnected".into(),
            r=timeout(Duration::from_secs(20),crate::transport::upgrade(&plan,&c.subprotocols))=>r.unwrap_or_else(|_|Err("Upgrade timed out".into()))
            };
            let mut ready = false;
            let error = match outcome {
                Ok((stream, status)) => {
                    self.status(status);
                    while self.messages.try_recv().is_ok() {}
                    match self.live(stream, &c, connected, lost, &mut ready).await {
                        Ok(()) => return "Disconnected".into(),
                        Err(e) => e,
                    }
                }
                Err(e) => e,
            };
            if ready {
                connected = true;
                attempt = 0;
                lost = Some(Instant::now())
            }
            if error.starts_with("HTTP 401")
                || error.starts_with("HTTP 403")
                || error.starts_with("HTTP 407")
                || error.starts_with("Paused")
                || error.contains("Digest")
            {
                return format!("Paused · {error}");
            }
            if !connected || !c.reconnect || c.attempts != 0 && attempt >= c.attempts {
                return format!("Failed · {error}");
            }
            attempt = attempt.saturating_add(1);
            self.status(format!("Lost · {error} · Waiting to retry {attempt}"));
            tokio::select! {_=&mut self.stop=>return "Disconnected".into(),_=sleep(Duration::from_millis(c.interval_ms.clamp(100,86400000)))=>{}}
        }
    }
    async fn send(
        report: &(dyn Fn(Event) + Send + Sync),
        w: &mut (impl AsyncWriteExt + Unpin),
        state: &mut Protocol,
        c: &Config,
        m: &Message,
    ) -> Result<()> {
        let log = |label: &str, code, bytes, control| {
            report(Event {
                label: label.into(),
                code,
                bytes,
                control,
            })
        };
        if c.protocol == "socket.io" {
            let (text, files) = match state.event(c, m) {
                Ok(event) => event,
                Err(e) => {
                    log(&e, 255, vec![], false);
                    return Ok(());
                }
            };
            write(w, 1, text.as_bytes()).await?;
            log("Sent event", 1, text.into_bytes(), false);
            for b in files {
                write(w, 2, &b).await?;
                log("Sent attachment", 2, b, false)
            }
        } else {
            let (op, b) = match m.payload(c) {
                Ok(packet) => packet,
                Err(e) => {
                    log(&e, 255, vec![], false);
                    return Ok(());
                }
            };
            write(w, op, &b).await?;
            log("Sent", op, b, false)
        }
        Ok(())
    }
    async fn live(
        &mut self,
        stream: impl tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin,
        c: &Config,
        recovery: bool,
        lost: Option<Instant>,
        ready: &mut bool,
    ) -> Result<()> {
        let (mut r, mut w) = tokio::io::split(stream);
        let mut reader = frame::Reader::default();
        let sio = c.protocol == "socket.io";
        let mut state = Protocol::new();
        state.ready = !sio;
        loop {
            if state.ready && !*ready {
                *ready = true;
                self.status(lost.map_or_else(
                    || "Open".into(),
                    |t| format!("Open · recovered after {} ms", t.elapsed().as_millis()),
                ));
                for m in &c.messages {
                    if if recovery {
                        m.on_reconnect
                    } else {
                        m.on_connect
                    } {
                        tokio::select! {_=&mut self.stop=>return Ok(()),result=Self::send(&self.report,&mut w,&mut state,c,m)=>result.map_err(|e|format!("Paused · trigger {} · {e}",m.name))?}
                    }
                }
            }
            let read = reader.read(&mut r);
            tokio::pin!(read);
            let (op, b) = loop {
                tokio::select! {
                biased;
                _=&mut self.stop=>{
                self.status("Closing");
                let _=timeout(Duration::from_secs(2),async{write(&mut w,8,&1000u16.to_be_bytes()).await?;let _=read.await;Ok::<_,String>(())}).await;
                return Ok(())
                }
                _=sleep_until(state.deadline),if sio=>return Err("Engine.IO heartbeat or handshake timed out".into()),
                result=&mut read=>break result.map_err(|e|e.to_string())?,
                msg=self.messages.recv(),if state.ready=>{
                let Some(m)=msg else{return Ok(())};
                tokio::select!{_=&mut self.stop=>return Ok(()),result=Self::send(&self.report,&mut w,&mut state,c,&m)=>result?}
                }
                }
            };
            match op {
                8 => {
                    let _ = write(&mut w, 8, &b).await;
                    return Err(if b.len() >= 2 {
                        let code = u16::from_be_bytes([b[0], b[1]]);
                        format!(
                            "{}Close {code} {}",
                            if matches!(code, 1008 | 4001 | 4401 | 4403) {
                                "Paused · "
                            } else {
                                ""
                            },
                            String::from_utf8_lossy(&b[2..])
                        )
                    } else {
                        "Peer closed".into()
                    });
                }
                9 => {
                    write(&mut w, 10, &b).await?;
                    self.log("Ping / Pong", 9, b, true)
                }
                10 => self.log("Pong", 10, b, true),
                _ if !sio => self.log("Received", op, b, false),
                1 if b == b"1" => {
                    self.log("Engine.IO CLOSE", 1, b, true);
                    let _ = timeout(
                        Duration::from_secs(2),
                        write(&mut w, 8, &1000u16.to_be_bytes()),
                    )
                    .await;
                    return Ok(());
                }
                1 if !state.opened => {
                    let open: Value = serde_json::from_slice(
                        b.strip_prefix(b"0").ok_or("Expected Engine.IO OPEN")?,
                    )
                    .map_err(|_| "Invalid OPEN")?;
                    let timer = |k: &str| {
                        open[k]
                            .as_u64()
                            .filter(|n| (1..=86400000).contains(n))
                            .ok_or("Invalid heartbeat")
                    };
                    if !open["sid"].is_string() {
                        return Err("Missing Engine.IO session".into());
                    }
                    state.heartbeat =
                        Duration::from_millis(timer("pingInterval")? + timer("pingTimeout")?);
                    state.deadline = Instant::now() + state.heartbeat;
                    state.opened = true;
                    self.log("Engine.IO OPEN", 1, b, true);
                    if !c.namespace_auth.is_empty()
                        && !serde_json::from_str::<Value>(&c.namespace_auth)
                            .is_ok_and(|v| v.is_object())
                    {
                        return Err("Invalid namespace auth object".into());
                    }
                    write(
                        &mut w,
                        1,
                        format!("40{}{}", c.prefix(), c.namespace_auth).as_bytes(),
                    )
                    .await?;
                }
                1 if b == b"2" => {
                    write(&mut w, 1, b"3").await?;
                    state.deadline = Instant::now() + state.heartbeat;
                    self.log("Engine.IO ping / pong", 1, b, true)
                }
                _ => {
                    let was = state.ready;
                    let label = state.receive(c, op, &b);
                    self.log(label.as_deref().unwrap_or("Rejected packet"), op, b, !was);
                    label?;
                }
            }
        }
    }
}
