//! Portable settings. Raw JSON stays in the source document, never in the credential cache.
use super::{Node, Span, url::fields};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

#[derive(Default, Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Auth {
    pub kind: String,
    pub user: String,
    pub secret: String,
    pub query: bool,
}
impl Auth {
    pub fn label(&self) -> &str {
        match self.kind.as_str() {
            "" => "Inherit from parent",
            "noauth" => "No Auth",
            "basic" => "Basic Auth",
            "bearer" => "Bearer Token",
            "apikey" => "API Key",
            "digest" => "Digest Auth",
            _ => "Unsupported authentication",
        }
    }
    pub fn supported(&self) -> bool {
        matches!(
            self.kind.as_str(),
            "" | "noauth" | "basic" | "bearer" | "apikey" | "digest"
        )
    }
    pub(super) fn read(node: &Node) -> Self {
        let Some(a) = node.get("auth").filter(|a| !a.null()) else {
            return Self::default();
        };
        let kind = a
            .string("type")
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "unsupported".into());
        let get = |key: &str| {
            a.get(&kind)
                .and_then(|v| {
                    v.items
                        .iter()
                        .find(|r| r.string("key").as_deref() == Some(key))
                })
                .and_then(|r| r.string("value"))
                .unwrap_or_default()
        };
        let user = get(if kind == "apikey" { "key" } else { "username" });
        let secret = get(match kind.as_str() {
            "apikey" => "value",
            "bearer" => "token",
            _ => "password",
        });
        let query = get("in") == "query";
        Self {
            kind,
            user,
            secret,
            query,
        }
    }
    pub(super) fn render(&self, old: Option<&Node>) -> Result<String, String> {
        if self.kind.is_empty() {
            return Ok("null".into());
        }
        if !self.supported() {
            return Err("Choose a supported authentication method".into());
        }
        let old = old.filter(|n| n.raw.starts_with('{'));
        let mut changes = vec![("type", quote(&self.kind))];
        let pairs = match self.kind.as_str() {
            "noauth" => vec![],
            "bearer" => vec![("token", self.secret.as_str())],
            "apikey" => vec![
                ("key", self.user.as_str()),
                ("value", self.secret.as_str()),
                ("in", if self.query { "query" } else { "header" }),
            ],
            _ => vec![
                ("username", self.user.as_str()),
                ("password", self.secret.as_str()),
            ],
        };
        if !pairs.is_empty() {
            let rows = old.and_then(|a| a.get(&self.kind));
            let mut items: Vec<_> = rows
                .map(|n| n.items.iter().map(|r| r.raw.to_owned()).collect())
                .unwrap_or_default();
            for (key, value) in pairs {
                if let Some(i) = rows.and_then(|rs| {
                    rs.items
                        .iter()
                        .position(|r| r.string("key").as_deref() == Some(key))
                }) {
                    items[i] = fields(&items[i], vec![("value", quote(value))])?;
                } else {
                    items.push(
                        serde_json::json!({"key":key,"value":value,"type":"string"}).to_string(),
                    )
                }
            }
            changes.push((&self.kind, array(rows, items)));
        }
        fields(old.map_or("{}", |n| n.raw), changes)
    }
}
fn quote(s: &str) -> String {
    Value::String(s.into()).to_string()
}
fn array(old: Option<&Node>, items: Vec<String>) -> String {
    if let Some(n) = old.filter(|v| v.array() && v.items.len() == items.len()) {
        let mut raw = n.raw.to_owned();
        for (item, value) in n.items.iter().zip(items).rev() {
            raw.replace_range(
                item.span.start - n.span.start..item.span.end - n.span.start,
                &value,
            )
        }
        raw
    } else {
        format!("[{}]", items.join(","))
    }
}
#[derive(Default, Clone, Debug, PartialEq)]
pub struct Variable {
    pub name: String,
    pub value: String,
    pub description: String,
    pub disabled: bool,
    pub ask: bool,
    pub original: Option<usize>,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Profile {
    pub tls: Option<Box<crate::tls::Policy>>,
    pub variables: Vec<Variable>,
    /// Empty address is the collection. Folder addresses use source item ordinals.
    pub scopes: BTreeMap<Vec<usize>, (String, Auth)>,
    pub incompatible: bool,
}
impl Profile {
    pub fn effective<'a>(&'a self, at: &[usize], auth: &'a Auth) -> (&'a Auth, String) {
        if !auth.kind.is_empty() {
            return (auth, "Request".into());
        }
        for i in (0..=at.len()).rev() {
            if let Some((_, a)) = self.scopes.get(&at[..i])
                && !a.kind.is_empty()
            {
                let path = (0..=i)
                    .filter_map(|j| self.scopes.get(&at[..j]).map(|s| s.0.as_str()))
                    .collect::<Vec<_>>()
                    .join(" / ");
                return (a, path);
            }
        }
        static NONE: std::sync::LazyLock<Auth> = std::sync::LazyLock::new(|| Auth {
            kind: "noauth".into(),
            ..Default::default()
        });
        (&NONE, "Default".into())
    }
    pub(super) fn read(root: &Node, name: &str) -> Self {
        let mut out = Self {
            tls: read_tls(root),
            ..Default::default()
        };
        let ext = root.get("packetkite");
        out.incompatible = ext.is_some_and(|e| {
            !e.raw.starts_with('{')
                || e.get("version").is_none_or(|n| n.raw != "1")
                || e.get("askOnUse")
                    .is_some_and(|n| !n.array() || n.items.iter().any(|r| r.text().is_none()))
        });
        let ask = ext.and_then(|e| e.get("askOnUse"));
        if let Some(rows) = root.get("variable") {
            out.incompatible |= !rows.array();
            for (i, row) in rows.items.iter().enumerate() {
                let name = row
                    .string("key")
                    .or_else(|| row.string("id"))
                    .unwrap_or_default();
                let ask =
                    ask.is_some_and(|a| a.items.iter().any(|v| v.text().as_ref() == Some(&name)));
                let description = row
                    .get("description")
                    .and_then(|n| n.text().or_else(|| n.string("content")))
                    .unwrap_or_default();
                let value = row
                    .get("value")
                    .filter(|n| !n.null())
                    .map(|n| n.text().unwrap_or_else(|| n.raw.into()))
                    .unwrap_or_default();
                out.variables.push(Variable {
                    name,
                    value: if ask { String::new() } else { value },
                    description,
                    ask,
                    disabled: !row.enabled(),
                    original: Some(i),
                });
            }
        }
        fn visit(n: &Node, at: &mut Vec<usize>, name: String, p: &mut Profile) {
            p.scopes.insert(at.clone(), (name, Auth::read(n)));
            if let Some(items) = n.get("item") {
                for (i, row) in items.items.iter().enumerate() {
                    if row.get("request").is_none() {
                        at.push(i);
                        visit(row, at, row.string("name").unwrap_or_default(), p);
                        at.pop();
                    }
                }
            }
        }
        visit(root, &mut vec![], name.into(), &mut out);
        out
    }
    pub(super) fn patches(
        &self,
        source: &str,
        old: &Self,
        patches: &mut Vec<(Span, String)>,
    ) -> Result<(), String> {
        if self == old {
            return Ok(());
        }
        let root = Node::parse(source)?;
        let mut extension = vec![];
        if self.tls != old.tls {
            extension.push(("tls", tls_value(self.tls.as_deref())?));
        }
        if self.variables != old.variables {
            if self.incompatible {
                return Err("Unsupported variable extension version".into());
            }
            let rows = root.get("variable");
            let mut names = std::collections::HashSet::new();
            let mut ask = vec![];
            let mut vars = vec![];
            for v in &self.variables {
                if v.name.trim().is_empty() || !names.insert(&v.name) {
                    return Err("Variable names must be nonempty and unique".into());
                }
                let prior = v.original.and_then(|i| old.variables.get(i));
                let raw = v
                    .original
                    .and_then(|i| rows?.items.get(i))
                    .map_or("{}", |r| r.raw);
                let row = Node::parse(raw)?;
                let mut edits = vec![];
                if prior.is_none_or(|p| p.name != v.name) {
                    edits.push(("key", quote(&v.name)))
                }
                if v.ask {
                    ask.push(&v.name)
                }
                if v.ask || prior.is_none_or(|p| p.value != v.value || p.ask != v.ask) {
                    edits.push(("value", quote(if v.ask { "" } else { &v.value })))
                }
                if row.enabled() == v.disabled {
                    edits.push(("disabled", v.disabled.to_string()))
                }
                if prior.map_or("", |p| &p.description) != v.description {
                    let mut d = quote(&v.description);
                    if let Some(desc) = row.get("description").filter(|n| n.raw.starts_with('{')) {
                        d = fields(desc.raw, vec![("content", d)])?
                    }
                    edits.push(("description", d))
                }
                vars.push(fields(raw, edits)?)
            }
            patch(&root, "variable", array(rows, vars), patches);
            let old_ask: Vec<_> = old
                .variables
                .iter()
                .filter(|v| v.ask)
                .map(|v| &v.name)
                .collect();
            if ask != old_ask {
                extension.push(("askOnUse", serde_json::json!(ask).to_string()));
            }
        }
        if !extension.is_empty() {
            if self.incompatible {
                return Err("Unsupported collection extension".into());
            }
            extension.push(("version", "1".into()));
            let ext = root.get("packetkite").map_or("{}", |n| n.raw);
            patch(&root, "packetkite", fields(ext, extension)?, patches);
        }
        for (at, (_, a)) in &self.scopes {
            if old.scopes.get(at).is_some_and(|s| s.1 == *a) {
                continue;
            }
            let mut n = &root;
            for &i in at {
                n = n
                    .get("item")
                    .and_then(|v| v.items.get(i))
                    .ok_or("Stale settings")?
            }
            patch(n, "auth", a.render(n.get("auth"))?, patches)
        }
        Ok(())
    }
}
fn patch(node: &Node, key: &str, value: String, patches: &mut Vec<(Span, String)>) {
    if let Some(v) = node.get(key) {
        patches.push((v.span.clone(), value))
    } else {
        let pos = node.span.start + 1;
        patches.push((pos..pos, format!("{}:{value},", quote(key))))
    }
}

pub(super) fn read_tls(node: &Node) -> Option<Box<crate::tls::Policy>> {
    let ext = node.get("packetkite")?;
    let raw = ext.get("tls").filter(|n| !n.null())?;
    let mut tls: crate::tls::Policy =
        serde_json::from_str(raw.raw).unwrap_or_else(|_| crate::tls::Policy {
            invalid: true,
            ..Default::default()
        });
    tls.invalid |= ext.get("version").is_none_or(|v| v.raw != "1");
    Some(Box::new(tls))
}
pub(super) fn tls_value(policy: Option<&crate::tls::Policy>) -> Result<String, String> {
    if policy.is_some_and(|p| p.invalid) {
        return Err("Unsupported TLS configuration".into());
    }
    serde_json::to_string(&policy).map_err(|_| "Cannot encode TLS policy".into())
}
