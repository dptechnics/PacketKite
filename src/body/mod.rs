//! Portable unresolved templates. No transport credentials or authorized paths.
pub mod compose;
pub mod data;
pub mod index;
pub mod search;
pub mod store;
pub mod wire;
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value as V, json};
use std::sync::Arc;
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    None,
    Json,
    Xml,
    Text,
    Form,
    Multipart,
    File,
    Hex,
    Graphql,
    Cbor,
    Unsupported,
}
use Mode::*;
impl Mode {
    pub const ALL: [Self; 10] = [
        None, Json, Xml, Text, Form, Multipart, File, Hex, Graphql, Cbor,
    ];
    pub fn name(self) -> &'static str {
        match self {
            None => "None",
            Json => "JSON",
            Xml => "XML",
            Text => "Text",
            Form => "Form URL Encoded",
            Multipart => "Multipart",
            File => "Binary File",
            Hex => "Hex",
            Graphql => "GraphQL",
            Cbor => "CBOR",
            Unsupported => "Unsupported",
        }
    }
    pub fn mime(self) -> &'static str {
        match self {
            None | Unsupported => "",
            Json | Graphql => "application/json",
            Xml => "application/xml",
            Text => "text/plain",
            Form => "application/x-www-form-urlencoded",
            Multipart => "multipart/form-data",
            File | Hex => "application/octet-stream",
            Cbor => "application/cbor",
        }
    }
    pub fn compatible(self, next: Self) -> bool {
        self == next
            || matches!(
                (self, next),
                (Json | Xml | Text, Json | Xml | Text) | (Hex | Cbor, Hex | Cbor)
            )
    }
}
#[derive(Clone, Default, PartialEq)]
pub struct Field {
    pub key: String,
    pub value: String,
    pub disabled: bool,
    pub file: bool,
    pub token: String,
    pub filename: String,
    pub mime: String,
    pub meta: V,
}
#[derive(Clone, Default, PartialEq)]
pub struct Body {
    pub mode: Mode,
    pub disabled: bool,
    pub text: String,
    pub variables: String,
    pub operation: String,
    pub rows: Vec<Field>,
    pub bytes: Vec<u8>,
    pub meta: V,
    pub lazy: Option<Arc<str>>,
}
impl std::fmt::Debug for Body {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("Template").field(&self.mode).finish()
    }
}
impl serde::Serialize for Body {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        if self.lazy.is_none() && matches!(self.mode, Json | Xml | Text) {
            use serde::ser::SerializeMap;
            let v = self.raw_metadata().map_err(serde::ser::Error::custom)?;
            let fields = v
                .as_object()
                .ok_or_else(|| serde::ser::Error::custom("Expected body object"))?;
            let mut map = s.serialize_map(Some(fields.len() + 1))?;
            for (k, v) in fields {
                map.serialize_entry(k, v)?;
            }
            map.serialize_entry("raw", &self.text)?;
            return map.end();
        }
        self.value()
            .map_err(serde::ser::Error::custom)?
            .serialize(s)
    }
}
impl<'de> serde::Deserialize<'de> for Body {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        Ok(Self::parse(V::deserialize(d)?))
    }
}
fn string(v: &V) -> String {
    v.as_str().unwrap_or_default().into()
}
impl Body {
    /// An unopened source might contain a payload. Treat it conservatively
    /// until preparation resolves the lazy template off the UI thread.
    pub fn is_active(&self) -> bool {
        !self.disabled && (self.lazy.is_some() || self.mode != Mode::None)
    }
    pub fn source(raw: &str) -> Self {
        Self {
            lazy: Some(raw.into()),
            ..Default::default()
        }
    }
    pub fn open(&self) -> Result<Self, String> {
        if let Some(raw) = &self.lazy {
            Ok(Self::parse(
                serde_json::from_str(raw).map_err(|_| "Invalid body metadata")?,
            ))
        } else {
            Ok(self.clone())
        }
    }
    pub fn parse(mut v: V) -> Self {
        let fallback = || Self {
            mode: Unsupported,
            meta: v.clone(),
            disabled: v["disabled"] == true,
            ..Default::default()
        };
        let mut b = Self {
            disabled: v["disabled"] == true,
            ..Default::default()
        };
        let mode = string(&v["mode"]);
        match mode.as_str() {
            "raw" if v["raw"].is_string() => {
                if let V::String(text) = v["raw"].take() {
                    b.text = text;
                }
                b.mode = match v.pointer("/options/raw/language").and_then(V::as_str) {
                    Some("json") => Json,
                    Some("xml") => Xml,
                    _ => Text,
                }
            }
            "graphql" if v["graphql"]["query"].is_string() => {
                let q = &v["graphql"];
                b.mode = Graphql;
                b.text = string(&q["query"]);
                b.variables = match &q["variables"] {
                    V::Null => String::new(),
                    V::String(s) => s.clone(),
                    _ => return fallback(),
                };
                b.operation = string(&q["operationName"])
            }
            "urlencoded" | "formdata" if v[&mode].is_array() => {
                b.mode = if mode == "formdata" { Multipart } else { Form };
                for r in v[&mode].as_array().into_iter().flatten() {
                    if !r.is_object()
                        || !r["key"].is_string()
                        || !(r["value"].is_string() || r["value"].is_null())
                        || !matches!(r["type"].as_str(), Some("text" | "file") | Option::None)
                    {
                        return fallback();
                    }
                    let file = r["type"] == "file";
                    if file && b.mode != Multipart {
                        return fallback();
                    }
                    b.rows.push(Field {
                        key: string(&r["key"]),
                        value: string(&r["value"]),
                        disabled: r["disabled"] == true,
                        file,
                        token: string(&r["packetkiteFile"]),
                        filename: string(&r["packetkiteName"]),
                        mime: string(&r["contentType"]),
                        meta: r.clone(),
                    })
                }
            }
            "file" => {
                let ext = &v["options"]["packetkite"];
                if ext.is_null() {
                    b.mode = File;
                    b.rows.push(Field {
                        file: true,
                        token: string(&v["file"]["packetkiteFile"]),
                        ..Default::default()
                    })
                } else {
                    if !v["file"]["src"].is_null()
                        || ext["version"] != 1
                        || !ext["base64"].is_string()
                    {
                        return fallback();
                    }
                    b.mode = match ext["format"].as_str() {
                        Some("cbor") => Cbor,
                        Some("hex") => Hex,
                        _ => return fallback(),
                    };
                    let Ok(bytes) = STANDARD.decode(ext["base64"].as_str().unwrap_or_default())
                    else {
                        return fallback();
                    };
                    b.bytes = bytes;
                }
            }
            _ => return fallback(),
        }
        b.meta = v;
        for k in ["raw", "formdata", "urlencoded"] {
            if k == mode {
                b.meta.as_object_mut().map(|m| m.remove(k));
            }
        }
        if matches!(b.mode, Hex | Cbor) {
            b.meta["options"]["packetkite"]["base64"] = V::Null
        }
        b
    }
    fn raw_metadata(&self) -> Result<V, String> {
        let mut v = if self.meta.is_object() {
            self.meta.clone()
        } else {
            json!({})
        };
        if self.disabled || v.get("disabled").is_some() {
            v["disabled"] = self.disabled.into()
        }
        v["mode"] = "raw".into();
        v.as_object_mut().map(|m| m.remove("raw"));
        if self.mode != Text
            || matches!(
                v.pointer("/options/raw/language").and_then(V::as_str),
                Some("json" | "xml")
            )
        {
            if !v["options"].is_null() && !v["options"].is_object()
                || !v["options"]["raw"].is_null() && !v["options"]["raw"].is_object()
            {
                return Err("Unsupported raw body options".into());
            }
            v["options"]["raw"]["language"] = self.mode.name().to_ascii_lowercase().into()
        }
        Ok(v)
    }
    pub fn value(&self) -> Result<V, String> {
        if let Some(raw) = &self.lazy {
            return serde_json::from_str(raw).map_err(|_| "Invalid request body".into());
        }
        if self.mode == Unsupported {
            return Ok(self.meta.clone());
        }
        let mut v = self.meta.clone();
        if !v.is_object() {
            v = json!({})
        }
        if self.disabled || v.get("disabled").is_some() {
            v["disabled"] = self.disabled.into()
        }
        match self.mode {
            None => return Ok(V::Null),
            Json | Xml | Text => {
                v = self.raw_metadata()?;
                v["raw"] = self.text.clone().into();
            }
            Graphql => {
                v["mode"] = "graphql".into();
                v["graphql"]["query"] = self.text.clone().into();
                v["graphql"]["variables"] = self.variables.clone().into();
                if !self.operation.is_empty() || v["graphql"].get("operationName").is_some() {
                    v["graphql"]["operationName"] = self.operation.clone().into()
                }
            }
            Form | Multipart => {
                let key = if self.mode == Form {
                    "urlencoded"
                } else {
                    "formdata"
                };
                v["mode"] = key.into();
                let mut rows = vec![];
                for f in &self.rows {
                    let mut r = if f.meta.is_object() {
                        f.meta.clone()
                    } else {
                        json!({})
                    };
                    r["key"] = f.key.clone().into();
                    r["disabled"] = f.disabled.into();
                    if self.mode == Multipart {
                        r["type"] = if f.file { "file" } else { "text" }.into();
                        if !f.mime.is_empty() || r.get("contentType").is_some() {
                            r["contentType"] = f.mime.clone().into()
                        }
                    }
                    if f.file {
                        if !f.token.is_empty() {
                            r["src"] = V::Null;
                            r["packetkiteFile"] = f.token.clone().into()
                        }
                        if !f.filename.is_empty() || r.get("packetkiteName").is_some() {
                            r["packetkiteName"] = f.filename.clone().into()
                        }
                    } else {
                        r["value"] = f.value.clone().into()
                    }
                    rows.push(r)
                }
                v[key] = rows.into()
            }
            File => {
                v["mode"] = "file".into();
                if !v["file"].is_object() {
                    v["file"] = json!({"src":null})
                }
                if let Some(f) = self.rows.first().filter(|r| !r.token.is_empty()) {
                    v["file"]["src"] = V::Null;
                    v["file"]["packetkiteFile"] = f.token.clone().into()
                }
            }
            Hex | Cbor => {
                v["mode"] = "file".into();
                if !v["file"].is_object() {
                    v["file"] = json!({"src":null})
                }
                let ext = &mut v["options"]["packetkite"];
                ext["version"] = 1.into();
                ext["format"] = self.mode.name().to_ascii_lowercase().into();
                ext["base64"] = STANDARD.encode(&self.bytes).into()
            }
            Unsupported => {}
        }
        Ok(v)
    }
    pub(crate) fn needs_resolution(&self) -> bool {
        self.is_active()
            && (self.mode == Unsupported
                || [&self.text, &self.variables, &self.operation]
                    .iter()
                    .any(|s| s.contains("{{"))
                || self.rows.iter().any(|r| {
                    !r.disabled && (r.key.contains("{{") || !r.file && r.value.contains("{{"))
                }))
    }
    pub(crate) fn resolve(
        &mut self,
        mut expand: impl FnMut(&str) -> Result<String, String>,
    ) -> Result<(), String> {
        if self.disabled {
            return Ok(());
        }
        if self.mode == Unsupported {
            return Err("Unsupported or ambiguous body. Review file and embedded data.".into());
        }
        let mut apply = |s: &mut String| -> Result<(), String> {
            if s.contains("{{") {
                *s = expand(s)?
            }
            Ok(())
        };
        apply(&mut self.text)?;
        apply(&mut self.variables)?;
        apply(&mut self.operation)?;
        for r in self.rows.iter_mut().filter(|r| !r.disabled) {
            apply(&mut r.key)?;
            if !r.file {
                apply(&mut r.value)?
            }
        }
        Ok(())
    }
}
