//! Map outbound operations to unresolved HTTP templates. Never consult a network resolver.
use super::{Result, V, json};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
pub(super) struct Resolver {
    root: PathBuf,
    files: BTreeMap<PathBuf, Arc<V>>,
    remaining: usize,
}
impl Resolver {
    pub fn new(path: &Path, doc: Arc<V>) -> Result<Self> {
        let root = path
            .parent()
            .ok_or("Missing source folder")?
            .canonicalize()
            .map_err(|e| e.to_string())?;
        Ok(Self {
            root,
            files: BTreeMap::from([(path.to_owned(), doc)]),
            remaining: 8 << 20,
        })
    }
    fn resolve(&mut self, mut file: PathBuf, mut value: V) -> Result<(PathBuf, V)> {
        let mut visited = BTreeSet::new();
        for _ in 0..24 {
            let Some(reference) = value.get("$ref") else {
                return Ok((file, value));
            };
            let reference = reference.as_str().ok_or("Invalid reference")?;
            let (relative, pointer) = reference.split_once('#').unwrap_or((reference, ""));
            if !relative.is_empty() {
                if relative.contains([':', '\\', '?', '%'])
                    || relative.starts_with('/')
                    || Path::new(relative).is_absolute()
                {
                    return Err("Remote or absolute reference blocked".into());
                }
                let path = file
                    .parent()
                    .ok_or("Missing reference folder")?
                    .canonicalize()
                    .map_err(|_| "Missing reference folder")?
                    .join(relative);
                let mut safe = self.root.clone();
                for part in path
                    .strip_prefix(&self.root)
                    .map_err(|_| "Outside selected folder")?
                    .components()
                {
                    match part {
                        std::path::Component::Normal(p) => safe.push(p),
                        std::path::Component::CurDir => continue,
                        std::path::Component::ParentDir if safe != self.root => {
                            safe.pop();
                        }
                        _ => return Err("Outside selected folder".into()),
                    }
                    if safe
                        .symlink_metadata()
                        .map_err(|_| "Missing reference")?
                        .is_symlink()
                    {
                        return Err("Reference link blocked".into());
                    }
                }
                file = safe.canonicalize().map_err(|_| "Missing reference")?;
                if !file.starts_with(&self.root) {
                    return Err("Outside selected folder".into());
                }
                if !self.files.contains_key(&file) {
                    if self.files.len() >= 64 {
                        return Err("Too many referenced files".into());
                    }
                    let text = super::super::read(&file)?;
                    self.remaining = self
                        .remaining
                        .checked_sub(text.len())
                        .ok_or("Reference budget exceeded")?;
                    self.files
                        .insert(file.clone(), Arc::new(super::source::parse(&text)?));
                }
            }
            if !visited.insert((file.clone(), pointer.to_owned())) {
                return Err("Cyclic reference".into());
            }
            value = self.files[&file]
                .pointer(pointer)
                .ok_or("Missing reference target")?
                .clone();
        }
        Err("Reference depth exceeded".into())
    }
    pub fn operation(
        &mut self,
        root: &V,
        path: &Path,
        route: &str,
        method: &str,
        item: &V,
        op: &V,
    ) -> Result<V> {
        let server = [op, item, root]
            .into_iter()
            .find_map(|v| v.get("servers").and_then(|v| v.get(0)));
        let mut base = server
            .and_then(|v| v["url"].as_str())
            .unwrap_or("")
            .to_string();
        if let Some(vars) = server.and_then(|s| s["variables"].as_object()) {
            for (name, var) in vars {
                let token = format!("{{{name}}}");
                if base.len().saturating_add(
                    base.matches(&token)
                        .count()
                        .saturating_mul(var["default"].as_str().unwrap_or("").len()),
                ) > 65536
                {
                    return Err("Server URL too long".into());
                }
                base = base.replace(
                    &format!("{{{name}}}"),
                    var["default"]
                        .as_str()
                        .ok_or("Server variable needs a default")?,
                )
            }
        }
        if !base.starts_with("http://") && !base.starts_with("https://") {
            base = format!("{{{{base_url}}}}{base}")
        }
        let mut url = format!("{}{}", base.trim_end_matches('/'), route);
        let mut headers = vec![];
        let mut params = BTreeMap::new();
        let mut parameter_budget = 1usize << 20;
        let mut cookies = vec![];
        let mut query = vec![];
        let mut encoded_params = std::collections::BTreeSet::new();
        let mut docs = vec![
            op["description"].as_str().unwrap_or("").to_owned(),
            format!("Tags {}", op["tags"]),
        ];
        for level in [item, op] {
            for raw in level["parameters"].as_array().into_iter().flatten() {
                let (file, mut p) = self.resolve(path.to_owned(), raw.clone())?;
                if p.get("schema").is_some() {
                    p["schema"] = self.resolve(file, p["schema"].clone())?.1
                }
                let name = p["name"]
                    .as_str()
                    .ok_or("Missing parameter name")?
                    .to_owned();
                let location = p["in"]
                    .as_str()
                    .ok_or("Missing parameter location")?
                    .to_owned();
                parameter_budget = parameter_budget
                    .checked_sub(p.to_string().len())
                    .ok_or("Parameter budget exceeded")?;
                params.insert((location, name), p);
            }
        }
        for ((location, name), p) in params {
            let required = p["required"] == true || location == "path";
            let style = if matches!(location.as_str(), "query" | "cookie") {
                "form"
            } else {
                "simple"
            };
            if p["style"].as_str().is_some_and(|s| s != style) || p["allowReserved"] == true {
                return Err(format!("Unsupported serialization for {name}"));
            }
            let schema = &p["schema"];
            let example = [&p["example"], &schema["example"], &schema["default"]]
                .into_iter()
                .find(|v| !v.is_null());
            let scalar = |v: &V| -> Result<String> {
                if v.is_object() || v.is_array() {
                    Err("Unsupported object parameter".into())
                } else {
                    Ok(v.as_str().map_or_else(|| v.to_string(), str::to_owned))
                }
            };
            let mut values = match example {
                Some(V::Array(a)) => a.iter().map(scalar).collect::<Result<Vec<_>>>()?,
                Some(v) => vec![scalar(v)?],
                None => vec![if required {
                    format!("{{{{{name}}}}}")
                } else {
                    String::new()
                }],
            };
            if !p["explode"].as_bool().unwrap_or(style == "form") {
                values = vec![values.join(",")]
            }
            docs.push(format!(
                "{location} {name} · {} · {} · choices {} · {}",
                if required { "required" } else { "optional" },
                values.join(", "),
                schema["enum"],
                p["description"].as_str().unwrap_or("")
            ));
            for value in values {
                if matches!(location.as_str(), "path" | "query")
                    && let Some(var) = value.strip_prefix("{{").and_then(|v| v.strip_suffix("}}"))
                {
                    if var == "base_url" {
                        return Err("Use a distinct parameter name from base_url".into());
                    }
                    encoded_params.insert(var.to_owned());
                }
                match location.as_str() {
                    "path" => {
                        let token = format!("{{{name}}}");
                        let encoded = encode(&value);
                        if url.len().saturating_add(
                            url.matches(&token).count().saturating_mul(encoded.len()),
                        ) > 65536
                        {
                            return Err("URL too long".into());
                        }
                        url = url.replace(&token, &encoded)
                    }
                    "query" => query.push(
                        json!({"key":encode(&name),"value":encode(&value),"disabled":!required}),
                    ),
                    "header" => {
                        headers.push(json!({"key":name,"value":value,"disabled":!required}))
                    }
                    "cookie" => {
                        cookies.push((format!("{}={}", encode(&name), encode(&value)), required))
                    }
                    _ => return Err("Unsupported parameter location".into()),
                }
            }
        }
        if !cookies.is_empty() {
            let values = cookies
                .iter()
                .filter(|v| v.1)
                .map(|p| p.0.as_str())
                .collect::<Vec<_>>()
                .join("; ");
            if !values.is_empty() {
                headers.push(json!({"key":"Cookie","value":values}))
            }
            for (value, _) in cookies.iter().filter(|p| !p.1) {
                headers.push(json!({"key":"Cookie","value":value,"disabled":true}))
            }
        }
        let mut request = json!({"method":method.to_uppercase(),"url":url});
        if !query.is_empty() {
            let q = query
                .iter()
                .filter(|v| v["disabled"] != true)
                .map(|v| {
                    format!(
                        "{}={}",
                        v["key"].as_str().unwrap_or(""),
                        v["value"].as_str().unwrap_or("")
                    )
                })
                .collect::<Vec<_>>();
            if !q.is_empty() {
                url.push('?');
                url.push_str(&q.join("&"))
            }
            let raw = json!({"raw":url,"query":query}).to_string();
            let node = crate::document::Node::parse(&raw)?;
            let draft = crate::request::Draft {
                url,
                params: crate::document::url::rows(node.get("query").ok_or("Missing query")?),
                ..Default::default()
            };
            request["url"] = serde_json::from_str(&crate::document::url::render(&raw, &draft)?)
                .map_err(|e| e.to_string())?;
        }
        if let Some(body) = op.get("requestBody") {
            let (file, body) = self.resolve(path.to_owned(), body.clone())?;
            let content = body["content"]
                .as_object()
                .ok_or("Missing request content")?;
            let (media, fields) = content.iter().next().ok_or("Missing media type")?;
            docs.push(format!(
                "Request media types {}",
                content.keys().cloned().collect::<Vec<_>>().join(", ")
            ));
            let schema = self.resolve(file, fields["schema"].clone())?.1;
            let example = fields
                .get("example")
                .or_else(|| {
                    fields["examples"]
                        .as_object()?
                        .values()
                        .next()?
                        .get("value")
                })
                .or_else(|| schema.get("example"))
                .or_else(|| schema.get("default"));
            let text = example.map_or_else(String::new, |v| {
                if media.contains("json") {
                    v.to_string()
                } else {
                    v.as_str().unwrap_or("").into()
                }
            });
            if body["required"] == true && text.is_empty() {
                docs.push("Required body missing. Supply a value before sending.".into());
                request["x-required-body"] = true.into()
            }
            request["body"] = json!({"mode":"raw","raw":text});
            headers.push(json!({"key":"Content-Type","value":media}))
        }
        if let Some(security) = op.get("security").or_else(|| root.get("security")) {
            docs.push(format!("Security {security}"));
            let choices = security.as_array().ok_or("Invalid security requirements")?;
            if choices.is_empty()
                || choices
                    .iter()
                    .any(|o| o.as_object().is_some_and(|o| o.is_empty()))
            {
                request["auth"] = json!({"type":"noauth"})
            } else {
                let choice = choices[0]
                    .as_object()
                    .filter(|v| v.len() == 1)
                    .ok_or("Combined authentication unsupported")?;
                let key = choice.keys().next().ok_or("Missing security scheme")?;
                let scheme = self
                    .resolve(
                        path.to_owned(),
                        root["components"]["securitySchemes"][key].clone(),
                    )?
                    .1;
                let token = format!("{{{{{key}}}}}");
                request["auth"] = match (scheme["type"].as_str(), scheme["scheme"].as_str()) {
                    (Some("http"), Some("bearer")) => {
                        json!({"type":"bearer","bearer":[{"key":"token","value":token}]})
                    }
                    (Some("http"), Some("basic")) => {
                        json!({"type":"basic","basic":[{"key":"username","value":format!("{{{{{key}_user}}}}")},{"key":"password","value":token}]})
                    }
                    (Some("apiKey"), _)
                        if matches!(scheme["in"].as_str(), Some("query" | "header")) =>
                    {
                        json!({"type":"apikey","apikey":[{"key":"key","value":scheme["name"]},{"key":"value","value":token},{"key":"in","value":scheme["in"]}]})
                    }
                    _ => return Err("Unsupported security scheme".into()),
                }
            }
        }
        if op.get("callbacks").is_some() {
            docs.push("Callbacks are not executed.".into())
        }
        if !encoded_params.is_empty() {
            request["x-packetkite-encode"] = json!(encoded_params)
        }
        request["header"] = headers.into();
        request["description"] = docs.join("\n").into();
        Ok(request)
    }
    pub fn path_item(&mut self, path: &Path, item: &V) -> Result<(PathBuf, V)> {
        self.resolve(path.to_owned(), item.clone())
    }
}
fn encode(v: &str) -> String {
    if v.starts_with("{{") && v.ends_with("}}") {
        return v.into();
    }
    let mut s = String::new();
    for b in v.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
            s.push(b as char)
        } else {
            use std::fmt::Write;
            let _ = write!(s, "%{b:02X}");
        }
    }
    s
}
