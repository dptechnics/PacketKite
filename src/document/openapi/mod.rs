//! OpenAPI 3 adapter. The editor sees a projected collection while only
//! differences and layout are persisted in the owned root extension.
pub(super) mod choices;
mod operation;
mod parameters;
mod source;
use super::*;
use serde_json::{Value as V, json};
use std::sync::Arc;
type Result<T> = std::result::Result<T, String>;
const KEY: &str = "x-packetkite";
pub(super) struct Contract {
    base: BTreeMap<String, V>,
    extension: V,
    pub warning: String,
}
fn list(v: &mut V) -> Result<&mut Vec<V>> {
    v.as_array_mut()
        .ok_or_else(|| "Invalid workspace items".into())
}
fn bind(rows: &mut V, base: &BTreeMap<String, V>, save: bool, budget: &mut usize) -> Result<()> {
    for row in list(rows)? {
        if row.get("item").is_some() {
            bind(&mut row["item"], base, save, budget)?;
            continue;
        }
        if save && let Some(original) = row.get("x-orphan") {
            *row = original.clone();
            continue;
        }
        let Some(key) = row["x-operation"].as_str() else {
            continue;
        };
        let Some(template) = base.get(key).filter(|v| v["x-id"] == row["x-id"]) else {
            if save {
                return Err("Invalid operation binding".into());
            }
            let warning = format!(
                "Missing or ambiguous operation {key}. Right-click to reassign this variant."
            );
            *row = json!({"name":format!("{} (unbound)",row["name"].as_str().unwrap_or(key)),"x-orphan":row,"request":{"method":"GET","url":"","x-blocked":warning}});
            continue;
        };
        if save {
            let req = row["request"].as_object_mut().ok_or("Invalid operation")?;
            req.retain(|k, v| template["request"].get(k) != Some(v));
            if row["name"] == template["name"] {
                row.as_object_mut().ok_or("Invalid row")?.remove("name");
            }
        } else {
            *budget = budget
                .checked_sub(template.to_string().len())
                .ok_or("Expanded variants exceed 32 MiB")?;
            let mut item = template.clone();
            if let Some(fields) = row.as_object() {
                for (k, v) in fields {
                    if k != "request" {
                        item[k] = v.clone()
                    }
                }
            }
            if row.get("name").is_some() {
                item["name"] = row["name"].clone()
            }
            for (name, value) in row["request"].as_object().ok_or("Invalid override")? {
                item["request"][name] = value.clone()
            }
            *row = item;
        }
    }
    Ok(())
}
impl Contract {
    pub fn open(path: &Path, text: &str) -> Result<(Self, String)> {
        let doc = Arc::new(source::parse(text)?);
        let version = doc["openapi"].as_str().ok_or("Expected OpenAPI version")?;
        if !matches!(version.split('.').collect::<Vec<_>>().as_slice(),["3","0"|"1"|"2",n] if n.parse::<u32>().is_ok())
        {
            return Err("Expected OpenAPI 3.0, 3.1 or 3.2".into());
        }
        let title = doc["info"]["title"].as_str().ok_or("Expected API title")?;
        let ext = doc
            .get(KEY)
            .cloned()
            .unwrap_or_else(|| json!({"version":1}));
        let mut warnings = vec![];
        let supported = ext["version"] == 1;
        if !supported {
            warnings.push("Unsupported extension version. Read only.".into())
        }
        let mut base = BTreeMap::new();
        let mut folders = BTreeMap::<String, Vec<V>>::new();
        let mut resolver = operation::Resolver::new(path, doc.clone())?;
        let mut remaining = MAX_SOURCE as usize;
        for (route, item) in doc["paths"].as_object().into_iter().flatten() {
            if !route.starts_with('/') {
                continue;
            }
            let (file, item) = match resolver.path_item(path, item) {
                Ok(v) => v,
                Err(e) => {
                    warnings.push(format!("{route} · {e}"));
                    continue;
                }
            };
            for method in [
                "get", "head", "options", "trace", "post", "put", "patch", "delete", "query",
            ] {
                let Some(op) = item.get(method) else { continue };
                let key = format!("{} {route}", method.to_uppercase());
                let id = op["operationId"].as_str();
                let name = op["summary"].as_str().or(id).unwrap_or(&key);
                let tag = op["tags"][0].as_str().unwrap_or("Untagged");
                let req = match resolver.operation(&doc, &file, route, method, &item, op) {
                    Ok(req) => req,
                    Err(e) => {
                        warnings.push(format!("{key} · {e}"));
                        json!({"method":method.to_uppercase(),"url":"","x-blocked":e})
                    }
                };
                let row = json!({"name":name,"x-operation":key,"x-id":id,"request":req});
                remaining = remaining
                    .checked_sub(row.to_string().len())
                    .ok_or("Expanded operations exceed 32 MiB")?;
                base.insert(key, row.clone());
                folders.entry(tag.into()).or_default().push(row);
            }
        }
        // Duplicate IDs are unsuitable as stable keys. Bind new rows by route.
        let mut ids = BTreeMap::<String, usize>::new();
        for row in base.values() {
            if let Some(id) = row["x-id"].as_str() {
                *ids.entry(id.to_owned()).or_default() += 1
            }
        }
        for r in base.values_mut().chain(folders.values_mut().flatten()) {
            if r["x-id"].as_str().is_some_and(|id| ids[id] > 1) {
                r["x-id"] = V::Null
            }
        }
        let mut root = json!({"info":{"name":title,"schema":"https://schema.getpostman.com/json/collection/v2.1.0/collection.json"},"item":[]});
        for (tag, rows) in folders {
            list(&mut root["item"])?.push(json!({"name":tag,"item":rows}));
        }
        if supported {
            let mut variables = vec![];
            let mut ask = vec![];
            for (name, v) in ext["variables"].as_object().into_iter().flatten() {
                if v["askOnUse"] == true {
                    ask.push(name)
                }
                variables.push(json!({"key":name,"value":v.as_str().or_else(||v["value"].as_str()).unwrap_or("")}))
            }
            root["variable"] = variables.into();
            let mut sockets = ext["websockets"].as_array().cloned().unwrap_or_default();
            for (i, s) in sockets.iter_mut().enumerate() {
                if !s.is_object() {
                    return Err("Invalid connection".into());
                }
                s["position"] = (root["item"].as_array().map_or(0, Vec::len) + i).into()
            }
            root["packetkite"] = json!({"version":1,"askOnUse":ask,"websockets":sockets});
            if let Some(v) = ext.get("layouts") {
                root["packetkite"]["layouts"] = v.clone()
            }
            let auth = &ext["authentication"];
            if auth["type"] == "bearer" {
                root["auth"] =
                    json!({"type":"bearer","bearer":[{"key":"token","value":auth["token"]}]})
            } else if auth.is_object() {
                root["auth"] = auth.clone()
            }
            if ext.get("workspace").is_none() {
                for saved in ext["requests"].as_array().into_iter().flatten() {
                    let mut matches = base.values().filter(|r| {
                        saved["operationId"].is_string() && r["x-id"] == saved["operationId"]
                    });
                    if let Some(row) = matches.next()
                        && matches.next().is_none()
                    {
                        let mut variant = row.clone();
                        if let Some(name) = saved.get("name") {
                            variant["name"] = name.clone()
                        }
                        if let Some(overrides) = saved["overrides"].as_object() {
                            for (k, v) in overrides {
                                variant["request"][k] = v.clone()
                            }
                        }
                        remaining = remaining
                            .checked_sub(variant.to_string().len())
                            .ok_or("Expanded variants exceed 32 MiB")?;
                        let at = list(&mut root["item"])?.len();
                        list(&mut root["item"])?.push(variant);
                        if let Some(sockets) = root["packetkite"]["websockets"].as_array_mut() {
                            for (i, v) in sockets.iter_mut().enumerate() {
                                v["position"] = (at + i + 1).into()
                            }
                        }
                    } else {
                        warnings.push("Missing or ambiguous operationId".into());
                        let orphan = json!({"name":saved["name"],"x-operation":format!("unresolved {}",saved["operationId"]),"x-id":saved["operationId"],"request":saved.get("overrides").cloned().unwrap_or_else(||json!({}))});
                        list(&mut root["item"])?.push(json!({"name":format!("{} (unbound)",saved["name"].as_str().unwrap_or("Variant")),"x-orphan":orphan,"request":{"method":"GET","url":"","x-blocked":"Missing operation. Right-click to reassign."}}))
                    }
                }
            }
            if let Some(workspace) = ext.get("workspace") {
                let mut saved = workspace.clone();
                if saved["version"] != 1 {
                    return Err("Unsupported workspace version".into());
                }
                if let Err(e) = bind(&mut saved["item"], &base, false, &mut (MAX_SOURCE as usize)) {
                    warnings.push(format!("Workspace unavailable · {e}"));
                } else {
                    if saved["item"].to_string().contains("\"x-orphan\"") {
                        warnings.push("Missing or ambiguous operation. Reassign unbound entries from the sidebar.".into())
                    }
                    let keys = saved["known"]
                        .as_array()
                        .ok_or("Missing operation index")?
                        .clone();
                    for (key, row) in &base {
                        if !keys.iter().any(|k| k == key) {
                            list(&mut saved["item"])?.push(row.clone())
                        }
                    }
                    if !saved["info"].is_object() {
                        return Err("Invalid workspace info".into());
                    }
                    saved["info"]["schema"] = root["info"]["schema"].clone();
                    root = saved;
                }
            }
        }
        if root.to_string().len() > MAX_SOURCE as usize {
            return Err("Expanded operations exceed 32 MiB".into());
        }
        Ok((
            Self {
                base,
                extension: ext,
                warning: warnings.join("\n"),
            },
            root.to_string(),
        ))
    }
    pub fn render(&self, original: &str, projection: &str) -> Result<String> {
        if self.extension["version"] != 1
            || self.extension.get("workspace").is_some()
                && self.warning.contains("Workspace unavailable")
        {
            return Err("Resolve the unsupported extension or missing operation first".into());
        }
        let mut v: V = serde_json::from_str(projection).map_err(|e| e.to_string())?;
        bind(&mut v["item"], &self.base, true, &mut (MAX_SOURCE as usize))?;
        v["known"] = json!(self.base.keys().collect::<Vec<_>>());
        v["version"] = 1.into();
        let mut ext = self.extension.clone();
        ext["workspace"] = v;
        source::patch(original, Some(&ext))
    }
}
impl Document {
    /// Only offer targets that can be dispatched and bound unambiguously.
    pub fn targets(&self) -> impl Iterator<Item = &str> {
        self.contract.iter().flat_map(|c| {
            c.base
                .iter()
                .filter(|(_, r)| r["request"].get("x-blocked").is_none())
                .map(|(key, _)| key.as_str())
        })
    }
    pub(super) fn reassign(&self, raw: &str, key: &str) -> Result<String> {
        let c = self.contract.as_ref().ok_or("Expected contract")?;
        let mut row = c
            .base
            .get(key)
            .filter(|r| r["request"].get("x-blocked").is_none())
            .ok_or("Missing target")?
            .clone();
        let old: V = serde_json::from_str(raw).map_err(|e| e.to_string())?;
        let original = old.get("x-orphan").ok_or("Select an unbound operation")?;
        if original["name"].is_string() {
            row["name"] = original["name"].clone()
        }
        for (k, v) in original["request"].as_object().ok_or("Invalid overrides")? {
            if matches!(k.as_str(), "header" | "body" | "auth") {
                row["request"][k] = v.clone()
            }
        }
        Ok(row.to_string())
    }
    pub fn is_openapi(&self) -> bool {
        self.contract.is_some()
    }
    pub fn diagnostics(&self) -> &str {
        self.contract.as_ref().map_or("", |c| &c.warning)
    }
    /// Create a new clean file. Never replace the source or a prior export.
    pub fn clean_openapi(&self, path: &Path) -> Result<()> {
        if !self.is_openapi() {
            return Err("Expected OpenAPI".into());
        }
        let clean = source::patch(self.disk(), None)?;
        let mut file = tempfile::NamedTempFile::new_in(path.parent().ok_or("Missing parent")?)
            .map_err(|e| e.to_string())?;
        file.write_all(clean.as_bytes())
            .map_err(|e| e.to_string())?;
        file.persist_noclobber(path).map_err(|e| e.to_string())?;
        Ok(())
    }
}
