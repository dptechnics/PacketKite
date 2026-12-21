//! Direct, single-exchange HTTP. Dropping the exchange also cancels the IO driver.
#[path = "hops.rs"]
mod hops;
use crate::request::Plan;
use http_body_util::BodyExt;
use hyper::{Response, body::Incoming, client::conn};
use hyper_util::rt::{TokioExecutor, TokioIo};
use rustls::{
    ClientConfig, RootCertStore,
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
#[derive(Debug)]
pub struct Tls {
    pub protocol: Option<rustls::ProtocolVersion>,
    pub cipher: Option<rustls::CipherSuite>,
    pub group: Option<rustls::NamedGroup>,
    pub alpn: Option<Vec<u8>>,
    pub chain: Vec<CertificateDer<'static>>,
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

pub struct Reply {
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

async fn exchange(plan: Plan, roots: RootCertStore) -> Result<Reply, String> {
    let start = Instant::now();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(30);
    let (mut response, tls, _driver, sensitive) =
        tokio::time::timeout_at(deadline, hops::run(plan, roots))
            .await
            .map_err(|_| "Timed out waiting for response")??;
    let mut reply = Reply {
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
    loop {
        match tokio::time::timeout_at(deadline, response.body_mut().frame()).await {
            Ok(Some(Ok(frame))) => {
                if let Some(data) = frame.data_ref() {
                    if reply.bytes == reply.preview.len() as u64 && reply.preview.len() < PREVIEW {
                        reply.reservation.append(&CACHE, &mut reply.preview, data);
                    }
                    reply.bytes += data.len() as u64;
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
    reply.sensitive |= hops::sensitive(&reply.headers)
        || hops::sensitive(&String::from_utf8_lossy(&reply.preview));
    reply.elapsed = start.elapsed();
    Ok(reply)
}

struct Driver(tokio::task::JoinHandle<Result<(), hyper::Error>>);
impl Drop for Driver {
    fn drop(&mut self) {
        self.0.abort()
    }
}

async fn connect(
    plan: Plan,
    roots: RootCertStore,
) -> Result<(Response<Incoming>, Option<Tls>, Driver), String> {
    let uri = plan.0.uri();
    let host = uri
        .host()
        .ok_or("Missing host")?
        .trim_matches(['[', ']'])
        .to_owned();
    let secure = uri.scheme_str() == Some("https");
    let port = uri.port_u16().unwrap_or(if secure { 443 } else { 80 });
    let (socket, tls) = timeout(Duration::from_secs(10), async {
        let socket = TcpStream::connect((host.as_str(), port))
            .await
            .map_err(|e| format!("DNS or connection failed: {e}"))?;
        if !secure {
            return Ok::<_, String>((socket, None));
        }
        let mut config = ClientConfig::builder_with_provider(
            rustls::crypto::aws_lc_rs::default_provider().into(),
        )
        .with_safe_default_protocol_versions()
        .map_err(|e| e.to_string())?
        .with_root_certificates(roots)
        .with_no_client_auth();
        config.alpn_protocols = vec![b"h2".to_vec(), b"http/1.1".to_vec()];
        let name = ServerName::try_from(host).map_err(|_| "Invalid TLS hostname")?;
        Ok((socket, Some((TlsConnector::from(Arc::new(config)), name))))
    })
    .await
    .map_err(|_| "Connection timed out")??;
    if let Some((connector, name)) = tls {
        let start = Instant::now();
        let stream = timeout(Duration::from_secs(10), connector.connect(name, socket))
            .await
            .map_err(|_| "TLS timed out")?
            .map_err(|e| format!("TLS handshake failed: {e}"))?;
        let session = stream.get_ref().1;
        let tls = Tls {
            protocol: session.protocol_version(),
            cipher: session.negotiated_cipher_suite().map(|s| s.suite()),
            group: session.negotiated_key_exchange_group().map(|g| g.name()),
            alpn: session.alpn_protocol().map(Vec::from),
            chain: session.peer_certificates().unwrap_or_default().to_vec(),
            handshake: session.handshake_kind(),
            duration: start.elapsed(),
        };
        issue(plan, stream, Some(tls))
            .await
            .map_err(|e| format!("HTTPS: {e}"))
    } else {
        issue(plan, socket, None)
            .await
            .map_err(|e| format!("HTTP: {e}"))
    }
}

async fn issue<S: AsyncRead + AsyncWrite + Unpin + Send + 'static>(
    Plan(mut request, _): Plan,
    stream: S,
    tls: Option<Tls>,
) -> Result<(Response<Incoming>, Option<Tls>, Driver), hyper::Error> {
    let io = TokioIo::new(stream);
    if tls.as_ref().and_then(|t| t.alpn.as_deref()) == Some(b"h2") {
        request.headers_mut().remove(hyper::header::HOST);
        *request.version_mut() = hyper::Version::HTTP_2;
        let (mut tx, conn) = conn::http2::handshake(TokioExecutor::new(), io).await?;
        let driver = Driver(tokio::spawn(conn));
        Ok((tx.send_request(request).await?, tls, driver))
    } else {
        *request.uri_mut() = request
            .uri()
            .path_and_query()
            .cloned()
            .unwrap_or_else(|| hyper::http::uri::PathAndQuery::from_static("/"))
            .into();
        let (mut tx, conn) = conn::http1::handshake(io).await?;
        let driver = Driver(tokio::spawn(conn));
        Ok((tx.send_request(request).await?, tls, driver))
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
        let tls = reply.tls.unwrap();
        assert_eq!(tls.chain, vec![der]);
        assert_eq!(tls.protocol, Some(rustls::ProtocolVersion::TLSv1_3));
        assert_eq!(tls.alpn.as_deref(), Some(b"http/1.1".as_slice()));
        assert!(tls.cipher.is_some());
        assert_eq!(tls.group, Some(rustls::NamedGroup::X25519MLKEM768));
    }
}
