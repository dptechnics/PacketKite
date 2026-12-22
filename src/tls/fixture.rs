//! Synthetic loopback server shared by integration tests and opt-in release reviews.
use rcgen::{
    BasicConstraints, CertificateParams, DnType, ExtendedKeyUsagePurpose, IsCa, Issuer, KeyPair,
    KeyUsagePurpose, date_time_ymd,
};
use rustls::{
    RootCertStore, ServerConfig, crypto::aws_lc_rs, pki_types::PrivatePkcs8KeyDer,
    server::WebPkiClientVerifier,
};
use std::{
    fs,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
};
use tokio_rustls::TlsAcceptor;

#[derive(Default)]
pub struct Scenario {
    pub client: bool,
    pub classical: bool,
    pub tls12: bool,
    pub bad_name: bool,
    pub expired: bool,
    pub future: bool,
    pub omit_issuer: bool,
    pub redirect: Option<String>,
}
pub struct Lab {
    pub dir: tempfile::TempDir,
    pub origin: String,
    pub sockets: Arc<AtomicUsize>,
    pub requests: Arc<AtomicUsize>,
    pub leaf: Vec<u8>,
    task: tokio::task::JoinHandle<()>,
}
impl Drop for Lab {
    fn drop(&mut self) {
        self.task.abort()
    }
}
fn params(name: &str, ca: bool) -> CertificateParams {
    let mut p = CertificateParams::new(vec![]).unwrap();
    p.distinguished_name.push(DnType::CommonName, name);
    p.distinguished_name
        .push(DnType::OrganizationName, "PacketKite Lab");
    p.key_usages.push(KeyUsagePurpose::DigitalSignature);
    if ca {
        p.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
        p.key_usages.push(KeyUsagePurpose::KeyCertSign);
    }
    p
}
impl Lab {
    pub async fn start(options: Scenario) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let root = params("Development Root", true);
        let root_key = KeyPair::generate().unwrap();
        let anchor = root.self_signed(&root_key).unwrap();
        let issuer = Issuer::new(root, root_key);
        let ca = params("Lab Intermediate", true);
        let ca_key = KeyPair::generate().unwrap();
        let intermediate = ca.signed_by(&ca_key, &issuer).unwrap();
        let issuer = Issuer::new(ca, ca_key);
        let mut server = params("Loopback gateway", false);
        if !options.bad_name {
            server
                .subject_alt_names
                .push(rcgen::SanType::IpAddress("127.0.0.1".parse().unwrap()));
        }
        server
            .subject_alt_names
            .push(rcgen::SanType::DnsName("localhost".try_into().unwrap()));
        server
            .extended_key_usages
            .push(ExtendedKeyUsagePurpose::ServerAuth);
        server.use_authority_key_identifier_extension = true;
        if options.expired {
            server.not_after = date_time_ymd(2001, 1, 1)
        }
        if options.future {
            server.not_before = date_time_ymd(2080, 1, 1)
        }
        let server_key = KeyPair::generate().unwrap();
        let leaf = server
            .signed_by(&server_key, &issuer)
            .unwrap()
            .der()
            .clone();
        let mut client = params("Device 42", false);
        client
            .extended_key_usages
            .push(ExtendedKeyUsagePurpose::ClientAuth);
        let key = KeyPair::generate().unwrap();
        let client = client.signed_by(&key, &issuer).unwrap();
        let pem = |der: &[u8]| {
            use base64::{Engine, engine::general_purpose::STANDARD};
            format!(
                "-----BEGIN CERTIFICATE-----\n{}\n-----END CERTIFICATE-----\n",
                STANDARD.encode(der)
            )
        };
        fs::write(dir.path().join("Lab Δ root.der"), anchor.der()).unwrap();
        fs::write(
            dir.path().join("device.pem"),
            pem(client.der()) + &pem(intermediate.der()),
        )
        .unwrap();
        fs::write(dir.path().join("device.key"), key.serialize_der()).unwrap();
        let mut roots = RootCertStore::empty();
        roots.add(anchor.der().clone()).unwrap();
        let mut provider = aws_lc_rs::default_provider();
        if options.classical || options.tls12 {
            provider.kx_groups = vec![aws_lc_rs::kx_group::X25519]
        }
        let builder = ServerConfig::builder_with_provider(provider.clone().into())
            .with_protocol_versions(&[if options.tls12 {
                &rustls::version::TLS12
            } else {
                &rustls::version::TLS13
            }])
            .unwrap();
        let auth = if options.client {
            builder.with_client_cert_verifier(
                WebPkiClientVerifier::builder_with_provider(roots.into(), provider.into())
                    .build()
                    .unwrap(),
            )
        } else {
            builder.with_no_client_auth()
        };
        let mut chain = vec![leaf.clone()];
        if !options.omit_issuer {
            chain.push(intermediate.der().clone())
        }
        let mut server = auth
            .with_single_cert(
                chain,
                PrivatePkcs8KeyDer::from(server_key.serialize_der()).into(),
            )
            .unwrap();
        server.alpn_protocols = vec![b"http/1.1".to_vec()];
        let acceptor = TlsAcceptor::from(Arc::new(server));
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("https://{}", listener.local_addr().unwrap());
        let sockets = Arc::new(AtomicUsize::new(0));
        let requests = Arc::new(AtomicUsize::new(0));
        let count = sockets.clone();
        let seen = requests.clone();
        let task = tokio::spawn(async move {
            while let Ok((socket, _)) = listener.accept().await {
                count.fetch_add(1, Ordering::Relaxed);
                let acceptor = acceptor.clone();
                let seen = seen.clone();
                let redirect = options.redirect.clone();
                tokio::spawn(async move {
                    let Ok(mut io) = acceptor.accept(socket).await else {
                        return;
                    };
                    let client = io
                        .get_ref()
                        .1
                        .peer_certificates()
                        .is_some_and(|c| !c.is_empty());
                    loop {
                        let mut buf = vec![];
                        while !buf.ends_with(b"\r\n\r\n") {
                            if buf.len() > 32768 {
                                return;
                            }
                            let Ok(b) = io.read_u8().await else { return };
                            buf.push(b);
                        }
                        let length = String::from_utf8_lossy(&buf)
                            .lines()
                            .find_map(|s| s.strip_prefix("content-length: "))
                            .and_then(|v| v.parse::<usize>().ok())
                            .unwrap_or_default();
                        if length > 65536 {
                            return;
                        }
                        let mut data = vec![0; length];
                        if io.read_exact(&mut data).await.is_err() {
                            return;
                        }
                        let echo = buf.starts_with(b"POST /echo ");
                        seen.fetch_add(1, Ordering::Relaxed);
                        let body = format!(
                            "{{\n  \"gateway\": \"loopback\",\n  \"client_certificate\": {client}\n}}"
                        );
                        if echo {
                            if io
                                .write_all(
                                    format!("HTTP/1.1 200 OK\r\nContent-Length: {length}\r\n\r\n")
                                        .as_bytes(),
                                )
                                .await
                                .is_err()
                                || io.write_all(&data).await.is_err()
                            {
                                return;
                            }
                            continue;
                        }
                        let response = if let Some(location) = &redirect {
                            format!(
                                "HTTP/1.1 307 Temporary Redirect\r\nLocation: {location}\r\nContent-Length: 0\r\n\r\n"
                            )
                        } else {
                            format!(
                                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
                                body.len()
                            )
                        };
                        if io.write_all(response.as_bytes()).await.is_err() {
                            break;
                        }
                    }
                });
            }
        });
        Self {
            dir,
            origin,
            sockets,
            requests,
            task,
            leaf: leaf.to_vec(),
        }
    }
}
