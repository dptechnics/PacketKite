//! Source-preserving Postman v2.1 adapter. All parsing and writes run off the UI thread.
mod json;
mod mixed;
mod openapi;
pub mod profile;
pub mod structure;
mod url;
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
    pub choices: Option<Box<openapi::choices::Choices>>,
    pub orphan: bool,
    pub documentation: Option<String>,
    pub required_body: bool,
    id: Option<String>,
    /// Fingerprint of the complete item for conservative offline tab matching.
    pub folder: Vec<usize>,
    pub fingerprint: [u8; 32],
    pub name: String,
    pub draft: Draft,
    pub blocked: Option<String>,
    pub scripts: bool,
    method: Option<Span>,
    url: Option<Span>,
    request: Span,
    header: Option<Span>,
    pub inconsistent: bool,
    pub assembled: Option<String>,
    pub header_editable: bool,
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
    pub layouts: BTreeMap<String, Vec<crate::ws::layout::Field>>,
    pub profile: profile::Profile,
    contract: Option<openapi::Contract>,
    original: Option<String>,
    source: String,
}
/// Only requests touched by the editor need a separate working copy.
#[derive(Clone, Default)]
pub struct Edits {
    pub profile: Option<Box<profile::Profile>>,
    pub requests: BTreeMap<usize, Draft>,
}
impl Edits {
    pub fn new() -> Self {
        Self::default()
    }
}
impl<const N: usize> From<[(usize, Draft); N]> for Edits {
    fn from(v: [(usize, Draft); N]) -> Self {
        Self {
            requests: v.into(),
            profile: None,
        }
    }
}
impl std::ops::Deref for Edits {
    type Target = BTreeMap<usize, Draft>;
    fn deref(&self) -> &Self::Target {
        &self.requests
    }
}
impl std::ops::DerefMut for Edits {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.requests
    }
}

#[derive(Clone, Copy, Default)]
struct Policy {
    scripts: bool,
    options: bool,
    bypass: bool,
    redirects: bool,
}
impl Policy {
    fn inherit(mut self, node: &Node) -> Self {
        self.scripts |= node
            .get("event")
            .is_some_and(|e| e.items.iter().any(Node::enabled));
        if let Some(p) = node.get("protocolProfileBehavior") {
            for (key, value) in [
                ("disableCookies", &mut self.bypass),
                ("followRedirects", &mut self.redirects),
            ] {
                if let Some(n) = p.get(key) {
                    match n.raw {
                        "true" => *value = true,
                        "false" => *value = false,
                        _ => self.options = true,
                    }
                }
            }
        }
        self.options |= node.get("protocolProfileBehavior").is_some_and(|v| {
            v.fields
                .keys()
                .any(|k| k != "disableCookies" && k != "followRedirects")
        });
        self
    }
}

fn joined(node: &Node, separator: &str) -> Option<String> {
    if node.array() {
        Some(
            node.items
                .iter()
                .map(|n| n.text().or_else(|| n.string("value")))
                .collect::<Option<Vec<_>>>()?
                .join(separator),
        )
    } else {
        node.text()
    }
}
fn components(url: &Node) -> Option<String> {
    let mut d = Draft::default();
    if let Some(s) = url.string("protocol").filter(|s| !s.is_empty()) {
        d.url.push_str(&format!("{s}://"))
    }
    d.url.push_str(&joined(url.get("host")?, ".")?);
    if let Some(port) = url.string("port").filter(|p| !p.is_empty()) {
        d.url.push(':');
        d.url.push_str(&port)
    }
    if let Some(path) = url
        .get("path")
        .filter(|p| !p.array() || !p.items.is_empty())
    {
        d.url.push('/');
        d.url.push_str(&joined(path, "/")?)
    }
    if let Some(query) = url.get("query") {
        if !query.array() {
            return None;
        }
        d.params = url::rows(query);
        d.rebuild_url();
    }
    if let Some(hash) = url.string("hash").filter(|s| !s.is_empty()) {
        d.url.push('#');
        d.url.push_str(&hash)
    }
    Some(d.url)
}

fn entry(name: String, req: &Node, policy: Policy) -> Entry {
    let policy = policy.inherit(req);
    let mut blocked = if policy.options {
        Some("Unsupported protocol options")
    } else {
        None
    };
    let mut draft = Draft {
        body: req.get("body").filter(|b| !b.null()).map(|b| {
            let mut body = crate::body::Body::source(b.raw);
            // The parsed index already knows this flag. Keep the payload lazy.
            body.disabled = b.get("disabled").is_some_and(|v| v.raw == "true");
            std::sync::Arc::new(body)
        }),
        encoded_params: std::sync::Arc::new(
            req.get("x-packetkite-encode")
                .map(|v| v.items.iter().filter_map(Node::text).collect())
                .unwrap_or_default(),
        ),
        tls: profile::read_tls(req),
        ..Default::default()
    };
    let auth = profile::Auth::read(req);
    if !auth.kind.is_empty() {
        draft.auth = Some(Box::new(auth))
    }
    draft.bypass = policy.bypass;
    draft.redirects = policy.redirects;
    let mut method = None;
    if let Some(value) = req.string("method") {
        draft.method = value;
        method = req.get("method").map(|v| v.span.clone());
    } else if req.text().is_none() {
        blocked = Some("Missing request method")
    }
    let target = req.get("url").unwrap_or(req);
    let url = (target.text().is_some() || req.get("url").is_some() && target.raw.starts_with('{'))
        .then(|| target.span.clone());
    let assembled = components(target);
    draft.url = target
        .text()
        .or_else(|| target.string("raw"))
        .or_else(|| assembled.clone())
        .unwrap_or_default();
    let inconsistent = target.get("raw").is_some()
        && target
            .fields
            .keys()
            .any(|k| matches!(k.as_str(), "host" | "path" | "protocol" | "query" | "port"))
        && assembled.as_ref() != Some(&draft.url);
    if let Some(query) = target.get("query") {
        draft.params = url::rows(query)
    } else {
        draft.parse_url()
    }
    let mut header_editable = req.raw.starts_with('{');
    let mut headers = vec![];
    if let Some(rows) = req.get("header") {
        if !rows.array() {
            header_editable = false;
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
                draft.header_meta.push(Some(h.raw.into()));
                headers.push((k.span.clone(), v.span.clone()));
            } else {
                header_editable = false;
                blocked = Some("Unsupported header row")
            }
        }
    }
    Entry {
        choices: openapi::choices::Choices::read(req),
        orphan: false,
        documentation: req.string("description"),
        required_body: req.get("x-required-body").is_some(),
        id: None,
        folder: vec![],
        fingerprint: [0; 32],
        name,
        draft,
        blocked: blocked.map(String::from),
        scripts: policy.scripts,
        request: req.span.clone(),
        header: req.get("header").map(|v| v.span.clone()),
        header_editable,
        inconsistent,
        assembled,
        method,
        url,
        headers,
    }
}

fn walk(
    at: &mut Vec<usize>,
    node: &Node,
    policy: Policy,
    entries: &mut Vec<Entry>,
) -> Result<Vec<Item>, String> {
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
            value.orphan = child.get("x-orphan").is_some();
            if let Some(error) = req.string("x-blocked") {
                value.blocked = Some(error)
            }
            if value.required_body
                && let Some(b) = value.draft.body.as_ref()
            {
                value.draft.body = Some(std::sync::Arc::new(b.open()?));
            }
            if mixed::socket(child) {
                let mut obj: serde_json::Value =
                    serde_json::from_str(req.raw).map_err(|e| e.to_string())?;
                obj["method"] = "WS".into();
                if obj.get("headers").is_none() {
                    obj["headers"] = serde_json::json!([])
                }
                let mut d: Draft = serde_json::from_value(obj)
                    .map_err(|e| format!("Invalid WebSocket definition: {e}"))?;
                d.socket = Some(Box::new(
                    serde_json::from_str(req.raw)
                        .map_err(|e| format!("Unsupported socket options: {e}"))?,
                ));
                d.method = if d.url.starts_with("wss:") {
                    "WSS"
                } else {
                    "WS"
                }
                .into();
                value.draft = d;
                value.blocked = None;
                value.inconsistent = false;
            }
            value.folder = at.clone();
            value.id = child.string("id");
            use aws_lc_rs::digest::{SHA256, digest};
            let hash = digest(&SHA256, child.raw.as_bytes());
            value.fingerprint.copy_from_slice(hash.as_ref());
            entries.push(value);
        } else {
            at.push(tree.len());
            tree.push(Item::Folder(name, walk(at, child, policy, entries)?));
            at.pop();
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
        let is_json = source
            .trim_start_matches('\u{feff}')
            .trim_start()
            .starts_with('{');
        let is_api = !is_json
            || ((source.contains("openapi") || source.contains("\\u"))
                && Node::parse(&source)?.get("openapi").is_some());
        let (contract, physical, source) = if is_api {
            let (contract, projected) = openapi::Contract::open(path, &source)?;
            (Some(contract), Some(source), projected)
        } else {
            (None, None, source)
        };
        let (source, original) = if source.contains("websockets")
            || source.contains("\\u")
            || source.contains("__packetkite_virtual_ws")
        {
            let projected = mixed::open(source.clone())?;
            let original = (projected != source).then_some(source);
            (projected, original)
        } else {
            (source, None)
        };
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
        let layouts = root
            .get("packetkite")
            .and_then(|v| v.get("layouts"))
            .map(|v| serde_json::from_str(v.raw))
            .transpose()
            .map_err(|e| e.to_string())?
            .unwrap_or_default();
        let mut entries = vec![];
        let profile = profile::Profile::read(&root, &name);
        let tree = walk(&mut vec![], &root, Policy::default(), &mut entries)?;
        Ok(Self {
            #[cfg(feature = "review")]
            _lifetime: {
                LIVE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                Lifetime
            },
            path: path.to_owned(),
            name,
            tree,
            profile,
            entries,
            layouts,
            source,
            original: physical.or(original),
            contract,
        })
    }

    fn disk(&self) -> &str {
        self.original.as_deref().unwrap_or(&self.source)
    }
    fn projected(path: &Path, text: String, owner: Option<&Self>) -> Result<Self, String> {
        let text = if text.contains("__packetkite_virtual_ws")
            || text.contains("websockets")
            || text.contains("\\u")
        {
            mixed::save(text)?
        } else {
            text
        };
        if text.len() > MAX_SOURCE as usize {
            return Err("Collection exceeds 32 MiB".into());
        }
        if let Some(doc) = owner
            && let Some(contract) = &doc.contract
        {
            let disk = contract.render(doc.disk(), &text)?;
            if disk.len() > MAX_SOURCE as usize {
                return Err("Contract exceeds 32 MiB".into());
            }
            let result = Self::parse(path, disk)?;
            if result.entries.len()
                != Node::parse(&text)?
                    .get("item")
                    .map(|a| a.items.iter().map(structure::count).sum::<usize>())
                    .unwrap_or_default()
                    + result
                        .entries
                        .iter()
                        .filter(|e| e.draft.socket.is_some())
                        .count()
            {
                return Err("Operation bindings changed. Reopen the contract.".into());
            }
            return Ok(result);
        }
        Self::parse(path, text)
    }
    fn patched(&self, edits: &Edits) -> Result<Option<Self>, String> {
        let mut patches = vec![];
        if let Some(p) = &edits.profile {
            p.patches(&self.source, &self.profile, &mut patches)?
        }
        for (&id, draft) in edits.iter() {
            let e = self.entries.get(id).ok_or("Invalid request index")?;
            if e.orphan && draft != &e.draft {
                return Err("Reassign this operation before editing".into());
            }
            if draft.socket.is_some() || e.draft.socket.is_some() {
                if draft != &e.draft {
                    let raw = &self.source[e.request.clone()];
                    patches.push((
                        e.request.clone(),
                        crate::ws::definition(draft, Some(raw))?.to_string(),
                    ))
                }
                continue;
            }
            if draft.body != e.draft.body
                || draft.tls != e.draft.tls
                || draft.auth != e.draft.auth
                || draft.bypass != e.draft.bypass
                || draft.redirects != e.draft.redirects
            {
                let raw = &self.source[e.request.clone()];
                if !raw.starts_with('{') {
                    return Err(
                        "Shorthand request cannot store authentication or request settings".into(),
                    );
                }
                let node = Node::parse(raw)?;
                let mut replace = |key: &str, val: String| {
                    let pos = e.request.start + 1;
                    if let Some(n) = node.get(key) {
                        patches.push((
                            e.request.start + n.span.start..e.request.start + n.span.end,
                            val,
                        ))
                    } else {
                        patches.push((pos..pos, format!("\"{key}\":{val},")))
                    }
                };
                if draft.body != e.draft.body {
                    replace(
                        "body",
                        serde_json::to_string(&draft.body).map_err(|e| e.to_string())?,
                    );
                }
                if draft.tls != e.draft.tls {
                    let ext = node.get("packetkite");
                    if ext.is_some_and(|n| n.get("version").is_none_or(|v| v.raw != "1")) {
                        return Err("Unsupported request extension version".into());
                    }
                    replace(
                        "packetkite",
                        url::fields(
                            ext.map_or("{}", |n| n.raw),
                            vec![
                                ("version", "1".into()),
                                ("tls", profile::tls_value(draft.tls.as_deref())?),
                            ],
                        )?,
                    );
                }
                if draft.auth != e.draft.auth {
                    replace(
                        "auth",
                        draft
                            .auth
                            .as_deref()
                            .unwrap_or(&Default::default())
                            .render(node.get("auth"))?,
                    )
                }
                if draft.bypass != e.draft.bypass || draft.redirects != e.draft.redirects {
                    let mut changes = vec![];
                    if draft.bypass != e.draft.bypass {
                        changes.push(("disableCookies", draft.bypass.to_string()))
                    }
                    if draft.redirects != e.draft.redirects {
                        changes.push(("followRedirects", draft.redirects.to_string()))
                    }
                    replace(
                        "protocolProfileBehavior",
                        url::fields(
                            node.get("protocolProfileBehavior").map_or("{}", |n| n.raw),
                            changes,
                        )?,
                    )
                }
            }
            if e.draft.method != draft.method {
                patches.push((
                    e.method.clone().ok_or("Method is read-only")?,
                    serde_json::Value::String(draft.method.clone()).to_string(),
                ));
            }
            if draft.reconcile || draft.url != e.draft.url || draft.params != e.draft.params {
                if e.inconsistent && !draft.reconcile {
                    return Err("Choose raw URL or components before saving URL changes".into());
                }
                let span = e.url.clone().ok_or("URL is read-only")?;
                let mut synced = draft.clone();
                if draft.params == e.draft.params && draft.url != e.draft.url {
                    synced.parse_url()
                }
                let value = url::render(&self.source[span.clone()], &synced)?;
                if self.source[span.clone()].starts_with('"')
                    && e.request == span
                    && value.starts_with('{')
                {
                    return Err("A shorthand request cannot retain parameter metadata".into());
                }
                patches.push((span, value));
            }
            if draft.headers == e.draft.headers {
                continue;
            }
            if !e.header_editable {
                return Err("Unsupported headers are read-only".into());
            }
            if draft.headers.len() != e.headers.len()
                || draft.header_meta != e.draft.header_meta
                || draft
                    .headers
                    .iter()
                    .zip(&e.draft.headers)
                    .any(|(a, b)| a.disabled != b.disabled)
            {
                let value = url::headers(draft)?;
                if let Some(span) = e.header.clone() {
                    patches.push((span, value))
                } else {
                    let pos = e.request.start + 1;
                    patches.push((pos..pos, format!("\"header\":{value},")))
                }
            } else {
                for ((k, v), (old, new)) in e
                    .headers
                    .iter()
                    .zip(e.draft.headers.iter().zip(&draft.headers))
                {
                    for (span, a, b) in [(k, &old.key, &new.key), (v, &old.value, &new.value)] {
                        if a != b {
                            patches.push((
                                span.clone(),
                                serde_json::Value::String(b.clone()).to_string(),
                            ))
                        }
                    }
                }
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
        if self.original.is_none() && output.len() as u64 > MAX_SOURCE {
            return Err("Collection exceeds 32 MiB".into());
        }
        Self::projected(&self.path, output, Some(self)).map(Some)
    }

    /// Extract only embedded bodies. Ordinary entries retain their original bytes.
    pub fn export_postman(&self, edits: &Edits, dir: &std::path::Path) -> Result<(), String> {
        use std::io::Write;
        if dir.read_dir().map_err(|e| e.to_string())?.next().is_some() {
            return Err("Choose an empty folder".into());
        }
        let snapshot = self.patched(edits)?;
        let doc = snapshot.as_ref().unwrap_or(self);
        let mut output = String::new();
        let mut last = 0;
        let mut staged = vec![];
        let mut stage = |name: String, bytes: &[u8]| -> Result<(), String> {
            let mut f = tempfile::NamedTempFile::new_in(dir).map_err(|e| e.to_string())?;
            f.write_all(bytes).map_err(|e| e.to_string())?;
            staged.push((f, dir.join(name)));
            Ok(())
        };
        for (i, e) in doc.entries.iter().enumerate() {
            let Some(template) = &e.draft.body else {
                continue;
            };
            let b = template.open()?;
            if !matches!(b.mode, crate::body::Mode::Hex | crate::body::Mode::Cbor) {
                continue;
            }
            let raw = &doc.source[e.request.clone()];
            let node = Node::parse(raw)?;
            let span = node
                .get("body")
                .ok_or("Missing embedded body")?
                .span
                .clone();
            let name = format!("payload-{:04}.bin", i + 1);
            stage(name.clone(), &b.bytes)?;
            let mut value = b.value()?;
            if let Some(options) = value["options"].as_object_mut() {
                options.remove("packetkite");
            }
            value["file"]["src"] = name.into();
            output.push_str(&doc.source[last..e.request.start + span.start]);
            output.push_str(&value.to_string());
            last = e.request.start + span.end;
        }
        output.push_str(&doc.source[last..]);
        if doc.entries.iter().any(|e| e.draft.socket.is_some()) {
            output = mixed::export(output)?;
            let names = doc
                .entries
                .iter()
                .filter(|e| e.draft.socket.is_some())
                .map(|e| e.name.as_str())
                .collect::<Vec<_>>();
            stage(
                "excluded-websockets.json".into(),
                serde_json::to_string(&names)
                    .map_err(|e| e.to_string())?
                    .as_bytes(),
            )?;
        }
        if doc.is_openapi() {
            output = openapi::choices::export(&output)?;
        }
        stage("collection.json".into(), output.as_bytes())?;
        for (f, path) in staged {
            f.persist_noclobber(path).map_err(|e| e.to_string())?;
        }
        Ok(())
    }
    /// Return the refreshed index only after replacement. A clean save never touches disk.
    pub fn save(&self, edits: &Edits) -> Result<Option<Self>, String> {
        self.save_with(edits, |file, bytes| file.write_all(bytes))
    }
    fn save_with(
        &self,
        edits: &Edits,
        write: impl FnOnce(&mut tempfile::NamedTempFile, &[u8]) -> std::io::Result<()>,
    ) -> Result<Option<Self>, String> {
        if edits.profile.as_deref().is_none_or(|p| p == &self.profile)
            && edits
                .iter()
                .all(|(&id, d)| self.entries.get(id).is_some_and(|e| e.draft == *d))
        {
            return Ok(None);
        }
        let check = || -> Result<_, String> {
            if read(&self.path)? != self.disk() {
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
        write(&mut temp, next.disk().as_bytes())
            .and_then(|_| temp.flush())
            .and_then(|_| temp.as_file().set_permissions(perms))
            .and_then(|_| temp.as_file().sync_all())
            .map_err(|e| e.to_string())?;
        check()?;
        temp.persist(&self.path).map_err(|e| e.to_string())?;
        Ok(Some(next))
    }
}

#[cfg(test)]
mod persistence_limits {
    use super::*;
    #[test]
    fn size_and_failed_write() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("test.json");
        let original = include_str!("../../fixtures/postman/mixed.json");
        std::fs::write(&path, original).unwrap();
        let doc = Document::open(&path).unwrap();
        let mut d = doc.entries[0].draft.clone();
        d.url = "https://example.invalid/edited".into();
        let edits = Edits::from([(0, d)]);
        for kind in [
            std::io::ErrorKind::StorageFull,
            std::io::ErrorKind::PermissionDenied,
            std::io::ErrorKind::Interrupted,
        ] {
            assert!(
                doc.save_with(&edits, |f, b| {
                    f.write_all(&b[..64])?;
                    Err(kind.into())
                })
                .is_err()
            );
            assert_eq!(std::fs::read_to_string(&path).unwrap(), original);
            assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
        }
        let saved = doc.save(&edits).unwrap().unwrap();
        let base = saved.disk().len();
        for size in [
            MAX_SOURCE as usize - 1,
            MAX_SOURCE as usize,
            MAX_SOURCE as usize + 1,
            50 << 20,
        ] {
            let mut text = saved.disk().to_owned();
            text.push_str(&" ".repeat(size - base));
            std::fs::write(&path, &text).unwrap();
            assert_eq!(Document::open(&path).is_ok(), size <= MAX_SOURCE as usize);
            if size == MAX_SOURCE as usize {
                let big = Document::open(&path).unwrap();
                let mut draft = big.entries[0].draft.clone();
                draft.url.push_str("/over");
                assert!(big.save(&Edits::from([(0, draft)])).is_err());
                assert_eq!(std::fs::read_to_string(&path).unwrap(), text);
            }
        }
    }
}
