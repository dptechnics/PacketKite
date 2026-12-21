//! Bounded offline decoding of public certificates. Parsing confers no trust.
use base64::{Engine, engine::general_purpose::STANDARD};
use rustls::pki_types::CertificateDer;
use std::io::Read;
use x509_parser::{
    der_parser::oid::Oid,
    objects::{oid_registry, oid2sn},
    prelude::*,
};

pub type Der = CertificateDer<'static>;
pub const LIMIT: usize = 2 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Format {
    X509,
    MtcMarker,
    MalformedMarker,
    Unknown,
}
impl Format {
    pub fn label(&self) -> &'static str {
        match self {
            Self::X509 => "X.509",
            Self::MtcMarker => {
                "X.509 · MTC experimental marker detected · verification unavailable"
            }
            Self::MalformedMarker => "Malformed or unsupported MTC marker",
            Self::Unknown => "Unknown certificate format",
        }
    }
}
pub struct Details {
    pub format: Format,
    pub fields: Vec<(&'static str, String)>,
    pub warning: Option<String>,
    pub self_signed: bool,
}

pub(crate) fn read(
    path: &std::path::Path,
    kind: &str,
) -> Result<zeroize::Zeroizing<Vec<u8>>, String> {
    let file =
        std::fs::File::open(path).map_err(|e| format!("Cannot open {kind} ({})", e.kind()))?;
    if !file
        .metadata()
        .is_ok_and(|m| m.is_file() && m.len() <= LIMIT as u64)
    {
        return Err(format!("Select a regular {kind} file up to 2 MiB"));
    }
    let mut bytes = zeroize::Zeroizing::new(Vec::new());
    file.take(LIMIT as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| format!("Cannot read {kind}"))?;
    if bytes.is_empty() || bytes.len() > LIMIT {
        return Err(format!("Empty or oversized {kind}"));
    }
    Ok(bytes)
}
pub fn load(path: &std::path::Path) -> Result<Vec<Der>, String> {
    decode(&read(path, "certificate")?)
}
pub fn decode(bytes: &[u8]) -> Result<Vec<Der>, String> {
    if bytes.len() > LIMIT {
        return Err("Certificate bundle exceeds 2 MiB".into());
    }
    let mut certs = vec![];
    if bytes.trim_ascii_start().starts_with(b"-----BEGIN") {
        let mut rest = bytes.trim_ascii();
        while !rest.is_empty() {
            if certs.len() >= 128 || !rest.starts_with(b"-----BEGIN CERTIFICATE-----") {
                return Err("Expected up to 128 PEM certificates".into());
            }
            let (tail, pem) =
                x509_parser::pem::parse_x509_pem(rest).map_err(|_| "Invalid PEM certificate")?;
            if pem.label != "CERTIFICATE" || tail.len() >= rest.len() {
                return Err("Expected public certificate PEM".into());
            }
            certs.push(Der::from(pem.contents));
            rest = tail.trim_ascii();
        }
    } else {
        certs.push(Der::from(bytes.to_vec()))
    }
    for c in &certs {
        parse(c)?;
    }
    Ok(certs)
}
pub(crate) fn parse(bytes: &[u8]) -> Result<X509Certificate<'_>, String> {
    let (tail, cert) =
        parse_x509_certificate(bytes).map_err(|_| "Invalid X.509 certificate encoding")?;
    if !tail.is_empty() {
        return Err("Unexpected data after DER certificate".into());
    }
    Ok(cert)
}
pub fn pem(bytes: &[u8]) -> String {
    let mut out = "-----BEGIN CERTIFICATE-----\n".to_owned();
    for row in STANDARD.encode(bytes).as_bytes().chunks(64) {
        out.push_str(&String::from_utf8_lossy(row));
        out.push('\n');
    }
    out.push_str("-----END CERTIFICATE-----\n");
    out
}
fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    let mut s = String::new();
    for b in bytes {
        let _ = write!(s, "{b:02X}");
    }
    s
}
pub(crate) fn algorithm(oid: &Oid<'_>) -> String {
    let name = match oid.to_id_string().as_str() {
        "2.16.840.1.101.3.4.3.17" => "ML-DSA-44 · Post-quantum",
        "2.16.840.1.101.3.4.3.18" => "ML-DSA-65 · Post-quantum",
        "2.16.840.1.101.3.4.3.19" => "ML-DSA-87 · Post-quantum",
        "1.2.840.10045.2.1" => "EC · Classical",
        "1.2.840.113549.1.1.1" => "RSA · Classical",
        "1.3.101.112" => "Ed25519 · Classical",
        _ => oid2sn(oid, oid_registry()).unwrap_or("Unknown"),
    };
    format!("{name} ({oid})")
}
/// Draft -09 uses both AlgorithmIdentifiers, without parameters. The opaque
/// signature bits are never interpreted as a verified inclusion proof.
pub(crate) fn format(c: &X509Certificate<'_>) -> Format {
    const MTC: &str = "1.3.6.1.5.5.7.6.67";
    let a = &c.signature_algorithm;
    let b = &c.tbs_certificate.signature;
    if a.algorithm.to_id_string() != MTC && b.algorithm.to_id_string() != MTC {
        return Format::X509;
    }
    if a != b
        || a.parameters.is_some()
        || c.signature_value.unused_bits != 0
        || c.signature_value.data.len() < 4
    {
        Format::MalformedMarker
    } else {
        Format::MtcMarker
    }
}
pub fn inspect(bytes: &[u8]) -> Details {
    let mut fields = vec![
        ("Encoded size", format!("{} bytes", bytes.len())),
        (
            "SHA-256",
            hex(aws_lc_rs::digest::digest(&aws_lc_rs::digest::SHA256, bytes).as_ref()),
        ),
    ];
    let Ok(c) = parse(bytes) else {
        return Details {
            format: Format::Unknown,
            fields,
            warning: Some("Invalid or unsupported certificate".into()),
            self_signed: false,
        };
    };
    let format = format(&c);
    let valid = c.validity();
    let now = ASN1Time::now();
    let warning = if now < valid.not_before {
        Some("Not yet valid".into())
    } else if now > valid.not_after {
        Some("Expired".into())
    } else {
        None
    };
    fields.extend([
        ("Subject", c.subject().to_string()),
        ("Issuer", c.issuer().to_string()),
        (
            "Common name",
            c.subject()
                .iter_common_name()
                .filter_map(|s| s.as_str().ok())
                .collect::<Vec<_>>()
                .join(", "),
        ),
        ("Serial", c.raw_serial_as_string()),
        (
            "Valid from",
            valid
                .not_before
                .to_rfc2822()
                .unwrap_or_else(|_| valid.not_before.to_string()),
        ),
        (
            "Valid until",
            valid
                .not_after
                .to_rfc2822()
                .unwrap_or_else(|_| valid.not_after.to_string()),
        ),
        (
            "Remaining",
            format!(
                "{} hours",
                (valid.not_after.timestamp() - now.timestamp()) / 3600
            ),
        ),
        ("Public key", algorithm(&c.public_key().algorithm.algorithm)),
        (
            "Certificate signature",
            algorithm(&c.signature_algorithm.algorithm),
        ),
    ]);
    if let Ok(key) = c.public_key().parsed()
        && key.key_size() > 0
    {
        fields.push(("Key size", format!("{} bits", key.key_size())))
    }
    if format == Format::MtcMarker {
        fields.push((
            "Opaque signature field",
            format!("{} bytes · proof not decoded", c.signature_value.data.len()),
        ))
    }
    for ext in c.extensions() {
        match ext.parsed_extension() {
            ParsedExtension::SubjectAlternativeName(s) => fields.push((
                "SAN",
                s.general_names
                    .iter()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
                    .join(", "),
            )),
            ParsedExtension::KeyUsage(k) => fields.push(("Key usage", k.to_string())),
            ParsedExtension::ExtendedKeyUsage(k) => {
                let mut uses = vec![];
                for (on, label) in [
                    (k.any, "Any"),
                    (k.server_auth, "Server auth"),
                    (k.client_auth, "Client auth"),
                    (k.code_signing, "Code signing"),
                    (k.email_protection, "Email"),
                    (k.time_stamping, "Timestamp"),
                    (k.ocsp_signing, "OCSP"),
                ] {
                    if on {
                        uses.push(label.to_owned())
                    }
                }
                uses.extend(k.other.iter().map(ToString::to_string));
                fields.push(("Extended usage", uses.join(", ")));
            }
            ParsedExtension::BasicConstraints(b) => fields.push((
                "Basic constraints",
                format!(
                    "CA {} · path limit {}",
                    b.ca,
                    b.path_len_constraint
                        .map_or("none".into(), |x| x.to_string())
                ),
            )),
            ParsedExtension::SubjectKeyIdentifier(k) => fields.push(("Subject key ID", hex(k.0))),
            ParsedExtension::AuthorityKeyIdentifier(a) => {
                if let Some(k) = &a.key_identifier {
                    fields.push(("Authority key ID", hex(k.0)))
                }
            }
            _ => {}
        }
    }
    let self_signed = c.subject() == c.issuer() && c.verify_signature(None).is_ok();
    Details {
        format,
        fields,
        warning,
        self_signed,
    }
}
