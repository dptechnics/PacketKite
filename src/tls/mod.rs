//! HTTPS policy is portable. File bindings, approvals and passwords are local.
pub mod certificate;
#[cfg(feature = "review")]
pub mod fixture;
mod handshake;
pub(crate) use handshake::{Material, configure, explain};
use rustls::pki_types::CertificateDer;
use serde::{Deserialize, Serialize};
use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
    time::Duration,
};
use zeroize::Zeroizing;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Exchange {
    #[default]
    Automatic,
    PreferHybrid,
    RequireHybrid,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Version {
    #[default]
    Auto,
    V12,
    V13,
}

/// Missing fields inherit individually. File tokens are opaque, never OS paths.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Policy {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub verify: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hostname: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub custom_only: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub client: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[serde(rename = "askKeyPassword")]
    pub password: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min: Option<Version>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max: Option<Version>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exchange: Option<Exchange>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ca: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cert: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    #[serde(flatten)]
    pub extra: std::collections::BTreeMap<String, serde_json::Value>,
    #[serde(skip)]
    pub invalid: bool,
}
impl Policy {
    pub fn effective(parent: Option<&Self>, child: Option<&Self>) -> Self {
        let mut p = parent.cloned().unwrap_or_default();
        if let Some(c) = child {
            macro_rules! overlay { ($($field:ident),*)=>{$(if c.$field.is_some(){p.$field.clone_from(&c.$field);})*}; }
            overlay!(
                verify,
                hostname,
                custom_only,
                client,
                password,
                min,
                max,
                exchange,
                ca,
                cert,
                key
            );
            p.invalid |= c.invalid;
        }
        p
    }
    pub fn insecure(&self) -> Option<&'static str> {
        match (self.verify == Some(false), self.hostname == Some(false)) {
            (true, true) => Some("Warning · Certificate and hostname checks disabled"),
            (true, _) => Some("Warning · Certificate trust check disabled"),
            (_, true) => Some("Warning · Hostname check disabled"),
            _ => None,
        }
    }
    pub fn has_ca(&self) -> bool {
        self.ca.as_ref().is_some_and(|s| !s.is_empty())
    }
    pub fn client_auth(&self) -> bool {
        self.client == Some(true)
    }
    /// Explicit protocol constraints require encryption, even without
    /// any origin-bound credentials or trust settings.
    pub fn requires_https(&self) -> bool {
        self.restricted()
            || self.min.unwrap_or_default() != Version::Auto
            || self.max.unwrap_or_default() != Version::Auto
            || self.exchange.unwrap_or_default() != Exchange::Automatic
    }
    pub fn restricted(&self) -> bool {
        self.client_auth() || self.has_ca() || self.insecure().is_some()
    }
    pub fn validate(&self) -> Result<(), String> {
        if self.invalid {
            return Err("Unsupported TLS settings. Review the collection extension.".into());
        }
        if self.max == Some(Version::V12)
            && (self.min == Some(Version::V13) || self.exchange == Some(Exchange::RequireHybrid))
        {
            return Err(
                "TLS 1.2 maximum conflicts with TLS 1.3 or required hybrid exchange".into(),
            );
        }
        if self.custom_only == Some(true) && !self.has_ca() {
            return Err("Custom-only trust requires a CA bundle".into());
        }
        if self.client_auth()
            && [self.cert.as_deref(), self.key.as_deref()]
                .iter()
                .any(|s| s.unwrap_or_default().is_empty())
        {
            return Err("Select both the client certificate and private key".into());
        }
        Ok(())
    }
}

/// Explicitly authorized bindings, created outside the portable document.
#[derive(Default, Clone)]
pub struct Files {
    pub ca: Option<PathBuf>,
    pub cert: Option<PathBuf>,
    pub key: Option<PathBuf>,
    pub password: Option<Zeroizing<String>>,
}
#[derive(Default, Clone)]
pub struct Context {
    pub policy: Policy,
    pub files: Files,
    pub approved_origin: Option<String>,
    pub trace: Trace,
    pub pool: Option<crate::transport::Pool>,
}
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Check {
    #[default]
    Unknown,
    Disabled,
    Passed,
    Failed,
}
/// Only this allowlist may be retained with an ordinary previous response.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Summary {
    #[serde(default)]
    pub format: String,
    #[serde(default)]
    pub public_key: String,
    pub protocol: String,
    pub cipher: String,
    pub group: String,
    pub classification: String,
    pub alpn: String,
    pub signature: String,
    pub trust: Check,
    pub hostname: Check,
    pub client: String,
    pub duration: Duration,
    pub reused: bool,
    pub resumed: Option<bool>,
}
#[derive(Debug, Default, Clone)]
pub struct Evidence {
    pub summary: Summary,
    pub target: String,
    pub sni: String,
    pub remote: String,
    pub http: String,
    pub chain: Arc<[CertificateDer<'static>]>,
    pub failure: Option<String>,
    pub local: String,
}
/// Independent of the response so an aborted handshake can retain public evidence.
#[derive(Default, Clone)]
pub struct Trace(Arc<Mutex<Vec<Arc<Mutex<Evidence>>>>>);
impl Trace {
    pub(crate) fn begin(&self, e: Evidence) -> Arc<Mutex<Evidence>> {
        let item = Arc::new(Mutex::new(e));
        if let Ok(mut list) = self.0.lock() {
            if list.len() >= 12 {
                list.remove(0);
            }
            list.push(item.clone());
        }
        item
    }
    pub fn snapshots(&self) -> Vec<Evidence> {
        self.0
            .lock()
            .map(|list| {
                list.iter()
                    .filter_map(|item| item.lock().ok().map(|e| e.clone()))
                    .collect()
            })
            .unwrap_or_default()
    }
}
pub fn classify(group: Option<rustls::NamedGroup>) -> &'static str {
    use rustls::NamedGroup::*;
    match group {
        Some(X25519MLKEM768) => "Hybrid · X25519 + ML-KEM-768",
        Some(secp256r1MLKEM768) => "Hybrid · P-256 + ML-KEM-768",
        Some(secp384r1MLKEM1024) => "Hybrid · P-384 + ML-KEM-1024",
        Some(MLKEM512 | MLKEM768 | MLKEM1024) => "Post-quantum",
        Some(X25519 | secp256r1 | secp384r1 | secp521r1 | X448) => "Classical",
        Some(_) => "Unknown",
        None => "Unavailable",
    }
}
