use super::*;
use crate::{body::Body, document::profile::Auth};
/// Generated alternatives contain unresolved templates only.
#[derive(Default)]
pub struct Choices {
    pub servers: Vec<String>,
    route: String,
    pub bodies: Vec<(String, String, String)>,
    pub security: Vec<(String, Auth)>,
}
impl Choices {
    pub(in crate::document) fn read(req: &Node) -> Option<Box<Self>> {
        let servers = req.get("x-servers")?;
        let mut options = Self {
            servers: servers.items.iter().filter_map(Node::text).collect(),
            route: req.string("x-route")?,
            bodies: req
                .get("x-bodies")
                .and_then(|n| serde_json::from_str(n.raw).ok())
                .unwrap_or_default(),
            ..Default::default()
        };
        for pair in req
            .get("x-security")
            .map(|v| v.items.as_slice())
            .unwrap_or_default()
        {
            let raw = format!("{{\"auth\":{}}}", pair.items.get(1)?.raw);
            options.security.push((
                pair.items.first()?.text()?,
                Auth::read(&Node::parse(&raw).ok()?),
            ));
        }
        Some(Box::new(options))
    }
    /// Preserve edited query rows including disabled entries.
    pub fn server(&self, d: &mut Draft, base: &str) {
        let original = d.url.split('?').next().unwrap_or("");
        let route = self
            .servers
            .iter()
            .filter_map(|s| original.strip_prefix(s))
            .filter(|r| r.starts_with('/'))
            .min_by_key(|r| r.len())
            .unwrap_or(&self.route);
        d.url = format!("{}{route}", base.trim_end_matches('/'));
        d.rebuild_url();
    }
    pub fn body(&self, d: &mut Draft, index: usize) {
        let Some((media, _, text)) = self.bodies.get(index) else {
            return;
        };
        d.body = Some(Arc::new(Body::parse(json!({"mode":"raw","raw":text}))));
        if let Some(h) = d
            .headers
            .iter_mut()
            .find(|h| h.key.eq_ignore_ascii_case("Content-Type"))
        {
            h.value.clone_from(media);
            h.disabled = false;
        } else {
            d.headers.push(Header {
                key: "Content-Type".into(),
                value: media.clone(),
                disabled: false,
            });
            d.header_meta.push(None)
        }
    }
}

pub(in crate::document) fn export(text: &str) -> Result<String> {
    fn clean(
        rows: &mut V,
        variables: &mut Vec<V>,
        servers: &mut BTreeMap<String, String>,
    ) -> Result<()> {
        for row in list(rows)? {
            if row.get("item").is_some() {
                clean(&mut row["item"], variables, servers)?;
                continue;
            }
            if row.get("x-orphan").is_some() {
                return Err("Reassign missing operations before export".into());
            }
            if let Some(req) = row["request"].as_object_mut() {
                if req.contains_key("x-blocked") {
                    return Err("Resolve unsupported operations before export".into());
                }
                let mut selected = None;
                let raw = req
                    .get("url")
                    .and_then(|u| u.as_str().or_else(|| u["raw"].as_str()))
                    .unwrap_or("")
                    .to_owned();
                for base in req
                    .get("x-servers")
                    .and_then(V::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(V::as_str)
                {
                    if base.is_empty() || base.starts_with("{{") {
                        continue;
                    }
                    let name = servers.entry(base.into()).or_insert_with(|| {
                        let mut i = variables.len() + 1;
                        while variables.iter().any(|v| v["key"] == format!("server_{i}")) {
                            i += 1
                        }
                        let name = format!("server_{i}");
                        variables.push(json!({"key":name,"value":base}));
                        name
                    });
                    if let Some(tail) = raw.strip_prefix(base).filter(|v| v.starts_with('/'))
                        && selected.as_ref().is_none_or(|(len, _)| *len < base.len())
                    {
                        selected = Some((base.len(), format!("{{{{{name}}}}}{tail}")));
                    }
                }
                if let Some((_, url)) = selected {
                    let mut d = Draft {
                        url,
                        ..Default::default()
                    };
                    let previous = req["url"].to_string();
                    let n = Node::parse(&previous)?;
                    if let Some(query) = n.get("query") {
                        d.params = super::super::url::rows(query)
                    }
                    let rebuilt = super::super::url::render(&previous, &d)?;
                    req.insert(
                        "url".into(),
                        serde_json::from_str(&rebuilt).map_err(|e| e.to_string())?,
                    );
                }
                let responses = req.remove("x-responses");
                for key in [
                    "x-servers",
                    "x-route",
                    "x-security",
                    "x-bodies",
                    "x-required-body",
                ] {
                    req.remove(key);
                }
                if let Some(v) = responses {
                    row["response"] = v
                }
            }
            if let Some(fields) = row.as_object_mut() {
                fields.remove("x-operation");
                fields.remove("x-id");
            }
        }
        Ok(())
    }
    let mut root: V = serde_json::from_str(text).map_err(|e| e.to_string())?;
    let mut variables = root["variable"].as_array().cloned().unwrap_or_default();
    clean(&mut root["item"], &mut variables, &mut BTreeMap::new())?;
    root["variable"] = variables.into();
    if let Some(o) = root.as_object_mut() {
        for k in ["known", "version", "packetkite"] {
            o.remove(k);
        }
    }
    Ok(root.to_string())
}
