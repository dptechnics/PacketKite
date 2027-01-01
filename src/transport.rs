//! Direct, single-exchange HTTP. Dropping the exchange also cancels the IO driver.
#[path = "capture.rs"]
pub mod capture;
#[path = "hops.rs"]
mod hops;
mod upgrade;
use crate::request::Plan;
use http_body_util::BodyExt;
use hyper::{Response, body::Incoming, client::conn};
use hyper_util::rt::{TokioExecutor, TokioIo};
use rustls::{
    RootCertStore,
    pki_types::{CertificateDer, ServerName},
};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::{
    io::{AsyncRead, AsyncWrite},
    net::TcpStream,
    time::timeout,
};
use tokio_rustls::TlsConnector;
pub(crate) use upgrade::upgrade;

#[cfg(test)]
tokio::task_local! {pub(crate) static FULL_AFTER:usize;}
pub const PREVIEW: usize = 512 * 1024;
static CACHE: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(8 * 1024 * 1024);

/// Preview cache capacity held by active or completed exchanges.
#[cfg(feature = "review")]
pub fn preview_bytes() -> usize {
    8 * 1024 * 1024 - CACHE.available_permits()
}

/// Charge retained capacity in geometric steps. If full, keep the prefix and
/// continue draining the wire. Permits follow the reply, including cancellation.
#[derive(Debug, Default)]
struct Reservation<'a>(Option<tokio::sync::SemaphorePermit<'a>>);
impl<'a> Reservation<'a> {
    fn append(&mut self, cache: &'a tokio::sync::Semaphore, buffer: &mut Vec<u8>, data: &[u8]) {
        let end = buffer.len() + data.len().min(PREVIEW - buffer.len());
        let held = self.0.as_ref().map_or(0, |p| p.num_permits());
        if end > held {
            let capacity = end.next_power_of_two().max(8);
            if let Ok(extra) = cache.try_acquire_many((capacity - held) as u32) {
                match &mut self.0 {
                    Some(p) => p.merge(extra),
                    None => self.0 = Some(extra),
                }
                buffer.reserve_exact(capacity - buffer.len());
            } else {
                buffer.extend_from_slice(&data[..held - buffer.len()]);
                return;
            }
        }
        buffer.extend_from_slice(&data[..end - buffer.len()]);
    }
}
#[test]
fn preview_budget_is_shared_and_released() {
    let cache = tokio::sync::Semaphore::new(16);
    let mut second = Reservation::default();
    let mut b = Vec::new();
    {
        let mut first = Reservation::default();
        let mut a = Vec::new();
        first.append(&cache, &mut a, b"12345678");
        second.append(&cache, &mut b, b"abcdefgh");
        first.append(&cache, &mut a, b"9");
        assert_eq!(a, b"12345678");
        assert_eq!(cache.available_permits(), 0);
    }
    second.append(&cache, &mut b, b"i");
    assert_eq!(b, b"abcdefghi");
    drop(second);
    assert_eq!(cache.available_permits(), 16);
}

/// Evidence from the very stream handed to Hyper. Missing values remain unknown.
#[derive(Clone, Debug)]
pub struct Tls {
    pub evidence: crate::tls::Evidence,
    pub protocol: Option<rustls::ProtocolVersion>,
    pub cipher: Option<rustls::CipherSuite>,
    pub group: Option<rustls::NamedGroup>,
    pub alpn: Option<Vec<u8>>,
    pub chain: Arc<[CertificateDer<'static>]>,
    pub handshake: Option<rustls::HandshakeKind>,
    pub duration: Duration,
}

// Response bytes may echo a credential even on a seemingly ordinary endpoint.
impl std::fmt::Debug for Reply {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Reply")
            .field("status", &self.status)
            .field("bytes", &self.bytes)
            .finish_non_exhaustive()
    }
}

/// Live response metadata only. Cookie values are never retained here.
/// Neither this snapshot nor its timing breakdown is persisted in Previous.
pub struct ResponseDetails {
    /// Time from the start of the exchange to the final response headers.
    pub headers_after: Duration,
    pub cookie_count: usize,
    pub cookies: Vec<CookieSummary>,
}
pub struct CookieSummary {
    pub name: String,
    pub secure: bool,
    pub http_only: bool,
}
impl ResponseDetails {
    fn observe_cookie(&mut self, value: &hyper::header::HeaderValue) {
        self.cookie_count += 1;
        if self.cookies.len() >= 64 || value.as_bytes().len() > 4096 {
            return;
        }
        if let Ok(line) = value.to_str()
            && let Ok(cookie) = cookie_store::RawCookie::parse(line)
        {
            self.cookies.push(CookieSummary {
                name: cookie.name().chars().take(128).collect(),
                secure: cookie.secure() == Some(true),
                http_only: cookie.http_only() == Some(true),
            });
        }
    }
}
pub struct Reply {
    pub details: Option<ResponseDetails>,
    pub redirects: u8,
    pub spool: Option<Arc<crate::body::store::Spool>>,
    pub saved: bool,
    pub invalid_json: bool,
    pub history: Option<crate::tls::Summary>,
    pub sensitive: bool,
    pub omitted: bool,
    pub timestamp: u64,
    pub status: hyper::StatusCode,
    pub version: hyper::Version,
    pub headers: String,
    pub elapsed: Duration,
    pub bytes: u64,
    pub preview: Vec<u8>,
    reservation: Reservation<'static>,
    pub tls: Option<Tls>,
    pub interrupted: Option<String>,
}

/// Metadata of a previous result. Does not include transport handles or a send plan.
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct Previous {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub handshake: Option<crate::tls::Summary>,
    #[serde(default)]
    pub omitted: bool,
    pub timestamp: u64,
    pub status: u16,
    pub version: String,
    pub headers: String,
    pub elapsed: Duration,
    pub bytes: u64,
    pub stored: usize,
    pub interrupted: Option<String>,
}
impl Reply {
    pub fn previous(&self) -> Previous {
        let headers = self
            .headers
            .lines()
            .map(|line| {
                if let Some((name, _)) = line.split_once(':')
                    && matches!(
                        name.to_ascii_lowercase().as_str(),
                        "set-cookie"
                            | "cookie"
                            | "authorization"
                            | "proxy-authorization"
                            | "authentication-info"
                            | "proxy-authentication-info"
                    )
                {
                    return format!("{name}: [redacted]\n");
                }
                format!("{line}\n")
            })
            .collect();
        Previous {
            handshake: if self.sensitive {
                None
            } else {
                self.tls
                    .as_ref()
                    .map(|t| t.evidence.summary.clone())
                    .or_else(|| self.history.clone())
            },
            omitted: self.sensitive || self.omitted,
            timestamp: self.timestamp,
            status: self.status.as_u16(),
            version: format!("{:?}", self.version),
            headers: if self.sensitive {
                String::new()
            } else {
                headers
            },
            elapsed: self.elapsed,
            bytes: self.bytes,
            stored: if self.sensitive {
                0
            } else {
                self.preview.len()
            },
            interrupted: self
                .interrupted
                .as_ref()
                .map(|_| "Incomplete download".into()),
        }
    }
}
impl Previous {
    /// Charge the same global cache as a live exchange before reading a saved preview.
    pub fn restore(&self, reader: impl std::io::Read) -> Result<Reply, String> {
        use std::io::Read;
        if self.stored > PREVIEW || self.stored as u64 > self.bytes {
            return Err("Invalid preview size".into());
        }
        let mut reservation = Reservation::default();
        if self.stored > 0 {
            reservation.0 = Some(
                CACHE
                    .try_acquire_many(self.stored as u32)
                    .map_err(|_| "Preview budget in use")?,
            );
        }
        let mut preview = vec![0; self.stored];
        reader
            .take(self.stored as u64)
            .read_exact(&mut preview)
            .map_err(|e| e.to_string())?;
        use hyper::Version;
        let version = match self.version.as_str() {
            "HTTP/1.0" => Version::HTTP_10,
            "HTTP/1.1" => Version::HTTP_11,
            "HTTP/2.0" | "HTTP/2" => Version::HTTP_2,
            _ => return Err("Unknown HTTP version".into()),
        };
        Ok(Reply {
            details: None,
            redirects: 0,
            spool: None,
            saved: false,
            invalid_json: false,
            history: self.handshake.clone(),
            omitted: self.omitted,
            sensitive: self.omitted,
            timestamp: self.timestamp,
            status: hyper::StatusCode::from_u16(self.status).map_err(|e| e.to_string())?,
            version,
            headers: self.headers.clone(),
            elapsed: self.elapsed,
            bytes: self.bytes,
            preview,
            reservation,
            tls: None,
            interrupted: self.interrupted.clone(),
        })
    }
}

/// Direct connections use bundled Mozilla roots. Redirect following is opt-in.
pub async fn send(plan: Plan) -> Result<Reply, String> {
    exchange(
        plan,
        RootCertStore::from_iter(webpki_roots::TLS_SERVER_ROOTS.iter().cloned()),
    )
    .await
}

// Scan late textual credentials across frames without decoding binary payloads.
// Limit scratch space to one block plus overlap.
fn late_marker(tail: &mut Vec<u8>, data: &[u8]) -> bool {
    for chunk in data.chunks(65536) {
        tail.extend_from_slice(chunk);
        tail.make_ascii_lowercase();
        if hops::markers(tail) {
            return true;
        }
        tail.drain(..tail.len().saturating_sub(16));
    }
    false
}

async fn exchange(plan: Plan, roots: RootCertStore) -> Result<Reply, String> {
    let start = Instant::now();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(30);
    let invalid_json = plan.1.body.as_ref().is_some_and(|b| {
        !b.disabled
            && b.mode == crate::body::Mode::Json
            && b.text.len() <= 1 << 20
            && serde_json::from_str::<&serde_json::value::RawValue>(&b.text).is_err()
    });
    let received = plan.1.progress.2.clone();
    let first = plan.1.progress.3.clone();
    let mut target = if let Some(dest) = plan.1.download.clone() {
        Some(
            tokio::task::spawn_blocking(move || {
                if dest.try_exists().map_err(|_| "Cannot check destination")? {
                    return Err("Choose a new file. Nothing sent.".to_owned());
                }
                let folder = dest.parent().ok_or("Invalid folder")?;
                #[cfg(windows)]
                let file = {
                    use std::os::windows::fs::OpenOptionsExt;
                    // Exclusive handle owns cleanup, including termination. Never unlink
                    // this name on Drop, as it may have been reused after handle close.
                    const DELETE_ON_CLOSE: u32 = 0x04000000;
                    tempfile::Builder::new()
                        .prefix(".packetkite-")
                        .disable_cleanup(true)
                        .make_in(folder, |p| {
                            std::fs::OpenOptions::new()
                                .create_new(true)
                                .write(true)
                                .share_mode(0)
                                .custom_flags(DELETE_ON_CLOSE)
                                .open(p)
                        })
                };
                #[cfg(not(windows))]
                let file = tempfile::NamedTempFile::new_in(folder);
                let file = file.map_err(|e| format!("Cannot create download: {e}"))?;
                let (file, temp) = file.into_parts();
                Ok((tokio::fs::File::from_std(file), temp, dest))
            })
            .await
            .map_err(|_| "Cannot prepare download")??,
        )
    } else {
        None
    };
    let (mut response, tls, driver, sensitive, redirects) =
        tokio::time::timeout_at(deadline, hops::run(plan, roots))
            .await
            .map_err(|_| "Timed out waiting for response")??;
    let mut details = ResponseDetails {
        headers_after: start.elapsed(),
        cookie_count: 0,
        cookies: vec![],
    };
    let mut reply = Reply {
        details: None,
        redirects,
        spool: None,
        saved: false,
        invalid_json,
        history: None,
        sensitive,
        omitted: false,
        timestamp: std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs(),
        status: response.status(),
        version: response.version(),
        headers: String::new(),
        elapsed: Duration::ZERO,
        bytes: 0,
        preview: vec![],
        reservation: Reservation::default(),
        tls,
        interrupted: None,
    };
    for (name, value) in response.headers() {
        use std::fmt::Write;
        if name == hyper::header::SET_COOKIE {
            details.observe_cookie(value);
        }
        if matches!(
            name.as_str(),
            "cookie"
                | "set-cookie"
                | "authorization"
                | "proxy-authorization"
                | "authentication-info"
                | "proxy-authentication-info"
        ) {
            reply.sensitive = true;
            let _ = writeln!(reply.headers, "{name}: [redacted]");
            continue;
        }
        let _ = writeln!(
            reply.headers,
            "{name}: {}",
            value.to_str().unwrap_or("[binary value]")
        );
    }
    reply.details = Some(details);
    reply.sensitive |= hops::sensitive(&reply.headers);
    let mut writer = crate::body::store::Writer::default();
    let mut tail = Vec::new();
    loop {
        match tokio::time::timeout_at(deadline, response.body_mut().frame()).await {
            Ok(Some(Ok(frame))) => {
                if let Some(data) = frame.data_ref() {
                    if !data.is_empty() && first.get().is_none() {
                        let _ = first.set(data[..data.len().min(1024)].to_vec());
                    }
                    if let Some((file, _, _)) = &mut target {
                        use tokio::io::AsyncWriteExt;
                        #[cfg(test)]
                        if FULL_AFTER
                            .try_with(|n| reply.bytes >= *n as u64)
                            .unwrap_or(false)
                        {
                            reply.interrupted = Some(format!(
                                "Download write failed: {}",
                                std::io::Error::from(std::io::ErrorKind::StorageFull)
                            ));
                            break;
                        }
                        if let Err(e) = file.write_all(data).await {
                            reply.interrupted = Some(format!("Download write failed: {e}"));
                            break;
                        }
                    } else if !reply.sensitive && reply.bytes + data.len() as u64 > PREVIEW as u64 {
                        let first = reply.bytes <= PREVIEW as u64;
                        if first
                            && (reply.preview.len() as u64 != reply.bytes
                                || late_marker(&mut tail, &reply.preview))
                            || late_marker(&mut tail, data)
                        {
                            reply.sensitive = true;
                            writer = Default::default();
                        } else {
                            writer.push(&reply.preview, data).await
                        }
                    }
                    if reply.bytes == reply.preview.len() as u64 && reply.preview.len() < PREVIEW {
                        reply.reservation.append(&CACHE, &mut reply.preview, data);
                    }
                    reply.bytes += data.len() as u64;
                    received.store(reply.bytes, std::sync::atomic::Ordering::Relaxed);
                }
            }
            Ok(None) => break,
            Ok(Some(Err(e))) => {
                reply.interrupted = Some(format!("Body interrupted: {e}"));
                break;
            }
            Err(_) => {
                reply.interrupted = Some("Download timed out".into());
                break;
            }
        }
    }
    reply.spool = writer.finish().await.map(Arc::new);
    if reply.interrupted.is_none()
        && let Some((mut f, tmp, path)) = target
    {
        use tokio::io::AsyncWriteExt;
        if f.flush().await.is_ok() {
            // Keep the exclusive Windows handle live through no-clobber publication.
            // No detached worker can publish after a cancelled await.
            #[cfg(windows)]
            let result = std::fs::hard_link(&tmp, path);
            #[cfg(not(windows))]
            let result = {
                drop(f);
                tmp.persist_noclobber(path).map_err(|e| e.error)
            };
            match result {
                Ok(()) => reply.saved = true,
                Err(e) => {
                    reply.interrupted = Some(format!("Cannot publish completed download: {e}"))
                }
            }
        }
        if !reply.saved && reply.interrupted.is_none() {
            reply.interrupted = Some("Cannot publish download. Choose a new file.".into())
        }
    }
    reply.sensitive |= hops::sensitive(&reply.headers)
        || hops::sensitive(&String::from_utf8_lossy(&reply.preview));
    if reply.sensitive {
        reply.spool = None;
    }
    if reply.interrupted.is_none() {
        driver.recycle();
    }
    reply.elapsed = start.elapsed();
    Ok(reply)
}

type Http1 = conn::http1::SendRequest<crate::body::wire::Upload>;
struct Task(tokio::task::JoinHandle<Result<(), hyper::Error>>);
impl Drop for Task {
    fn drop(&mut self) {
        self.0.abort()
    }
}
#[derive(PartialEq)]
struct Key {
    origin: String,
    policy: crate::tls::Policy,
    files: [u8; 32],
}
struct Expiry(tokio::task::JoinHandle<()>);
impl Drop for Expiry {
    fn drop(&mut self) {
        self.0.abort()
    }
}
struct Idle {
    _expiry: Expiry,
    key: Key,
    tx: Http1,
    task: Task,
    tls: Tls,
    since: Instant,
}
/// One optional idle HTTP/1.1 TLS connection. Owned by one live collection or tab.
#[derive(Clone, Default)]
pub struct Pool(Arc<std::sync::Mutex<Option<Box<Idle>>>>);
struct Driver {
    _task: Task,
    reuse: Option<(Pool, Key, Http1, Tls)>,
}
impl Driver {
    fn recycle(self) {
        if let Some((pool, key, tx, tls)) = self.reuse
            && !tx.is_closed()
        {
            let since = Instant::now();
            let weak = Arc::downgrade(&pool.0);
            let timer = tokio::spawn(async move {
                tokio::time::sleep(Duration::from_secs(15)).await;
                if let Some(slot) = weak.upgrade()
                    && let Ok(mut s) = slot.lock()
                    && s.as_ref().is_some_and(|i| i.since == since)
                {
                    s.take();
                }
            });
            if let Ok(mut slot) = pool.0.lock() {
                *slot = Some(Box::new(Idle {
                    _expiry: Expiry(timer),
                    key,
                    tx,
                    tls,
                    task: self._task,
                    since,
                }));
            }
        }
    }
}
impl Plan {
    /// Attach local inputs after user approval. Portable policy was resolved at Send.
    pub fn bind_tls(
        &mut self,
        origin: String,
        files: crate::tls::Files,
        trace: crate::tls::Trace,
        pool: Option<Pool>,
    ) {
        let t = &mut self.1.tls;
        t.approved_origin = Some(origin);
        t.files = files;
        t.trace = trace;
        t.pool = pool;
    }
}
fn origin_form(request: &mut hyper::Request<crate::body::wire::Upload>) {
    *request.uri_mut() = request
        .uri()
        .path_and_query()
        .cloned()
        .unwrap_or_else(|| hyper::http::uri::PathAndQuery::from_static("/"))
        .into();
}

async fn connect(
    plan: hyper::Request<crate::body::wire::Upload>,
    roots: RootCertStore,
    ctx: &crate::tls::Context,
) -> Result<(Response<Incoming>, Option<Tls>, Driver), String> {
    let uri = plan.uri();
    let host = uri
        .host()
        .ok_or("Missing host")?
        .trim_matches(['[', ']'])
        .to_owned();
    let secure = uri.scheme_str() == Some("https");
    let port = uri.port_u16().unwrap_or(if secure { 443 } else { 80 });
    let origin = url::Url::parse(&uri.to_string())
        .map_err(|_| "Invalid destination")?
        .origin()
        .ascii_serialization();
    if (!secure && ctx.policy.requires_https())
        || (ctx.policy.restricted() && ctx.approved_origin.as_ref() != Some(&origin))
    {
        return Err("TLS · Review the destination before applying local TLS settings".into());
    }
    let dial = || async {
        timeout(
            Duration::from_secs(10),
            TcpStream::connect((host.as_str(), port)),
        )
        .await
        .map_err(|_| "Connection timed out".to_string())?
        .map_err(|e| format!("DNS or connection failed: {e}"))
    };
    if !secure {
        return issue(plan, dial().await?, None, None)
            .await
            .map_err(|e| format!("HTTP: {e}"));
    }
    let name = ServerName::try_from(host.clone()).map_err(|_| "Invalid TLS hostname")?;
    let p = &ctx.policy;
    let record = ctx.trace.begin(crate::tls::Evidence {
        target: origin.clone(),
        sni: if matches!(name, ServerName::DnsName(_)) {
            host.clone()
        } else {
            "Not sent for IP".into()
        },
        local: if p.custom_only == Some(true) {
            "Custom roots only"
        } else if p.has_ca() {
            "Mozilla + custom roots"
        } else {
            "Mozilla roots"
        }
        .into(),
        summary: crate::tls::Summary {
            client: if p.client_auth() {
                "Configured · not requested"
            } else {
                "Off"
            }
            .into(),
            ..Default::default()
        },
        ..Default::default()
    });
    let outcome = async {
        let local = ctx.clone();
        let material = tokio::task::spawn_blocking(move || crate::tls::Material::load(&local))
            .await
            .map_err(|_| "TLS file worker failed")??;
        let key = Key {
            origin,
            policy: p.clone(),
            files: material.fingerprint(),
        };
        let pool = ctx.pool.as_ref().filter(|_| ctx.files.password.is_none());
        let idle = pool.and_then(|pool| pool.0.lock().ok()?.take());
        if let Some(mut item) = idle.map(|item| *item)
            && item.key == key
            && item.since.elapsed() < Duration::from_secs(15)
            && item.tx.ready().await.is_ok()
        {
            let mut request = plan;
            origin_form(&mut request);
            item.tls.evidence.summary.reused = true;
            if let Ok(mut r) = record.lock() {
                *r = item.tls.evidence.clone();
            }
            let res = item
                .tx
                .send_request(request)
                .await
                .map_err(|_| "Reused connection closed. Review before resending.")?;
            let reuse = pool
                .cloned()
                .map(|pool| (pool, key, item.tx, item.tls.clone()));
            return Ok((
                res,
                Some(item.tls),
                Driver {
                    _task: item.task,
                    reuse,
                },
            ));
        }
        let local = ctx.clone();
        let observed = record.clone();
        let mut config = tokio::task::spawn_blocking(move || {
            crate::tls::configure(&local, material, roots, observed)
        })
        .await
        .map_err(|_| "TLS configuration worker failed")??;
        if plan.headers().contains_key("sec-websocket-key") {
            config.alpn_protocols = vec![b"http/1.1".to_vec()]
        }
        let socket = dial().await?;
        if let Ok(mut e) = record.lock() {
            e.remote = socket
                .peer_addr()
                .map(|a| a.to_string())
                .unwrap_or_default();
        }
        let start = Instant::now();
        let required = p.exchange == Some(crate::tls::Exchange::RequireHybrid);
        let stream = timeout(
            Duration::from_secs(10),
            TlsConnector::from(Arc::new(config)).connect(name, socket),
        )
        .await
        .map_err(|_| "TLS handshake timed out after 10 s")?
        .map_err(|e| crate::tls::explain(&e, required, &record))?;
        let session = stream.get_ref().1;
        let group = session.negotiated_key_exchange_group().map(|g| g.name());
        let classification = crate::tls::classify(group);
        if required && !classification.starts_with("Hybrid") {
            return Err("Required hybrid key exchange was not negotiated".to_owned());
        }
        let mut tls = Tls {
            protocol: session.protocol_version(),
            cipher: session.negotiated_cipher_suite().map(|c| c.suite()),
            group,
            alpn: session.alpn_protocol().map(Vec::from),
            chain: record
                .lock()
                .map_err(|_| "TLS evidence unavailable")?
                .chain
                .clone(),
            handshake: session.handshake_kind(),
            duration: start.elapsed(),
            evidence: Default::default(),
        };
        {
            let mut e = record.lock().map_err(|_| "TLS evidence unavailable")?;
            let s = &mut e.summary;
            s.protocol = tls.protocol.map(|v| format!("{v:?}")).unwrap_or_default();
            s.cipher = tls.cipher.map(|v| format!("{v:?}")).unwrap_or_default();
            s.group = group.map(|v| format!("{v:?}")).unwrap_or_default();
            s.classification = classification.into();
            s.alpn = tls
                .alpn
                .as_ref()
                .map(|v| String::from_utf8_lossy(v).into_owned())
                .unwrap_or_default();
            s.duration = tls.duration;
            s.resumed = tls
                .handshake
                .map(|h| matches!(h, rustls::HandshakeKind::Resumed));
            if s.client == "Selected for server request" {
                s.client = "Presented · handshake completed".into();
            }
            tls.evidence = e.clone();
        }
        let (response, mut tls, driver) =
            issue(plan, stream, Some(tls), pool.cloned().map(|p| (p, key)))
                .await
                .map_err(|err| {
                    let mut cause = std::error::Error::source(&err);
                    while let Some(e) = cause {
                        if let Some(io) = e.downcast_ref::<std::io::Error>()
                            && io.get_ref().is_some_and(|v| v.is::<rustls::Error>())
                        {
                            return crate::tls::explain(io, required, &record);
                        }
                        cause = e.source();
                    }
                    "Connection ended after TLS handshake, before HTTP response".to_owned()
                })?;
        let http = format!("{:?}", response.version());
        if let Some(t) = tls.as_mut() {
            t.evidence.http = http.clone()
        }
        if let Ok(mut e) = record.lock() {
            e.http = http;
        }
        Ok((response, tls, driver))
    }
    .await;
    outcome.map_err(|error: String| {
        if let Ok(mut e) = record.lock() {
            e.failure = Some(error.clone());
        }
        format!("TLS · {error}")
    })
}

async fn issue<S: AsyncRead + AsyncWrite + Unpin + Send + 'static>(
    mut request: hyper::Request<crate::body::wire::Upload>,
    stream: S,
    tls: Option<Tls>,
    pool: Option<(Pool, Key)>,
) -> Result<(Response<Incoming>, Option<Tls>, Driver), hyper::Error> {
    let io = TokioIo::new(stream);
    if tls.as_ref().and_then(|t| t.alpn.as_deref()) == Some(b"h2") {
        request.headers_mut().remove(hyper::header::HOST);
        *request.version_mut() = hyper::Version::HTTP_2;
        let (mut tx, conn) = conn::http2::handshake(TokioExecutor::new(), io).await?;
        let driver = Driver {
            _task: Task(tokio::spawn(conn)),
            reuse: None,
        };
        Ok((tx.send_request(request).await?, tls, driver))
    } else {
        origin_form(&mut request);
        let (mut tx, conn) = conn::http1::handshake(io).await?;
        let task = Task(tokio::spawn(conn.with_upgrades()));
        let res = tx.send_request(request).await?;
        let reuse = pool
            .zip(tls.clone())
            .map(|((pool, key), t)| (pool, key, tx, t));
        Ok((res, tls, Driver { _task: task, reuse }))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::request::Draft;
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpListener,
    };
    #[tokio::test]
    async fn tls_evidence_is_from_only_serving_socket() {
        let id = rcgen::generate_simple_self_signed(vec!["127.0.0.1".into()]).unwrap();
        let der = id.cert.der().clone();
        let key = rustls::pki_types::PrivatePkcs8KeyDer::from(id.signing_key.serialize_der());
        let mut config = rustls::ServerConfig::builder_with_provider(
            rustls::crypto::aws_lc_rs::default_provider().into(),
        )
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(vec![der.clone()], key.into())
        .unwrap();
        config.alpn_protocols = vec![b"http/1.1".to_vec()];
        let acceptor = tokio_rustls::TlsAcceptor::from(Arc::new(config));
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("https://{}/", listener.local_addr().unwrap());
        let worker = tokio::spawn(async move {
            let (socket, _) = listener.accept().await.unwrap();
            let mut stream = acceptor.accept(socket).await.unwrap();
            let mut buf = [0; 1024];
            assert!(stream.read(&mut buf).await.unwrap() > 0);
            stream
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok")
                .await
                .unwrap();
            stream.shutdown().await.unwrap();
        });
        let mut roots = RootCertStore::empty();
        roots.add(der.clone()).unwrap();
        let reply = exchange(
            Draft {
                url,
                ..Draft::default()
            }
            .plan()
            .unwrap(),
            roots,
        )
        .await
        .unwrap();
        worker.await.unwrap();
        assert_eq!(reply.preview, b"ok");
        let meta = reply.previous();
        let raw = serde_json::to_string(&meta).unwrap();
        assert!(
            !raw.contains("127.0.0.1")
                && !raw.contains("BEGIN CERTIFICATE")
                && !raw.contains("chain")
        );
        let previous: Previous = serde_json::from_str(&raw).unwrap();
        let restored = previous.restore(&reply.preview[..]).unwrap();
        assert!(restored.tls.is_none());
        assert_eq!(restored.history.unwrap().group, "X25519MLKEM768");
        let tls = reply.tls.unwrap();
        assert_eq!(tls.chain.as_ref(), &[der]);
        assert_eq!(tls.protocol, Some(rustls::ProtocolVersion::TLSv1_3));
        assert_eq!(tls.alpn.as_deref(), Some(b"http/1.1".as_slice()));
        assert!(tls.cipher.is_some());
        assert_eq!(tls.group, Some(rustls::NamedGroup::X25519MLKEM768));
    }
}

#[cfg(test)]
mod download_faults {
    use super::*;
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpListener,
    };
    #[tokio::test]
    async fn partial_writes_and_publication_race() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("download");
        for kind in ["spool", "direct", "race", "retry"] {
            let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let mut plan = crate::request::Draft {
                url: format!("http://{}/", l.local_addr().unwrap()),
                ..Default::default()
            }
            .plan()
            .unwrap();
            if kind != "spool" {
                plan.save_to(path.clone())
            }
            let limit = if matches!(kind, "race" | "retry") {
                usize::MAX
            } else {
                PREVIEW + 1
            };
            let (r, ()) = tokio::join!(FULL_AFTER.scope(limit, send(plan)), async {
                let (mut socket, _) = l.accept().await.unwrap();
                let mut req = vec![];
                while !req.ends_with(b"\r\n\r\n") {
                    req.push(socket.read_u8().await.unwrap())
                }
                if kind == "race" {
                    std::fs::write(&path, b"existing").unwrap()
                }
                socket
                    .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2097152\r\n\r\n")
                    .await
                    .unwrap();
                let chunk = vec![65; 65536];
                for _ in 0..32 {
                    if socket.write_all(&chunk).await.is_err() {
                        break;
                    }
                }
            });
            let reply = r.unwrap();
            if kind == "retry" {
                assert!(reply.saved);
                assert_eq!(std::fs::metadata(&path).unwrap().len(), 2097152);
                break;
            }
            assert!(!reply.saved && reply.spool.is_none() && !reply.complete());
            assert!(reply.export(std::io::sink(), &Default::default()).is_err());
            if kind == "race" {
                assert_eq!(std::fs::read(&path).unwrap(), b"existing");
                std::fs::remove_file(&path).unwrap()
            } else {
                assert!(!path.exists());
                assert_eq!(reply.retained(), PREVIEW as u64)
            }
        }
    }
    #[test]
    #[ignore = "measure late marker CPU time separately from loopback"]
    fn marker_cost() {
        let mut tail = vec![];
        for byte in [0u8, b'x'] {
            let block = vec![byte; 65536];
            for _ in 0..11 {
                let now = std::time::Instant::now();
                for _ in 0..1600 {
                    assert!(!late_marker(&mut tail, std::hint::black_box(&block)))
                }
                println!("marker,{byte},{}", now.elapsed().as_micros())
            }
        }
    }
}
