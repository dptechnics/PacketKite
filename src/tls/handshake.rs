//! rustls/WebPKI owns certificate, handshake signature and key validation.
use super::{
    certificate::{Der, decode, parse, read},
    *,
};
use rustls::{
    ClientConfig, DigitallySignedStruct, Error, RootCertStore, SignatureScheme,
    client::{
        ResolvesClientCert,
        danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier},
        verify_server_cert_signed_by_trust_anchor, verify_server_name,
    },
    crypto::{self, WebPkiSupportedAlgorithms, aws_lc_rs},
    pki_types::{PrivateKeyDer, ServerName, UnixTime},
    server::ParsedCertificate,
    sign::CertifiedKey,
};
use zeroize::Zeroize;

type Record = Arc<Mutex<Evidence>>;
#[derive(Debug)]
struct Verifier {
    evidence: Record,
    roots: RootCertStore,
    algorithms: WebPkiSupportedAlgorithms,
    verify: bool,
    hostname: bool,
}
impl Verifier {
    fn signature(&self, dss: &DigitallySignedStruct) {
        if let Ok(mut e) = self.evidence.lock() {
            let scheme = format!("{:?}", dss.scheme);
            let family = if scheme.starts_with("RSA")
                || scheme.starts_with("ECDSA")
                || scheme.starts_with("ED")
            {
                "Classical"
            } else if scheme.starts_with("ML_DSA") {
                "Post-quantum"
            } else {
                "Unknown"
            };
            e.summary.signature = format!("{family} · {scheme}");
        }
    }
}
impl ServerCertVerifier for Verifier {
    fn verify_server_cert(
        &self,
        end: &CertificateDer<'_>,
        intermediates: &[CertificateDer<'_>],
        name: &ServerName<'_>,
        _: &[u8],
        now: UnixTime,
    ) -> Result<ServerCertVerified, Error> {
        if let Ok(mut e) = self.evidence.lock() {
            if let Ok(leaf) = parse(end) {
                e.summary.format = certificate::format(&leaf).label().into();
                e.summary.public_key =
                    certificate::algorithm(&leaf.public_key().algorithm.algorithm);
            }
            e.chain = std::iter::once(end)
                .chain(intermediates)
                .map(|d| d.clone().into_owned())
                .collect();
        }
        let cert = ParsedCertificate::try_from(end)?;
        let trust = self.verify.then(|| {
            verify_server_cert_signed_by_trust_anchor(
                &cert,
                &self.roots,
                intermediates,
                now,
                self.algorithms.all,
            )
        });
        let host = self.hostname.then(|| verify_server_name(&cert, name));
        let check = |v: &Option<Result<(), Error>>| match v {
            None => Check::Disabled,
            Some(Ok(_)) => Check::Passed,
            Some(Err(_)) => Check::Failed,
        };
        if let Ok(mut e) = self.evidence.lock() {
            e.summary.trust = check(&trust);
            e.summary.hostname = check(&host);
        }
        trust.transpose()?;
        host.transpose()?;
        Ok(ServerCertVerified::assertion())
    }
    fn verify_tls12_signature(
        &self,
        m: &[u8],
        c: &CertificateDer<'_>,
        s: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        let valid = crypto::verify_tls12_signature(m, c, s, &self.algorithms)?;
        self.signature(s);
        Ok(valid)
    }
    fn verify_tls13_signature(
        &self,
        m: &[u8],
        c: &CertificateDer<'_>,
        s: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        let valid = crypto::verify_tls13_signature(m, c, s, &self.algorithms)?;
        self.signature(s);
        Ok(valid)
    }
    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.algorithms.supported_schemes()
    }
}

#[derive(Debug)]
struct Identity(Arc<CertifiedKey>, Record);
impl ResolvesClientCert for Identity {
    fn resolve(&self, _: &[&[u8]], schemes: &[SignatureScheme]) -> Option<Arc<CertifiedKey>> {
        let compatible = self.0.key.choose_scheme(schemes).is_some();
        if let Ok(mut e) = self.1.lock() {
            e.summary.client = if compatible {
                "Selected for server request"
            } else {
                "No compatible client signature scheme"
            }
            .into();
        }
        compatible.then(|| self.0.clone())
    }
    fn has_certs(&self) -> bool {
        true
    }
}

fn private_key(bytes: &[u8], password: Option<&str>) -> Result<PrivateKeyDer<'static>, String> {
    let doc;
    let der = if bytes.trim_ascii_start().starts_with(b"-----BEGIN") {
        let (label, value) = pkcs8::der::SecretDocument::from_pem(
            std::str::from_utf8(bytes.trim_ascii()).map_err(|_| "Invalid private key PEM")?,
        )
        .map_err(|_| "Invalid PEM key. Use PKCS#8, RSA or EC.")?;
        if !matches!(
            label,
            "PRIVATE KEY" | "RSA PRIVATE KEY" | "EC PRIVATE KEY" | "ENCRYPTED PRIVATE KEY"
        ) {
            return Err("Unsupported private key PEM type".into());
        }
        doc = value;
        doc.as_bytes()
    } else {
        bytes
    };
    if let Ok(enc) = pkcs8::EncryptedPrivateKeyInfoRef::try_from(der) {
        let pass = password.ok_or("Encrypted PKCS#8 key requires Ask on use")?;
        use pkcs8::pkcs5::pbes2::Kdf;
        let params = enc
            .encryption_algorithm
            .pbes2()
            .ok_or("Only PBES2 encrypted PKCS#8 is supported")?;
        match &params.kdf {
            Kdf::Pbkdf2(p) if (1..=5_000_000).contains(&p.iteration_count) => {}
            Kdf::Scrypt(p)
                if p.cost_parameter.is_power_of_two()
                    && p.cost_parameter <= 65536
                    && (1..=8).contains(&p.block_size)
                    && (1..=4).contains(&p.parallelization) => {}
            _ => return Err("Unsupported or excessive PKCS#8 key derivation parameters".into()),
        }
        let clear=enc.decrypt(pass).map_err(|_|"Incorrect key password or damaged encrypted key. Forget the saved password to retry.")?;
        return Ok(rustls::pki_types::PrivatePkcs8KeyDer::from(clear.as_bytes().to_vec()).into());
    }
    PrivateKeyDer::try_from(der)
        .map(|k| k.clone_key())
        .map_err(|_| {
            "Invalid private key or unsupported encryption. Use PKCS#8, PKCS#1 RSA or SEC1 EC."
                .into()
        })
}
fn check_chain(chain: &[Der]) -> Result<(), String> {
    if chain.is_empty() || chain.len() > 16 {
        return Err("Expected 1 to 16 client certificates, leaf first".into());
    }
    for (i, der) in chain.iter().enumerate() {
        let c = parse(der)?;
        if !c.validity().is_valid() {
            return Err(
                if c.validity().not_after < x509_parser::prelude::ASN1Time::now() {
                    "Client certificate expired"
                } else {
                    "Client certificate not yet valid"
                }
                .into(),
            );
        }
        if i == 0
            && c.extended_key_usage()
                .map_err(|_| "Invalid client usage")?
                .is_some_and(|e| !e.value.client_auth && !e.value.any)
        {
            return Err("Certificate does not permit client authentication".into());
        }
        if i > 0 {
            let child = parse(&chain[i - 1])?;
            if !c.is_ca()
                || child.issuer() != c.subject()
                || child.verify_signature(Some(c.public_key())).is_err()
            {
                return Err(
                    "Invalid or unsupported client chain. Supply the leaf followed by its issuers."
                        .into(),
                );
            }
        }
    }
    Ok(())
}

pub(crate) struct Material {
    ca: Zeroizing<Vec<u8>>,
    cert: Zeroizing<Vec<u8>>,
    key: Zeroizing<Vec<u8>>,
}
impl Material {
    pub(crate) fn load(ctx: &Context) -> Result<Self, String> {
        let file = |path: &Option<PathBuf>, label: &str| {
            read(
                path.as_deref()
                    .ok_or_else(|| format!("Select the local {label} file"))?,
                label,
            )
        };
        let files = &ctx.files;
        let p = &ctx.policy;
        Ok(Self {
            ca: if p.has_ca() {
                file(&files.ca, "CA certificate")?
            } else {
                Default::default()
            },
            cert: if p.client_auth() {
                file(&files.cert, "client certificate")?
            } else {
                Default::default()
            },
            key: if p.client_auth() {
                file(&files.key, "private key")?
            } else {
                Default::default()
            },
        })
    }
    pub(crate) fn fingerprint(&self) -> [u8; 32] {
        use ::aws_lc_rs::digest;
        let mut h = digest::Context::new(&digest::SHA256);
        for b in [&self.ca, &self.cert, &self.key] {
            h.update(&(b.len() as u64).to_le_bytes());
            h.update(b);
        }
        let mut bytes = [0; 32];
        bytes.copy_from_slice(h.finish().as_ref());
        bytes
    }
}
pub(crate) fn configure(
    ctx: &Context,
    material: Material,
    mut roots: RootCertStore,
    record: Record,
) -> Result<ClientConfig, String> {
    let p = &ctx.policy;
    p.validate()?;
    let mut provider = aws_lc_rs::default_provider();
    let required = p.exchange == Some(Exchange::RequireHybrid);
    if required || p.exchange == Some(Exchange::PreferHybrid) {
        provider.kx_groups = aws_lc_rs::ALL_KX_GROUPS
            .iter()
            .copied()
            .filter(|g| {
                let class = classify(Some(g.name()));
                class.starts_with("Hybrid") || (!required && class == "Classical")
            })
            .collect();
    }
    let mut versions = vec![];
    if p.max != Some(Version::V12) {
        versions.push(&rustls::version::TLS13)
    }
    if p.min != Some(Version::V13) && !required {
        versions.push(&rustls::version::TLS12)
    }
    if p.custom_only == Some(true) {
        roots = RootCertStore::empty()
    }
    if p.has_ca() {
        for cert in decode(&material.ca).map_err(|e| format!("CA bundle · {e}"))? {
            roots
                .add(cert)
                .map_err(|_| "Invalid custom CA certificate")?;
        }
    }
    let verifier = Verifier {
        evidence: record.clone(),
        roots,
        algorithms: provider.signature_verification_algorithms,
        verify: p.verify != Some(false),
        hostname: p.hostname != Some(false),
    };
    let provider = Arc::new(provider);
    let builder = ClientConfig::builder_with_provider(provider.clone())
        .with_protocol_versions(&versions)
        .map_err(|_| "Invalid TLS protocol range")?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(verifier));
    let mut cfg = if p.client_auth() {
        let chain = decode(&material.cert).map_err(|e| format!("Client certificate · {e}"))?;
        check_chain(&chain)?;
        let mut key = private_key(
            &material.key,
            ctx.files.password.as_ref().map(|p| p.as_str()),
        )?;
        let signing = provider.key_provider.load_private_key(key.clone_key());
        key.zeroize();
        let credential = CertifiedKey::new(
            chain,
            signing.map_err(|_| "Unsupported algorithm or invalid private key")?,
        );
        credential
            .keys_match()
            .map_err(|_| "Client certificate and private key mismatch or unsupported public key")?;
        builder.with_client_cert_resolver(Arc::new(Identity(Arc::new(credential), record)))
    } else {
        builder.with_no_client_auth()
    };
    cfg.resumption = rustls::client::Resumption::disabled();
    cfg.alpn_protocols = vec![b"h2".to_vec(), b"http/1.1".to_vec()];
    Ok(cfg)
}
pub(crate) fn explain(error: &std::io::Error, required: bool, record: &Record) -> String {
    use rustls::{AlertDescription as A, CertificateError as C};
    let tls = error.get_ref().and_then(|e| e.downcast_ref::<Error>());
    let message = match tls {
        Some(Error::InvalidCertificate(C::UnknownIssuer)) => {
            let chain = record
                .lock()
                .ok()
                .map(|r| r.chain.clone())
                .unwrap_or_default();
            if chain
                .first()
                .is_some_and(|der| certificate::inspect(der).self_signed)
            {
                "Self-signed server certificate. Select its trusted CA."
            } else {
                "Unknown CA or incomplete server chain. Check the trusted roots and server intermediates."
            }
        }
        Some(Error::InvalidCertificate(C::Expired | C::ExpiredContext { .. })) => {
            "Server certificate expired. Check certificate dates and system clock."
        }
        Some(Error::InvalidCertificate(C::NotValidYet | C::NotValidYetContext { .. })) => {
            "Server certificate not yet valid. Check the system clock."
        }
        Some(Error::InvalidCertificate(C::NotValidForName | C::NotValidForNameContext { .. })) => {
            "Hostname mismatch. Check the URL and certificate SANs."
        }
        Some(Error::AlertReceived(A::CertificateRequired)) => {
            "The server requires a client certificate."
        }
        Some(Error::AlertReceived(
            A::BadCertificate | A::UnknownCA | A::CertificateExpired | A::UnsupportedCertificate,
        )) => "Server rejected the certificate. Check client identity and issuer.",
        Some(Error::AlertReceived(A::ProtocolVersion)) => {
            "Server rejected the TLS version. Review protocol bounds."
        }
        Some(Error::AlertReceived(alert)) => {
            return format!(
                "Remote TLS alert · {alert:?}{}",
                if required {
                    " · Required hybrid exchange was not established"
                } else {
                    ""
                }
            );
        }
        Some(Error::PeerIncompatible(reason)) => {
            return format!("Incompatible TLS parameters · {reason:?}");
        }
        _ if required => {
            "Required hybrid exchange was not established. Check TLS 1.3 and group compatibility."
        }
        _ if error.kind() == std::io::ErrorKind::UnexpectedEof => {
            "Peer closed the connection during TLS negotiation."
        }
        _ => "TLS handshake failed. Check protocol, cipher, group and certificate compatibility.",
    };
    message.into()
}
