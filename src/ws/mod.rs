//! Portable WebSocket templates. Session state is deliberately separate.
mod frame;
pub mod layout;
mod runtime;
use crate::request::Draft;
pub use runtime::{Channel, Event, Session, channel};
use serde::{Deserialize, Serialize};
use serde_json::Value;
pub const LIMIT: usize = 4 * 1024 * 1024;
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Config {
    pub protocol: String,
    pub subprotocols: String,
    pub messages: Vec<Message>,
    pub reconnect: bool,
    pub interval_ms: u64,
    pub attempts: u32,
    pub controls: bool,
    pub scroll: bool,
    pub namespace: String,
    pub path: String,
    pub namespace_auth: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub layout_ref: String,
    pub layout: Vec<layout::Field>,
}
impl Default for Config {
    fn default() -> Self {
        Self {
            protocol: "raw".into(),
            subprotocols: String::new(),
            messages: vec![],
            reconnect: true,
            interval_ms: 1000,
            attempts: 0,
            controls: false,
            scroll: true,
            namespace: "/".into(),
            path: "/socket.io/".into(),
            namespace_auth: String::new(),
            layout_ref: String::new(),
            layout: vec![],
        }
    }
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Message {
    pub name: String,
    pub kind: String,
    pub data: String,
    pub on_connect: bool,
    pub on_reconnect: bool,
    pub values: layout::Values,
    pub event: String,
    pub ack: bool,
    #[serde(skip)]
    pub reply_id: Option<u64>,
    pub attachment: String,
    #[serde(flatten)]
    pub extra: std::collections::BTreeMap<String, Value>,
}
impl Default for Message {
    fn default() -> Self {
        Self {
            name: "Message".into(),
            kind: "text".into(),
            data: String::new(),
            on_connect: false,
            on_reconnect: false,
            values: Default::default(),
            event: "message".into(),
            ack: false,
            reply_id: None,
            attachment: String::new(),
            extra: Default::default(),
        }
    }
}
pub fn draft() -> Draft {
    Draft {
        socket: Some(Box::default()),
        url: "ws://".into(),
        method: "WS".into(),
        ..Default::default()
    }
}
pub(crate) fn definition(d: &Draft, prior: Option<&str>) -> Result<Value, String> {
    let mut obj: Value = serde_json::from_str(prior.unwrap_or("{}")).map_err(|e| e.to_string())?;
    let cfg = d.socket.as_ref().ok_or("Connection definition missing")?;
    let v = serde_json::to_value(cfg).map_err(|e| e.to_string())?;
    obj.as_object_mut()
        .ok_or("Invalid connection")?
        .extend(v.as_object().ok_or("Invalid options")?.clone());
    if cfg.layout_ref.is_empty() {
        obj.as_object_mut()
            .ok_or("Invalid connection")?
            .remove("layoutRef");
    }
    obj["url"] = d.url.clone().into();
    obj["headers"] = serde_json::json!(d.headers);
    obj["auth"] = serde_json::json!(d.auth);
    obj["tls"] = serde_json::json!(d.tls);
    obj["bypass"] = d.bypass.into();
    Ok(obj)
}
pub fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    let mut s = String::new();
    for b in bytes {
        let _ = write!(s, "{b:02X} ");
    }
    s
}
impl Config {
    pub fn prefix(&self) -> String {
        if self.namespace == "/" {
            String::new()
        } else {
            format!("{},", self.namespace)
        }
    }
    pub fn handshake(&self, d: &Draft) -> Result<Draft, String> {
        let mut h = d.clone();
        h.socket = None;
        h.method = "GET".into();
        h.redirects = false;
        if h.has_active_body() || !matches!(self.protocol.as_str(), "raw" | "custom" | "socket.io")
        {
            return Err("Unsupported socket settings".into());
        }
        h.url = format!(
            "http{}",
            d.url
                .strip_prefix("ws")
                .filter(|s| s.starts_with("://") || s.starts_with("s://"))
                .ok_or("Enter a ws:// or wss:// URL")?
        );
        if self.protocol == "socket.io" {
            if !self.path.starts_with('/')
                || self.path.contains(['?', '#', '\\'])
                || !self.namespace.starts_with('/')
                || self.namespace.contains([',', '?', '#'])
            {
                return Err("Invalid Engine.IO path or namespace".into());
            }
            let (base, q) = h.url.split_once('?').unwrap_or((&h.url, ""));
            let (scheme, rest) = base.split_once("://").ok_or("Invalid origin")?;
            let host = rest.split('/').next().unwrap_or_default();
            if q.split('&')
                .any(|kv| kv.starts_with("transport=") || kv.starts_with("EIO="))
            {
                return Err("Only direct WebSocket transport with EIO=4 is supported".into());
            }
            h.url = format!(
                "{scheme}://{host}{}?EIO=4&transport=websocket{}{}",
                self.path,
                if q.is_empty() { "" } else { "&" },
                q
            );
        }
        h.parse_url();
        Ok(h)
    }
}
impl Message {
    pub fn payload(&self, c: &Config) -> Result<(u8, Vec<u8>), String> {
        if c.protocol == "raw"
            && (matches!(self.kind.as_str(), "text" | "json") && self.data.len() > LIMIT
                || self.kind == "hex"
                    && self.data.bytes().filter(u8::is_ascii_hexdigit).count() > LIMIT * 2)
        {
            return Err("Message exceeds 4 MiB".into());
        }
        let pair = if c.protocol == "custom" {
            (2, layout::encode(&c.layout, &self.values)?)
        } else {
            match self.kind.as_str() {
                "text" => (1, self.data.as_bytes().to_vec()),
                "json" => {
                    serde_json::from_str::<&serde_json::value::RawValue>(&self.data)
                        .map_err(|e| e.to_string())?;
                    (1, self.data.as_bytes().to_vec())
                }
                "hex" => (2, crate::body::data::hex(&self.data)?),
                "cbor" => (2, crate::body::compose::encode(&self.data)?),
                _ => return Err("Unknown message type".into()),
            }
        };
        if pair.1.len() > LIMIT {
            return Err("Message exceeds 4 MiB".into());
        }
        Ok(pair)
    }
}
