//! Temporary, borrowed JSON index. RawValue keeps even very large numbers verbatim.
use serde::de::{Deserializer, Error, MapAccess, Visitor};
use serde_json::value::RawValue;
use std::{collections::BTreeMap, ops::Range};

type Fields<'a> = BTreeMap<String, &'a RawValue>;
struct Unique;
impl<'de> Visitor<'de> for Unique {
    type Value = Fields<'de>;
    fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("JSON object")
    }
    fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> Result<Self::Value, M::Error> {
        let mut fields = Fields::new();
        while let Some((key, value)) = map.next_entry::<String, &RawValue>()? {
            if fields.insert(key, value).is_some() {
                return Err(M::Error::custom("Duplicate JSON key, editing blocked"));
            }
        }
        Ok(fields)
    }
}

pub(super) struct Node<'a> {
    pub raw: &'a str,
    pub span: Range<usize>,
    pub fields: BTreeMap<String, Self>,
    pub items: Vec<Self>,
}

impl<'a> Node<'a> {
    pub fn parse(source: &'a str) -> Result<Self, String> {
        let root: &RawValue = serde_json::from_str(source.trim_start_matches('\u{feff}'))
            .map_err(|e| format!("Expected Postman v2.1 JSON: {e}"))?;
        Self::index(source, root, 0)
    }
    fn index(source: &'a str, value: &'a RawValue, depth: usize) -> Result<Self, String> {
        if depth > 96 {
            return Err("JSON nesting exceeds 96 levels".into());
        }
        let raw = value.get();
        let start = raw.as_ptr() as usize - source.as_ptr() as usize;
        let mut node = Self {
            raw,
            span: start..start + raw.len(),
            fields: BTreeMap::new(),
            items: Vec::new(),
        };
        if raw.starts_with('{') {
            let fields = serde_json::Deserializer::from_str(raw)
                .deserialize_map(Unique)
                .map_err(|e| e.to_string())?;
            for (k, v) in fields {
                node.fields.insert(k, Self::index(source, v, depth + 1)?);
            }
        } else if raw.starts_with('[') {
            for v in serde_json::from_str::<Vec<&RawValue>>(raw).map_err(|e| e.to_string())? {
                node.items.push(Self::index(source, v, depth + 1)?);
            }
        }
        Ok(node)
    }
    pub fn get(&self, key: &str) -> Option<&Self> {
        self.fields.get(key)
    }
    pub fn text(&self) -> Option<String> {
        serde_json::from_str(self.raw).ok()
    }
    pub fn string(&self, key: &str) -> Option<String> {
        self.get(key)?.text()
    }
    pub fn array(&self) -> bool {
        self.raw.starts_with('[')
    }
    pub fn enabled(&self) -> bool {
        !self.get("disabled").is_some_and(|v| v.raw == "true")
    }
    pub fn null(&self) -> bool {
        self.raw == "null"
    }
}
