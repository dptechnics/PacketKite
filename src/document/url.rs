//! Lossless object field patches inside the edited request.
use super::{Draft, Node};
use crate::request::Param;
use serde_json::Value;

type Result<T> = std::result::Result<T, String>;
fn quote(v: &str) -> String {
    Value::String(v.into()).to_string()
}

/// Patch only requested fields, leaving all other source ranges verbatim.
pub(super) fn fields(raw: &str, changes: Vec<(&str, String)>) -> Result<String> {
    let obj = Node::parse(raw)?;
    if !raw.starts_with('{') {
        return Err("Expected an editable object".into());
    }
    let mut patches = vec![];
    let mut add = vec![];
    for (name, value) in changes {
        if let Some(old) = obj.get(name) {
            if old.raw == value || old.text().is_some_and(|s| quote(&s) == value) {
                continue;
            }
            patches.push((old.span.clone(), value))
        } else {
            add.push(format!("{}:{value}", quote(name)))
        }
    }
    patches.sort_by_key(|(span, _)| span.start);
    let mut out = raw.to_owned();
    for (span, value) in patches.into_iter().rev() {
        out.replace_range(span, &value)
    }
    if !add.is_empty() {
        let comma = if obj.fields.is_empty() { "" } else { "," };
        out.insert_str(out.len() - 1, &format!("{comma}{}", add.join(",")))
    }
    Ok(out)
}

pub(super) fn rows(node: &Node) -> Vec<Param> {
    node.items
        .iter()
        .map(|row| {
            let desc = row.get("description");
            Param {
                key: row.string("key").unwrap_or_default(),
                value: row.string("value"),
                disabled: !row.enabled(),
                description: desc
                    .and_then(|v| v.text().or_else(|| v.string("content")))
                    .unwrap_or_default(),
                original: Some(row.raw.into()),
            }
        })
        .collect()
}
fn row(p: &Param) -> Result<String> {
    let raw = p.original.as_deref().unwrap_or("{}");
    let obj = Node::parse(raw)?;
    let mut changes = vec![];
    if obj.string("key").unwrap_or_default() != p.key || obj.get("key").is_none() {
        changes.push(("key", quote(&p.key)))
    }
    if obj.string("value") != p.value {
        changes.push((
            "value",
            p.value.as_deref().map_or_else(|| "null".into(), quote),
        ))
    }
    if obj.enabled() == p.disabled {
        changes.push(("disabled", p.disabled.to_string()))
    }
    if let Some(desc) = obj.get("description").filter(|d| d.raw.starts_with('{')) {
        if desc.string("content").unwrap_or_default() != p.description {
            changes.push((
                "description",
                fields(desc.raw, vec![("content", quote(&p.description))])?,
            ))
        }
    } else if obj.string("description").unwrap_or_default() != p.description {
        changes.push(("description", quote(&p.description)))
    }
    fields(raw, changes)
}
pub(super) fn headers(d: &Draft) -> Result<String> {
    let mut rows = vec![];
    for (i, h) in d.headers.iter().enumerate() {
        let raw = d
            .header_meta
            .get(i)
            .and_then(|v| v.as_deref())
            .unwrap_or("{}");
        let mut updates = vec![("key", quote(&h.key)), ("value", quote(&h.value))];
        if Node::parse(raw)?.enabled() == h.disabled {
            updates.push(("disabled", h.disabled.to_string()))
        }
        rows.push(fields(raw, updates)?);
    }
    Ok(format!("[{}]", rows.join(",")))
}
fn parts(s: &str, sep: char, old: Option<&Node>) -> Result<String> {
    if old.is_some_and(|v| !v.array()) {
        return Ok(quote(s));
    }
    let mut result = vec![];
    for (i, part) in s.split(sep).enumerate() {
        if let Some(v) = old
            .and_then(|v| v.items.get(i))
            .filter(|n| n.raw.starts_with('{'))
        {
            result.push(fields(v.raw, vec![("value", quote(part))])?)
        } else {
            result.push(quote(part))
        }
    }
    Ok(format!("[{}]", result.join(",")))
}
pub(super) fn render(raw: &str, d: &Draft) -> Result<String> {
    let structured = raw.starts_with('{');
    if !structured
        && !d
            .params
            .iter()
            .any(|p| p.disabled || !p.description.is_empty())
    {
        return Ok(quote(&d.url));
    }
    let raw = if structured { raw } else { "{}" };
    let obj = Node::parse(raw)?;
    let mut changes = vec![("raw", quote(&d.url))];
    let (base, hash) = d
        .url
        .split_once('#')
        .map_or((d.url.as_str(), ""), |(a, b)| (a, b));
    let base = base.split('?').next().unwrap_or("");
    let (scheme, rest) = base.split_once("://").unwrap_or(("", base));
    if !scheme.is_empty() || obj.get("protocol").is_some() {
        changes.push(("protocol", quote(scheme)))
    }
    let (authority, path) = rest
        .split_once('/')
        .map_or((rest, None), |(a, b)| (a, Some(b)));
    let (host, port) = authority
        .rsplit_once(':')
        .filter(|(_, p)| !p.contains(']'))
        .unwrap_or((authority, ""));
    changes.push(("host", parts(host, '.', obj.get("host"))?));
    if !port.is_empty() || obj.get("port").is_some() {
        changes.push(("port", quote(port)))
    }
    if let Some(path) = path {
        changes.push(("path", parts(path, '/', obj.get("path"))?))
    } else if obj.get("path").is_some() {
        changes.push(("path", "[]".into()))
    }
    if !hash.is_empty() || obj.get("hash").is_some() {
        changes.push(("hash", quote(hash)))
    }
    let mut synced;
    let params = if d.params.is_empty() && d.url.contains('?') {
        synced = d.clone();
        synced.parse_url();
        &synced.params
    } else {
        &d.params
    };
    if !params.is_empty() || obj.get("query").is_some() {
        let list = params.iter().map(row).collect::<Result<Vec<_>>>()?;
        changes.push(("query", format!("[{}]", list.join(","))))
    }
    fields(raw, changes)
}
