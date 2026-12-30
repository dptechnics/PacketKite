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
        let servers = [op, item, root]
            .into_iter()
            .find_map(|v| v["servers"].as_array().filter(|a| !a.is_empty()));
        let mut bases = vec![];
        let mut budget = 1usize << 20;
        for server in servers
            .into_iter()
            .flatten()
            .map(Some)
            .chain(servers.is_none().then_some(None))
        {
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
                base = format!("{{{{base_url}}}}/{}", base.trim_start_matches('/'))
            }

            budget = budget
                .checked_sub(base.len() + 1)
                .ok_or("Server budget exceeded")?;
            bases.push(base.trim_end_matches('/').to_owned());
        }
        let base = &bases[0];
        let mut url = format!("{}{}", base.trim_end_matches('/'), route);
        let mut headers = vec![];
        let mut params = BTreeMap::new();
        let mut parameter_budget = 1usize << 20;
        let mut cookies = vec![];
        let mut query = vec![];
        let mut encoded_params = std::collections::BTreeSet::new();
        let mut docs = vec![];
        if let Some(description) = op["description"].as_str().filter(|v| !v.is_empty()) {
            docs.push(description.to_owned())
        }
        if let Some(tags) = op["tags"].as_array().filter(|tags| !tags.is_empty()) {
            docs.push(format!(
                "Tags · {}",
                tags.iter()
                    .filter_map(V::as_str)
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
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
                if let Some(content) = p.get("content") {
                    let map = content
                        .as_object()
                        .filter(|v| v.len() == 1)
                        .ok_or("Expected one parameter media type")?;
                    let (media, fields) = map.iter().next().ok_or("Empty parameter content")?;
                    if !media.contains("json") && !media.starts_with("text/") {
                        return Err(format!("Unsupported parameter content {media}"));
                    }
                    let example = fields
                        .get("example")
                        .or_else(|| {
                            fields["examples"]
                                .as_object()?
                                .values()
                                .find_map(|v| v.get("value"))
                        })
                        .or_else(|| fields["schema"].get("example"))
                        .or_else(|| fields["schema"].get("default"))
                        .map(|v| body_text(media, v));
                    docs.push(format!("Parameter {name} · {media}"));
                    if let Some(text) = example {
                        p["example"] = text.into()
                    }
                }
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
            let schema = &p["schema"];
            let named = p["examples"]
                .as_object()
                .and_then(|v| v.values().find_map(|v| v.get("value")));
            let fallback = V::String(if required {
                format!("{{{{{name}}}}}")
            } else {
                String::new()
            });
            let value = p
                .get("example")
                .or(named)
                .or_else(|| schema.get("example"))
                .or_else(|| schema.get("default"))
                .unwrap_or(&fallback);

            let values =
                super::parameters::serialize(&p, &name, &location, value, &mut encoded_params)?;
            let mut details = vec![
                format!("{location} {name}"),
                if required {
                    "required".into()
                } else {
                    "optional".into()
                },
            ];
            if let Some(example) = p.get("example").or(named).or_else(|| schema.get("example")) {
                details.push(format!("example {example}"))
            }
            if let Some(default) = schema.get("default") {
                details.push(format!("default {default}"))
            }
            if let Some(options) = schema.get("enum") {
                details.push(format!("choices {options}"))
            }
            if let Some(desc) = p["description"].as_str() {
                details.push(desc.into())
            }
            docs.push(details.join(" · "));
            for (key, value) in values {
                match location.as_str() {
                    "path" => {
                        let token = format!("{{{name}}}");
                        let encoded = value;
                        if url.len().saturating_add(
                            url.matches(&token).count().saturating_mul(encoded.len()),
                        ) > 65536
                        {
                            return Err("URL too long".into());
                        }
                        url = url.replace(&token, &encoded)
                    }
                    "query" => query.push(json!({"key":key,"value":value,"disabled":!required})),
                    "header" => {
                        headers.push(json!({"key":name,"value":value,"disabled":!required}))
                    }
                    "cookie" => cookies.push((format!("{key}={value}"), required)),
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
                url: url.clone(),
                params: crate::document::url::rows(node.get("query").ok_or("Missing query")?),
                ..Default::default()
            };
            request["url"] = serde_json::from_str(&crate::document::url::render(&raw, &draft)?)
                .map_err(|e| e.to_string())?;
        }
        request["x-servers"] = json!(bases);
        request["x-route"] = url
            .strip_prefix(base)
            .unwrap_or("")
            .split('?')
            .next()
            .unwrap_or("")
            .into();
        if let Some(body) = op.get("requestBody") {
            let (file, body) = self.resolve(path.to_owned(), body.clone())?;
            let content = body["content"]
                .as_object()
                .ok_or("Missing request content")?;
            let mut bodies = vec![];
            for (media, fields) in content {
                let schema = self.resolve(file.clone(), fields["schema"].clone())?.1;
                if let Some(required) = schema["required"].as_array().filter(|v| !v.is_empty()) {
                    docs.push(format!(
                        "{media} · required fields {}",
                        required
                            .iter()
                            .filter_map(V::as_str)
                            .collect::<Vec<_>>()
                            .join(", ")
                    ));
                }
                let mut examples = self.examples(&file, fields, media, &mut budget)?;
                if examples.is_empty() {
                    let text = schema
                        .get("example")
                        .or_else(|| schema.get("examples")?.get(0))
                        .or_else(|| schema.get("default"))
                        .map(|v| body_text(media, v))
                        .unwrap_or_default();
                    budget = budget
                        .checked_sub(text.len() + media.len() + 64)
                        .ok_or("Example budget exceeded")?;
                    examples.push(("default".into(), text))
                }
                for (label, text) in examples {
                    bodies.push(json!([media, label, text]))
                }
            }
            let first = bodies
                .iter()
                .find(|v| v[2] != "")
                .or_else(|| bodies.first())
                .ok_or("Missing media type")?;
            if body["required"] == true {
                request["x-required-body"] = true.into();
                docs.push("Request body required".into());
            }
            request["body"] = json!({"mode":"raw","raw":first[2]});
            headers.push(json!({"key":"Content-Type","value":first[0]}));
            request["x-bodies"] = bodies.into();
        }
        let mut responses = vec![];
        for (status, response) in op["responses"].as_object().into_iter().flatten() {
            let Ok(code) = status.parse::<u16>() else {
                continue;
            };
            let (file, r) = self.resolve(path.to_owned(), response.clone())?;
            for (media, fields) in r["content"].as_object().into_iter().flatten() {
                for (label, text) in self.examples(&file, fields, media, &mut budget)? {
                    budget = budget
                        .checked_sub(
                            r["description"].as_str().map_or(0, str::len) + media.len() + 64,
                        )
                        .ok_or("Response budget exceeded")?;
                    responses.push(json!({"name":format!("{code} {media} {label}"),"code":code,"status":r["description"].as_str().unwrap_or(""),"header":[{"key":"Content-Type","value":media}],"body":text}));
                }
            }
        }
        if !responses.is_empty() {
            request["x-responses"] = responses.into()
        }
        if let Some(security) = op.get("security").or_else(|| root.get("security")) {
            let choices = security.as_array().ok_or("Invalid security requirements")?;
            let mut options = vec![];
            if choices.is_empty() {
                options.push(json!(["Anonymous",{"type":"noauth"}]))
            }
            for requirement in choices {
                let choice = requirement
                    .as_object()
                    .ok_or("Invalid security requirement")?;
                if choice.is_empty() {
                    if options.first().is_none_or(|v| v[1]["type"] != "noauth") {
                        options.insert(0, json!(["Anonymous",{"type":"noauth"}]));
                    }
                    continue;
                }
                if choice.len() != 1 {
                    docs.push(format!("Unsupported combined authentication {requirement}"));
                    continue;
                }
                let option = (|| -> Result<V> {
                    let key = choice.keys().next().ok_or("Missing security scheme")?;
                    let scheme = self
                        .resolve(
                            path.to_owned(),
                            root["components"]["securitySchemes"][key].clone(),
                        )?
                        .1;
                    let token = format!("{{{{{key}}}}}");
                    let auth = match (scheme["type"].as_str(), scheme["scheme"].as_str()) {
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
                    };

                    Ok(json!([key, auth]))
                })();
                match option {
                    Ok(v) => options.push(v),
                    Err(e) => docs.push(format!("{requirement} · {e}")),
                }
            }
            request["auth"] = options.first().ok_or_else(|| docs.join(" / "))?[1].clone();
            request["x-security"] = options.into()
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
    fn examples(
        &mut self,
        file: &Path,
        fields: &V,
        media: &str,
        budget: &mut usize,
    ) -> Result<Vec<(String, String)>> {
        let mut examples = vec![];
        if let Some(v) = fields.get("example") {
            let text = body_text(media, v);
            *budget = budget
                .checked_sub(text.len() + media.len() + 64)
                .ok_or("Example budget exceeded")?;
            examples.push(("example".into(), text))
        }
        for (name, raw) in fields["examples"].as_object().into_iter().flatten() {
            let (_, e) = self.resolve(file.to_owned(), raw.clone())?;
            if let Some(v) = e.get("value") {
                let text = body_text(media, v);
                *budget = budget
                    .checked_sub(text.len() + media.len() + name.len() + 64)
                    .ok_or("Example budget exceeded")?;
                examples.push((name.clone(), text))
            }
        }
        Ok(examples)
    }
    pub fn path_item(&mut self, path: &Path, item: &V) -> Result<(PathBuf, V)> {
        self.resolve(path.to_owned(), item.clone())
    }
}
pub(super) fn encode(v: &str) -> String {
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

fn body_text(media: &str, v: &V) -> String {
    if media.contains("json") {
        v.to_string()
    } else {
        v.as_str().map_or_else(|| v.to_string(), str::to_owned)
    }
}
