//! Encode components before joining them with the style's structural delimiters.
use super::{Result, V, operation::encode};
use std::collections::BTreeSet;

pub(super) fn serialize(
    p: &V,
    name: &str,
    location: &str,
    value: &V,
    variables: &mut BTreeSet<String>,
) -> Result<Vec<(String, String)>> {
    let form = matches!(location, "query" | "cookie");
    let style = p["style"]
        .as_str()
        .unwrap_or(if form { "form" } else { "simple" });
    let explode = p["explode"].as_bool().unwrap_or(style == "form");
    if p["allowReserved"] == true
        || !matches!(
            (location, style),
            ("path", "simple" | "label" | "matrix")
                | (
                    "query",
                    "form" | "pipeDelimited" | "spaceDelimited" | "deepObject"
                )
                | ("cookie", "form")
                | ("header", "simple")
        )
    {
        return Err(format!("Unsupported serialization for {name}"));
    }
    let raw = location == "header";
    let key = if raw { name.into() } else { encode(name) };
    let mut component = |v: &V| -> Result<String> {
        if v.is_object() || v.is_array() {
            return Err(format!("Nested parameter {name} needs a content type"));
        }
        let s = v.as_str().map_or_else(|| v.to_string(), str::to_owned);
        if raw {
            return Ok(s);
        }
        if let Some(var) = s.strip_prefix("{{").and_then(|v| v.strip_suffix("}}")) {
            if var == "base_url" || var.contains(['{', '}']) {
                return Err(format!("Invalid parameter variable {var}"));
            }
            variables.insert(var.into());
        }
        Ok(encode(&s))
    };
    let repeated = value
        .as_array()
        .map(Vec::len)
        .or_else(|| value.as_object().map(|m| m.len()))
        .unwrap_or(1);
    if repeated.saturating_mul(key.len() + 8) > 1 << 20 {
        return Err("Serialized parameter exceeds 1 MiB".into());
    }
    let mut pairs = Vec::new();
    let mut parts = Vec::new();
    match value {
        V::Object(map) => {
            for (k, v) in map {
                let k = if raw { k.clone() } else { encode(k) };
                let s = component(v)?;
                if style == "deepObject" {
                    pairs.push((format!("{key}%5B{k}%5D"), s))
                } else if explode && form {
                    pairs.push((k, s))
                } else if explode {
                    parts.push(format!("{k}={s}"))
                } else {
                    parts.extend([k, s])
                }
            }
        }
        V::Array(a) => {
            for v in a {
                let s = component(v)?;
                if explode && form {
                    pairs.push((key.clone(), s))
                } else if style == "matrix" && explode {
                    parts.push(format!("{key}={s}"))
                } else {
                    parts.push(s)
                }
            }
        }
        _ => parts.push(component(value)?),
    }
    if (style == "deepObject" && (!explode || !value.is_object()))
        || (matches!(style, "spaceDelimited" | "pipeDelimited") && (explode || !value.is_array()))
    {
        return Err(format!("Unsupported {style} shape for {name}"));
    }
    if !pairs.is_empty() {
        return Ok(pairs);
    }
    let s = match style {
        "label" => format!(".{}", parts.join(if explode { "." } else { "," })),
        "matrix" if explode && (value.is_array() || value.is_object()) => {
            format!(";{}", parts.join(";"))
        }
        "matrix" => format!(";{key}={}", parts.join(",")),
        "spaceDelimited" => parts.join("%20"),
        "pipeDelimited" => parts.join("%7C"),
        _ => parts.join(","),
    };
    Ok(vec![(key, s)])
}
