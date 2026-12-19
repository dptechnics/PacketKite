//! Direct, single-exchange HTTP. Dropping the exchange also cancels the IO driver.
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

#[derive(Debug)]
pub struct Reply {
    pub status: hyper::StatusCode,
    pub version: hyper::Version,
    pub headers: String,
    pub elapsed: Duration,
    pub bytes: u64,
    pub preview: Vec<u8>,
    pub tls: Option<Tls>,
    pub interrupted: Option<String>,
}

/// Direct connections use bundled Mozilla roots, standard hostname verification and no redirects.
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
    let (mut response, tls, _driver) = tokio::time::timeout_at(deadline, connect(plan, roots))
        .await
        .map_err(|_| "Timed out waiting for response")??;
    let mut reply = Reply {
        status: response.status(),
        version: response.version(),
        headers: String::new(),
        elapsed: Duration::ZERO,
        bytes: 0,
        preview: vec![],
        tls,
        interrupted: None,
    };
    for (name, value) in response.headers() {
        use std::fmt::Write;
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
                    reply.bytes += data.len() as u64;
                    reply
                        .preview
                        .extend_from_slice(&data[..data.len().min(PREVIEW - reply.preview.len())]);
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
    Plan(mut request): Plan,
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
