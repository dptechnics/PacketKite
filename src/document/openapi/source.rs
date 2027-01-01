//! Locate the owned root field. Reparse and compare the unowned contract
//! both before and after a patch. Reject ambiguous source forms.
use super::{Result, V};
use crate::document::Node;
const KEY: &str = "x-packetkite";
pub(super) fn parse(text: &str) -> Result<V> {
    let raw = text.trim_start_matches('\u{feff}');
    if raw.trim_start().starts_with('{') {
        Node::parse(raw)?;
        return serde_json::from_str(raw).map_err(|e| e.to_string());
    }
    // Harden the YAML subset before any alias expansion. Quoted examples
    // containing these tokens may need to be expressed as JSON instead.
    if raw
        .split(|c: char| c.is_whitespace() || "[{,:".contains(c))
        .any(|s| s.starts_with(['!', '&', '*']) || s.starts_with("<<:"))
    {
        return Err("YAML tags, anchors and aliases are unsupported".into());
    }
    let y: serde_yaml_ng::Value = serde_yaml_ng::from_str(raw).map_err(|e| e.to_string())?;
    serde_json::to_value(y).map_err(|e| e.to_string())
}
fn json(text: &str, value: Option<&V>) -> Result<String> {
    let root = Node::parse(text)?;
    let mut out = text.to_owned();
    if let Some(ext) = root.get(KEY) {
        if let Some(v) = value {
            out.replace_range(ext.span.clone(), &v.to_string());
        } else {
            // Start immediately after the previous value. Decode the actual key
            // to allow whitespace and escaped key characters.
            let prev = root
                .fields
                .values()
                .filter(|n| n.span.end < ext.span.start)
                .map(|n| n.span.end)
                .max();
            let mut start = prev.unwrap_or(root.span.start + 1);
            let mut end = ext.span.end;
            if prev.is_none() {
                if let Some(next) = root
                    .fields
                    .values()
                    .filter(|n| n.span.start > end)
                    .map(|n| n.span.start)
                    .min()
                {
                    let comma = text[end..next].find(',').ok_or("Missing JSON separator")?;
                    end += comma + 1;
                }
            } else {
                start += text[start..ext.span.start]
                    .find(',')
                    .ok_or("Missing separator")?;
            }
            out.replace_range(start..end, "")
        }
    } else if let Some(v) = value {
        let pos = root
            .fields
            .values()
            .map(|n| n.span.end)
            .max()
            .ok_or("Invalid OpenAPI root")?;
        out.insert_str(pos, &format!(",\"{KEY}\":{v}"))
    }
    Ok(out)
}
fn yaml(text: &str, has: bool, value: Option<&V>) -> Result<String> {
    let mut start = None;
    let mut end = text.len();
    let mut offset = 0;
    for line in text.split_inclusive('\n') {
        let s = line.trim_end();
        if s.starts_with("...") && (s == "..." || s.starts_with("... #")) {
            end = offset;
            break;
        }
        if !s.starts_with(char::is_whitespace) && !s.is_empty() && !s.starts_with('#') {
            if start.is_some() {
                end = offset;
                break;
            }
            if s.starts_with("x-packetkite:")
                || s.starts_with("'x-packetkite':")
                || s.starts_with("\"x-packetkite\":")
            {
                start = Some(offset)
            }
        }
        offset += line.len();
    }
    if start.is_some() != has {
        return Err("Ambiguous YAML root extension. Save a separate copy.".into());
    }
    let start = start.unwrap_or(end);
    let nl = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let mut replacement = String::new();
    if let Some(v) = value {
        if start != 0 && !text[..start].ends_with('\n') {
            replacement.push_str(nl)
        }
        replacement.push_str(&format!("{KEY}: {v}{nl}"))
    }
    for line in text[start..end].split_inclusive('\n') {
        if line.trim_start().starts_with('#') || line.trim().is_empty() {
            replacement.push_str(line)
        } else if (line.contains(" #") || line.contains("\t#"))
            // Our writer emits one complete JSON value. A real trailing
            // comment cannot parse as part of it. Keep rejecting ambiguous YAML.
            && !line.strip_prefix("x-packetkite:").is_some_and(|raw|
                serde_json::from_str::<&serde_json::value::RawValue>(raw).is_ok())
        {
            return Err("Ambiguous inline YAML comment inside the extension".into());
        }
    }
    let mut out = text.to_owned();
    out.replace_range(start..end, &replacement);
    Ok(out)
}
pub(super) fn patch(text: &str, value: Option<&V>) -> Result<String> {
    let mut contract = parse(text)?;
    let old = contract
        .as_object_mut()
        .ok_or("Invalid contract")?
        .remove(KEY);
    if old.is_none() && value.is_none() {
        return Ok(text.into());
    }
    let out = if text
        .trim_start_matches('\u{feff}')
        .trim_start()
        .starts_with('{')
    {
        json(text, value)?
    } else {
        yaml(text, old.is_some(), value)?
    };
    let mut after = parse(&out)?;
    if after
        .as_object_mut()
        .ok_or("Invalid output")?
        .remove(KEY)
        .as_ref()
        != value
        || after != contract
    {
        return Err("Cannot safely preserve OpenAPI contract".into());
    }
    Ok(out)
}
