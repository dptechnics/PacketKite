//! One update coordinator per primary process. No workspace data is accepted
//! by the transport. Development builds without a pinned public key stay offline.
use super::{Job, done};
use aws_lc_rs::signature::{ED25519, UnparsedPublicKey};
use base64::{Engine, engine::general_purpose::STANDARD};
use egui::{Context, Ui};
use serde::Deserialize;
use std::time::Duration;
const MAX: usize = 65536;
const HOST: &str = "packetkite.dev";
const PATH: &str = "/releases/stable.json";
const INSTALLED: &str = env!("CARGO_PKG_VERSION");
type Result<T> = std::result::Result<T, &'static str>;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Signed {
    payload: String,
    signature: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    version: String,
    released: i64,
    expires: i64,
    security: bool,
    notes: String,
    artifacts: Vec<Artifact>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Artifact {
    target: String,
    url: String,
    size: u64,
    sha256: String,
}
struct Notice {
    version: String,
    notes: String,
    download: String,
    security: bool,
}
fn version(s: &str) -> Result<([u64; 3], bool)> {
    let ids = |s: &str, pre: bool| {
        s.split('.').all(|i| {
            !i.is_empty()
                && i.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
                && !(pre
                    && i.len() > 1
                    && i.starts_with('0')
                    && i.bytes().all(|b| b.is_ascii_digit()))
        })
    };
    let (s, build) = s.split_once('+').map_or((s, None), |(a, b)| (a, Some(b)));
    if build.is_some_and(|s| !ids(s, false)) {
        return Err("Invalid build metadata");
    }
    let (core, pre) = s.split_once('-').map_or((s, None), |(a, b)| (a, Some(b)));
    if pre.is_some_and(|s| !ids(s, true)) {
        return Err("Invalid prerelease");
    }
    let mut parts = core.split('.');
    let mut numbers = [0; 3];
    for n in &mut numbers {
        let p = parts.next().ok_or("Missing version number")?;
        if p.len() > 1 && p.starts_with('0') || !p.bytes().all(|b| b.is_ascii_digit()) {
            return Err("Invalid version");
        }
        *n = p.parse().map_err(|_| "Invalid version")?
    }
    if parts.next().is_some() {
        return Err("Invalid version");
    }
    Ok((numbers, pre.is_some()))
}
fn trusted(link: &str) -> bool {
    link.starts_with("https://packetkite.dev/releases/")
        && link
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b":/._-".contains(&b))
        && !link.contains("..")
        && url::Url::parse(link)
            .is_ok_and(|v| v.host_str() == Some(HOST) && v.path().starts_with("/releases/"))
}
fn verify(
    bytes: &[u8],
    key: &[u8],
    now: i64,
    installed: &str,
    target: &str,
) -> Result<Option<Notice>> {
    if bytes.len() > MAX || key.len() != 32 {
        return Err("Invalid metadata size or release key");
    }
    let signed: Signed = serde_json::from_slice(bytes).map_err(|_| "Malformed envelope")?;
    let body = STANDARD
        .decode(signed.payload)
        .map_err(|_| "Invalid payload")?;
    let sig = STANDARD
        .decode(signed.signature)
        .map_err(|_| "Invalid signature")?;
    UnparsedPublicKey::new(&ED25519, key)
        .verify(&body, &sig)
        .map_err(|_| "Signature verification failed")?;
    let m: Manifest = serde_json::from_slice(&body).map_err(|_| "Invalid release metadata")?;
    if m.released <= 0
        || m.released > now
        || m.expires <= now
        || !trusted(&m.notes)
        || m.artifacts.is_empty()
    {
        return Err("Expired or untrusted release metadata");
    }
    let mut seen = std::collections::BTreeSet::new();
    for a in &m.artifacts {
        if !trusted(&a.url)
            || a.target.is_empty()
            || !seen.insert(&a.target)
            || a.size == 0
            || a.sha256.len() != 64
            || !a.sha256.bytes().all(|b| b.is_ascii_hexdigit())
        {
            return Err("Untrusted artifact");
        }
    }
    let (new, pre) = version(&m.version)?;
    let (old, dev) = version(installed)?;
    if pre || new < old || new == old && !dev {
        return Ok(None);
    }
    let artifact = m
        .artifacts
        .iter()
        .find(|a| a.target == target)
        .ok_or("No matching package")?;
    Ok(Some(Notice {
        version: m.version,
        notes: m.notes,
        download: artifact.url.clone(),
        security: m.security,
    }))
}
fn request() -> Result<hyper::Request<http_body_util::Empty<hyper::body::Bytes>>> {
    hyper::Request::get(PATH)
        .header("host", HOST)
        .body(http_body_util::Empty::new())
        .map_err(|_| "Invalid release path")
}
async fn fetch() -> Result<Vec<u8>> {
    use http_body_util::BodyExt;
    use hyper_util::rt::TokioIo;
    let roots = rustls::RootCertStore::from_iter(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    let config = rustls::ClientConfig::builder_with_provider(
        rustls::crypto::aws_lc_rs::default_provider().into(),
    )
    .with_safe_default_protocol_versions()
    .map_err(|_| "TLS unavailable")?
    .with_root_certificates(roots)
    .with_no_client_auth();
    let tcp = tokio::net::TcpStream::connect((HOST, 443))
        .await
        .map_err(|_| "Offline")?;
    let tls = tokio_rustls::TlsConnector::from(std::sync::Arc::new(config))
        .connect(HOST.try_into().map_err(|_| "Invalid origin")?, tcp)
        .await
        .map_err(|_| "Release TLS check failed")?;
    let (mut send, conn) = hyper::client::conn::http1::Builder::new()
        .max_buf_size(32768)
        .handshake(TokioIo::new(tls))
        .await
        .map_err(|_| "Release service unavailable")?;
    let receive = async move {
        let mut response = send
            .send_request(request()?)
            .await
            .map_err(|_| "No response")?;
        if response.status() != 200 {
            return Err("Release service unavailable");
        }
        let mut data = vec![];
        while let Some(frame) = response.body_mut().frame().await {
            let frame = frame.map_err(|_| "Incomplete response")?;
            if let Some(b) = frame.data_ref() {
                if b.len() > MAX - data.len() {
                    return Err("Release metadata too large");
                }
                data.extend(b)
            }
        }
        Ok(data)
    };
    tokio::pin!(receive);
    tokio::select! {r=&mut receive=>r,_=conn=>receive.await}
}
type Outcome = Result<Option<Notice>>;
async fn check(transport: impl Future<Output = Result<Vec<u8>>>, key: Vec<u8>) -> Outcome {
    let bytes = tokio::time::timeout(Duration::from_secs(5), transport)
        .await
        .map_err(|_| "Timed out")??;
    let target = format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH);
    verify(
        &bytes,
        &key,
        time::OffsetDateTime::now_utc().unix_timestamp(),
        INSTALLED,
        &target,
    )
}
#[derive(Default)]
pub(super) struct Updates {
    started: bool,
    manual: bool,
    job: Option<Job<Outcome>>,
    notice: Option<Notice>,
    message: Option<String>,
}
impl Updates {
    fn start(
        &mut self,
        ctx: &Context,
        manual: bool,
        work: impl Future<Output = Outcome> + Send + 'static,
    ) {
        if !manual && self.started {
            return;
        }
        self.started = true;
        self.manual |= manual;
        if self.job.is_none() {
            self.message = None;
            self.job = Some(Job::spawn(ctx, work))
        }
    }
    pub fn request(&mut self, ctx: &Context, manual: bool) {
        if !manual && self.started {
            return;
        }
        let key = option_env!("PACKETKITE_RELEASE_PUBLIC_KEY");
        if key.is_none() && !manual {
            self.started = true;
            return;
        }
        self.start(ctx, manual, async move {
            let key = STANDARD
                .decode(key.ok_or("No release key configured for this build")?)
                .map_err(|_| "Invalid release key")?;
            if key.len() != 32 {
                return Err("Invalid release key");
            }
            check(fetch(), key).await
        })
    }
    pub fn poll(&mut self) -> bool {
        let Some(outcome) = done(&mut self.job) else {
            return false;
        };
        let manual = std::mem::take(&mut self.manual);
        self.notice = None;
        match outcome {
            Ok(Some(n)) => self.notice = Some(n),
            Ok(None) if manual => self.message = Some("Up to date".into()),
            Err(e) if manual => self.message = Some(format!("Unable to check · {e}")),
            _ => {}
        }
        true
    }
    pub fn show(&mut self, ui: &mut Ui) {
        if self.notice.is_none() && self.message.is_none() && !self.manual {
            return;
        }
        let mut close = false;
        egui::Panel::top("update").show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                if self.manual {
                    ui.spinner();
                    ui.label("Checking for updates…");
                    return;
                }
                if let Some(n) = &self.notice {
                    if n.security {
                        ui.colored_label(ui.visuals().warn_fg_color, "Security update");
                    }
                    ui.strong(format!(
                        "PacketKite {} available · installed {INSTALLED}",
                        n.version
                    ));
                    for (title, link) in [
                        ("Copy release notes URL", &n.notes),
                        ("Copy download URL", &n.download),
                    ] {
                        if ui.link(title).on_hover_text(link).clicked() {
                            ui.ctx().copy_text(link.clone());
                        }
                    }
                } else if let Some(m) = &self.message {
                    ui.label(m);
                }
                close = ui.button("Dismiss").clicked()
            });
        });
        if close {
            self.notice = None;
            self.message = None
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use aws_lc_rs::signature::{Ed25519KeyPair, KeyPair};
    use serde_json::json;
    fn envelope(pair: &Ed25519KeyPair, v: serde_json::Value) -> Vec<u8> {
        let b = v.to_string();
        let sig = pair.sign(b.as_bytes());
        json!({"signature":STANDARD.encode(sig.as_ref()),"payload":STANDARD.encode(b)})
            .to_string()
            .into_bytes()
    }
    #[tokio::test]
    async fn delayed_check_never_blocks_http_and_drops_on_shutdown() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let req = packetkite::request::Draft {
            url: format!("http://{}/", listener.local_addr().unwrap()),
            ..Default::default()
        };
        let peer = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut buf = [0; 512];
            assert!(stream.read(&mut buf).await.unwrap() > 0);
            stream
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok")
                .await
                .unwrap()
        });
        let mut shared = Updates::default();
        let ctx = Context::default();
        let (tx, rx) = tokio::sync::oneshot::channel::<()>();
        shared.start(&ctx, false, async move {
            let _ = rx.await;
            Err("Offline")
        });
        let reply = packetkite::transport::send(req.plan().unwrap())
            .await
            .unwrap();
        peer.await.unwrap();
        assert_eq!(reply.preview, b"ok");
        assert!(!shared.poll());
        drop(shared);
        tokio::task::yield_now().await;
        assert!(tx.is_closed());
    }
    #[test]
    fn signatures_and_versions() {
        let pair = Ed25519KeyPair::generate().unwrap();
        let key = pair.public_key().as_ref();
        let mut value = json!({"released":1,"expires":100,"version":"1.10.0","security":true,"notes":"https://packetkite.dev/releases/notes","artifacts":[{"target":"test","url":"https://packetkite.dev/releases/app.zip","size":50,"sha256":"ab".repeat(32)}]});
        let signed = envelope(&pair, value.clone());
        let run = |bytes: &[u8]| verify(bytes, key, 50, "1.9.9", "test");
        assert!(run(&signed).unwrap().unwrap().security);
        assert!(verify(&signed, key, 100, "1.9.9", "test").is_err());
        assert!(verify(&signed, &[0; 32], 50, "1.9.9", "test").is_err());
        assert!(run(&vec![0; MAX + 1]).is_err());
        assert!(run(b"valid").is_err());
        for v in ["1.9.9", "0.1.0", "2.0.0-rc.1", "1.9.9+new"] {
            value["version"] = v.into();
            assert!(run(&envelope(&pair, value.clone())).unwrap().is_none())
        }
        for v in ["01.1.1", "1.0", "1.0.0-01"] {
            assert!(version(v).is_err())
        }
        value["version"] = "1.10.0".into();
        value["notes"] = "https://example.invalid/".into();
        assert!(run(&envelope(&pair, value)).is_err());
        let req = request().unwrap();
        assert_eq!(req.headers().len(), 1);
        assert_eq!(req.uri(), PATH)
    }
    #[tokio::test]
    async fn once_per_primary_and_manual_refresh() {
        let ctx = Context::default();
        let mut state = Updates::default();
        let count = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let operation = || {
            let n = count.clone();
            async move {
                n.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                tokio::time::sleep(Duration::from_millis(30)).await;
                Err("Offline")
            }
        };
        for manual in [false, false, true, false] {
            state.start(&ctx, manual, operation())
        }
        while !state.poll() {
            tokio::time::sleep(Duration::from_millis(5)).await
        }
        assert_eq!(count.load(std::sync::atomic::Ordering::Relaxed), 1);
        assert!(state.message.as_ref().unwrap().contains("Unable"));
        state.start(&ctx, true, operation());
        while !state.poll() {
            tokio::time::sleep(Duration::from_millis(5)).await
        }
        assert_eq!(count.load(std::sync::atomic::Ordering::Relaxed), 2);
        assert!(check(async { Err("TLS") }, vec![0; 32]).await.is_err());
        assert!(check(std::future::pending(), vec![0; 32]).await.is_err());
    }
}
