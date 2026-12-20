//! Source-preserving Postman v2.1 adapter. All parsing and writes run off the UI thread.
mod json;
pub mod structure;
use crate::request::{Draft, Header};
use json::Node;
use std::{
    collections::BTreeMap,
    fs,
    io::{Read, Write},
    ops::Range,
    path::{Path, PathBuf},
};

type Span = Range<usize>;
/// Request indices remain stable across scalar edits.
pub enum Item {
    Folder(String, Vec<Item>),
    Request(usize),
}
pub struct Entry {
    id: Option<String>,
    pub name: String,
    pub draft: Draft,
    pub blocked: Option<String>,
    pub scripts: bool,
    method: Option<Span>,
    url: Option<Span>,
    headers: Vec<(Span, Span)>,
}
impl Entry {
    pub fn editable_url(&self) -> bool {
        self.url.is_some()
    }
    pub fn editable_method(&self) -> bool {
        self.method.is_some()
    }
}
#[cfg(feature = "review")]
static LIVE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
#[cfg(feature = "review")]
struct Lifetime;
#[cfg(feature = "review")]
impl Drop for Lifetime {
    fn drop(&mut self) {
        LIVE.fetch_sub(1, std::sync::atomic::Ordering::Relaxed);
    }
}
/// Number of parsed revisions still alive, including worker snapshots.
#[cfg(feature = "review")]
pub fn live_documents() -> usize {
    LIVE.load(std::sync::atomic::Ordering::Relaxed)
}

pub struct Document {
    #[cfg(feature = "review")]
    _lifetime: Lifetime,
    pub path: PathBuf,
    pub name: String,
    pub tree: Vec<Item>,
    pub entries: Vec<Entry>,
    source: String,
}
/// Only requests touched by the editor need a separate working copy.
pub type Edits = BTreeMap<usize, Draft>;

#[derive(Clone, Copy, Default)]
struct Policy {
    auth: bool,
    scripts: bool,
    options: bool,
}
impl Policy {
    fn inherit(mut self, node: &Node) -> Self {
        if let Some(auth) = node.get("auth").filter(|a| !a.null()) {
            self.auth = auth.string("type").as_deref() != Some("noauth");
        }
        self.scripts |= node
            .get("event")
            .is_some_and(|e| e.items.iter().any(Node::enabled));
        self.options |= node
            .get("protocolProfileBehavior")
            .is_some_and(|v| !v.fields.is_empty());
        self
    }
}

fn joined(node: &Node, separator: &str) -> Option<String> {
    if node.array() {
        Some(
            node.items
                .iter()
                .map(Node::text)
                .collect::<Option<Vec<_>>>()?
                .join(separator),
        )
    } else {
        node.text()
    }
}
fn components(url: &Node) -> Option<String> {
    if url.get("variable").is_some_and(|v| !v.items.is_empty()) || url.get("hash").is_some() {
        return None;
    }
    let mut s = format!(
        "{}://{}",
        url.string("protocol")?,
        joined(url.get("host")?, ".")?
    );
    if let Some(port) = url.string("port") {
        s.push(':');
        s.push_str(&port);
    }
    if let Some(path) = url.get("path") {
        s.push('/');
        s.push_str(&joined(path, "/")?)
    }
    if let Some(query) = url.get("query") {
        if !query.array() {
            return None;
        }
        let mut sep = '?';
        for part in query.items.iter().filter(|v| v.enabled()) {
            s.push(sep);
            sep = '&';
            s.push_str(&part.string("key")?);
            if let Some(v) = part.string("value") {
                s.push('=');
                s.push_str(&v);
            }
        }
    }
    Some(s)
}

fn entry(name: String, req: &Node, policy: Policy) -> Entry {
    let policy = policy.inherit(req);
    let mut blocked = if policy.auth {
        Some("Unsupported Postman authentication")
    } else if policy.options {
        Some("Unsupported protocol options")
    } else if req.get("body").is_some_and(|b| !b.null() && b.enabled()) {
        Some("Request bodies are unsupported in M1")
    } else {
        None
    };
    let mut draft = Draft::default();
    let mut method = None;
    if let Some(value) = req.string("method") {
        draft.method = value;
        method = req.get("method").map(|v| v.span.clone());
    } else if req.text().is_none() {
        blocked = Some("Missing request method")
    }
    let mut url = None;
    let target = req.get("url").unwrap_or(req);
    if let Some(value) = target.text() {
        draft.url = value;
        url = Some(target.span.clone())
    } else {
        let assembled = components(target);
        draft.url = target
            .string("raw")
            .or_else(|| assembled.clone())
            .unwrap_or_default();
        if assembled.as_ref() != Some(&draft.url) && target.fields.keys().any(|k| k != "raw") {
            blocked = Some(
                "Inconsistent or unsupported structured URL. Review raw and component fields before sending",
            );
        }
    }
    let mut headers = vec![];
    if let Some(rows) = req.get("header") {
        if !rows.array() {
            blocked = Some("Unsupported header format")
        }
        for h in &rows.items {
            if let (Some(k), Some(v)) = (h.get("key"), h.get("value"))
                && let (Some(key), Some(value)) = (k.text(), v.text())
            {
                draft.headers.push(Header {
                    key,
                    value,
                    disabled: !h.enabled(),
                });
                headers.push((k.span.clone(), v.span.clone()));
            } else {
                blocked = Some("Unsupported header row")
            }
        }
    }
    Entry {
        id: None,
        name,
        draft,
        blocked: blocked.map(String::from),
        scripts: policy.scripts,
        method,
        url,
        headers,
    }
}

fn walk(node: &Node, policy: Policy, entries: &mut Vec<Entry>) -> Result<Vec<Item>, String> {
    let items = node
        .get("item")
        .filter(|v| v.array())
        .ok_or("Missing Postman item array")?;
    let policy = policy.inherit(node);
    let mut tree = vec![];
    for child in &items.items {
        let name = child.string("name").unwrap_or_else(|| "Untitled".into());
        if let Some(req) = child.get("request") {
            tree.push(Item::Request(entries.len()));
            let mut value = entry(name, req, policy.inherit(child));
            value.id = child.string("id");
            entries.push(value);
        } else {
            tree.push(Item::Folder(name, walk(child, policy, entries)?))
        }
    }
    Ok(tree)
}

const MAX_SOURCE: u64 = 32 * 1024 * 1024;
fn read(path: &Path) -> Result<String, String> {
    let meta = fs::symlink_metadata(path).map_err(|e| e.to_string())?;
    if !meta.is_file() {
        return Err("Select a regular file, symlinks are unsupported".into());
    }
    let mut source = String::new();
    fs::File::open(path)
        .and_then(|f| f.take(MAX_SOURCE + 1).read_to_string(&mut source))
        .map_err(|e| e.to_string())?;
    if source.len() as u64 > MAX_SOURCE {
        return Err("Collection exceeds M1 limit of 32 MiB".into());
    }
    Ok(source)
}

impl Document {
    pub fn open(path: &Path) -> Result<Self, String> {
        Self::parse(path, read(path)?)
    }
    fn parse(path: &Path, source: String) -> Result<Self, String> {
        let root = Node::parse(&source)?;
        let info = root
            .get("info")
            .ok_or("Expected Postman Collection v2.1 JSON")?;
        if !info.string("schema").is_some_and(|s| {
            s.ends_with("/collection/v2.1.0/collection.json")
                || s.ends_with("/collection/json/v2.1.0/draft-07/collection.json")
        }) {
            return Err("Unsupported schema. Open Postman Collection v2.1 JSON".into());
        }
        let name = info.string("name").unwrap_or_else(|| {
            path.file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .into()
        });
        let mut entries = vec![];
        let tree = walk(&root, Policy::default(), &mut entries)?;
        Ok(Self {
            #[cfg(feature = "review")]
            _lifetime: {
                LIVE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                Lifetime
            },
            path: path.to_owned(),
            name,
            tree,
            entries,
            source,
        })
    }

    fn patched(&self, edits: &Edits) -> Result<Option<Self>, String> {
        let mut patches = vec![];
        let mut change = |span: Option<&Span>, old: &str, new: &str| -> Result<(), String> {
            if old != new {
                patches.push((
                    span.ok_or("Field is read-only")?.clone(),
                    serde_json::to_string(new).map_err(|e| e.to_string())?,
                ));
            }
            Ok(())
        };
        for (&id, draft) in edits {
            let e = self.entries.get(id).ok_or("Invalid request index")?;
            change(e.method.as_ref(), &e.draft.method, &draft.method)?;
            change(e.url.as_ref(), &e.draft.url, &draft.url)?;
            if draft.headers.len() != e.headers.len() {
                return Err("Header insertion or removal is unsupported".into());
            }
            for ((k, v), (old, new)) in e
                .headers
                .iter()
                .zip(e.draft.headers.iter().zip(&draft.headers))
            {
                if old.disabled != new.disabled {
                    return Err("Header state is read-only".into());
                }
                change(Some(k), &old.key, &new.key)?;
                change(Some(v), &old.value, &new.value)?;
            }
        }
        if patches.is_empty() {
            return Ok(None);
        }
        patches.sort_by_key(|(span, _)| span.start);
        let mut output = String::with_capacity(self.source.len());
        let mut pos = 0;
        for (span, value) in patches {
            output.push_str(&self.source[pos..span.start]);
            output.push_str(&value);
            pos = span.end;
        }
        output.push_str(&self.source[pos..]);
        if output.len() as u64 > MAX_SOURCE {
            return Err("Collection exceeds 32 MiB".into());
        }
        Self::parse(&self.path, output).map(Some)
    }

    /// Return the refreshed index only after replacement. A clean save never touches disk.
    pub fn save(&self, edits: &Edits) -> Result<Option<Self>, String> {
        if edits
            .iter()
            .all(|(&id, d)| self.entries.get(id).is_some_and(|e| e.draft == *d))
        {
            return Ok(None);
        }
        let check = || -> Result<_, String> {
            if read(&self.path)? != self.source {
                return Err("File changed on disk. Original protected".into());
            }
            let permissions = fs::metadata(&self.path)
                .map_err(|e| e.to_string())?
                .permissions();
            if permissions.readonly() {
                return Err("File is read-only".into());
            }
            fs::OpenOptions::new()
                .write(true)
                .open(&self.path)
                .map_err(|e| e.to_string())?;
            Ok(permissions)
        };
        let perms = check()?;
        let Some(next) = self.patched(edits)? else {
            return Ok(None);
        };
        let mut temp = tempfile::NamedTempFile::new_in(self.path.parent().ok_or("Missing parent")?)
            .map_err(|e| e.to_string())?;
        temp.write_all(next.source.as_bytes())
            .and_then(|_| temp.flush())
            .and_then(|_| temp.as_file().set_permissions(perms))
            .and_then(|_| temp.as_file().sync_all())
            .map_err(|e| e.to_string())?;
        check()?;
        temp.persist(&self.path).map_err(|e| e.to_string())?;
        Ok(Some(next))
    }
}
