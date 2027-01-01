//! Project socket entries into the ordinary address space only while editing.
//! Virtual rows are never written to a collection or sent as HTTP requests.
use super::*;
use serde_json::{Value, json};
const TAG: &str = "__packetkite_virtual_ws";
type Patch = (std::ops::Range<usize>, String);
pub(super) fn row(name: &str, request: Value) -> String {
    json!({TAG:true,"name":name,"request":request}).to_string()
}
pub(super) fn socket(child: &Node) -> bool {
    child.get(TAG).is_some()
}
enum Mode {
    Open,
    Save,
    Export,
}
#[derive(Default)]
struct Library {
    values: BTreeMap<String, Value>,
    remaining: usize,
}
impl Library {
    fn expand(&mut self, raw: &str) -> Result<Value, String> {
        let mut v: Value = serde_json::from_str(raw).map_err(|e| e.to_string())?;
        if let Some(key) = v.get("layoutRef") {
            let name = key.as_str().ok_or("Invalid layout reference")?;
            let layout = self
                .values
                .get(name)
                .ok_or_else(|| format!("Unknown binary layout {name}"))?;
            if v.get("layout").is_some() {
                return Err("Specify a layout or a reference".into());
            }
            self.remaining = self
                .remaining
                .checked_sub(layout.to_string().len())
                .ok_or("Expanded binary layouts exceed 32 MiB")?;
            v["layout"] = layout.clone();
        }
        Ok(v)
    }
    fn collect(&mut self, v: &mut Value) -> Result<(), String> {
        if let Some(key) = v.get("layoutRef") {
            let name = key
                .as_str()
                .filter(|v| !v.trim().is_empty() && v.len() <= 256)
                .ok_or("Invalid layout name")?
                .to_owned();
            let layout = v
                .as_object_mut()
                .and_then(|o| o.remove("layout"))
                .ok_or("Missing layout definition")?;
            if let Some(other) = self.values.get(&name) {
                if other != &layout {
                    let decode = |v: &Value| {
                        serde_json::from_value::<Vec<crate::ws::layout::Field>>(v.clone())
                            .map_err(|e| e.to_string())
                    };
                    if decode(other)? != decode(&layout)? {
                        return Err(format!(
                            "Layout {name} already exists. Detach and use a new name."
                        ));
                    }
                }
            } else {
                self.values.insert(name, layout);
            }
        }
        Ok(())
    }
}
fn visit(n: &Node, mode: &Mode, patch: &mut Vec<Patch>, lib: &mut Library) -> Result<(), String> {
    let a = n
        .get("item")
        .filter(|a| a.array())
        .ok_or("Missing item array")?;
    let ext = n.get("packetkite");
    let list = ext.and_then(|e| e.get("websockets"));
    let mut sockets = vec![];
    let mut regular = vec![];
    for (i, c) in a.items.iter().enumerate() {
        if socket(c) {
            if matches!(mode, Mode::Open) {
                return Err("Reserved virtual item key".into());
            }
            let mut v: Value = serde_json::from_str(c.get("request").ok_or("Invalid socket")?.raw)
                .map_err(|e| e.to_string())?;
            if !v.is_object() {
                return Err("Invalid socket definition".into());
            }
            lib.collect(&mut v)?;
            v["position"] = i.into();
            v["name"] = c.string("name").ok_or("Missing connection name")?.into();
            sockets.push(v);
        } else {
            regular.push(c);
            if c.get("request").is_none() {
                visit(c, mode, patch, lib)?
            }
        }
    }
    if sockets.is_empty() && list.is_none() {
        return Ok(());
    }
    if ext.is_some_and(|e| e.get("version").is_none_or(|v| v.raw != "1"))
        || list.is_some_and(|l| !l.array())
    {
        return Err("Unsupported WebSocket extension".into());
    }
    if matches!(mode, Mode::Open) {
        let mut rows = std::collections::BTreeMap::new();
        if let Some(l) = list {
            for item in &l.items {
                let pos = item
                    .get("position")
                    .and_then(|v| v.raw.parse::<usize>().ok())
                    .ok_or("Invalid connection position")?;
                let name = item.string("name").ok_or("Missing connection name")?;
                if pos >= l.items.len() + regular.len()
                    || rows
                        .insert(pos, row(&name, lib.expand(item.raw)?))
                        .is_some()
                {
                    return Err("Duplicate or invalid connection position".into());
                }
            }
        }
        let count = rows.len() + regular.len();
        let mut next = regular.iter();
        let mut pending = Vec::new();
        for i in 0..count {
            if let Some(row) = rows.remove(&i) {
                pending.push(row)
            } else if let Some(c) = next.next()
                && !pending.is_empty()
            {
                patch.push((
                    c.span.start..c.span.start,
                    format!("{},", pending.join(",")),
                ));
                pending.clear()
            }
        }
        if !pending.is_empty() {
            let end = regular.last().map_or(a.span.start + 1, |v| v.span.end);
            patch.push((
                end..end,
                format!(
                    "{}{}",
                    if regular.is_empty() { "" } else { "," },
                    pending.join(",")
                ),
            ))
        }
        return Ok(());
    }
    // Remove runs of virtual rows without replacing any real item.
    let mut i = 0;
    while i < a.items.len() {
        if !socket(&a.items[i]) {
            i += 1;
            continue;
        }
        let start = i;
        while i < a.items.len() && socket(&a.items[i]) {
            i += 1
        }
        let mut range = a.items[start].span.start..a.items[i - 1].span.end;
        if i < a.items.len() {
            range.end = a.items[i].span.start
        } else if start > 0 {
            range.start = a.items[start - 1].span.end
        }
        patch.push((range, String::new()));
    }
    if matches!(mode, Mode::Export) {
        if let Some(e) = ext {
            let mut value: Value = serde_json::from_str(e.raw).map_err(|e| e.to_string())?;
            if let Some(o) = value.as_object_mut() {
                o.remove("websockets");
            }
            patch.push((e.span.clone(), value.to_string()));
        }
    } else if let Some(l) = list {
        let old: Value = serde_json::from_str(l.raw).map_err(|e| e.to_string())?;
        if old != Value::Array(sockets.clone()) {
            patch.push((l.span.clone(), Value::Array(sockets).to_string()))
        }
    } else if let Some(e) = ext {
        let pos = e.span.start + 1;
        patch.push((
            pos..pos,
            format!("\"websockets\":{},", Value::Array(sockets)),
        ))
    } else {
        let pos = n.span.start + 1;
        patch.push((
            pos..pos,
            format!(
                "\"packetkite\":{},",
                json!({"version":1,"websockets":sockets})
            ),
        ))
    }
    Ok(())
}
fn transform(mut text: String, mode: Mode) -> Result<String, String> {
    let mut patches = vec![];
    let root = Node::parse(&text)?;
    let old = root.get("packetkite").and_then(|n| n.get("layouts"));
    let mut lib = Library {
        remaining: MAX_SOURCE as usize,
        ..Default::default()
    };
    if let Some(v) = old {
        lib.values = serde_json::from_str(v.raw).map_err(|e| e.to_string())?;
    }
    let count = lib.values.len();
    visit(&root, &mode, &mut patches, &mut lib)?;
    drop(root);
    patches.sort_by_key(|p| p.0.start);
    for (span, value) in patches.into_iter().rev() {
        text.replace_range(span, &value)
    }
    if matches!(mode, Mode::Export) || lib.values.len() != count {
        let root = Node::parse(&text)?;
        if let Some(ext) = root.get("packetkite") {
            let replaced = if matches!(mode, Mode::Export) {
                let mut value: Value = serde_json::from_str(ext.raw).map_err(|e| e.to_string())?;
                if let Some(obj) = value.as_object_mut() {
                    obj.remove("layouts");
                }
                value.to_string()
            } else {
                url::fields(ext.raw, vec![("layouts", json!(lib.values).to_string())])?
            };
            text.replace_range(ext.span.clone(), &replaced);
        } else if !lib.values.is_empty() && matches!(mode, Mode::Save) {
            let replaced = url::fields(
                root.raw,
                vec![(
                    "packetkite",
                    json!({"version":1,"layouts":lib.values}).to_string(),
                )],
            )?;
            text.replace_range(root.span.clone(), &replaced);
        }
    }
    Ok(text)
}
pub(super) fn open(text: String) -> Result<String, String> {
    transform(text, Mode::Open)
}
pub(super) fn save(text: String) -> Result<String, String> {
    transform(text, Mode::Save)
}
pub(super) fn export(text: String) -> Result<String, String> {
    transform(text, Mode::Export)
}
