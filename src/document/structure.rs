//! Worker-only structural edits. Item addresses are relative to one immutable tree revision.
use super::*;
use std::sync::Arc;
type Result<T> = std::result::Result<T, String>;
/// Child ordinals starting at the collection root. Empty denotes the root.
pub type Address = Vec<usize>;
/// Insert appends a folder when its draft is absent. Transfer uses pre-drop positions.
#[derive(Clone, Debug)]
pub enum Change {
    Reassign(Address, String),
    Rename(Address, String),
    Insert(Address, String, Option<Draft>),
    Delete(Address),
    Transfer {
        from: Address,
        parent: Address,
        at: usize,
        copy: bool,
    },
}
/// A pinned revision and its unresolved draft overlay.
#[derive(Clone)]
pub struct Snapshot(pub Arc<Document>, pub Edits);
/// New request order. Each retained request refers to its old file and ordinal.
pub struct Revision {
    pub doc: Document,
    pub origins: Vec<Option<(PathBuf, usize)>>,
}
impl Snapshot {
    fn materialize(&self) -> Result<String> {
        Ok(self
            .0
            .patched(&self.1)?
            .map_or_else(|| self.0.source.clone(), |d| d.source))
    }
    fn order(&self) -> Vec<Option<(PathBuf, usize)>> {
        (0..self.0.entries.len())
            .map(|i| Some((self.0.path.clone(), i)))
            .collect()
    }
}
fn array<'a, 'b>(root: &'a Node<'b>, path: &[usize]) -> Result<&'a Node<'b>> {
    let mut node = root;
    for &i in path {
        if node.get("request").is_some() {
            return Err("Requests cannot be parents".into());
        }
        node = node
            .get("item")
            .and_then(|a| a.items.get(i))
            .ok_or("Stale tree position")?;
    }
    if node.get("request").is_some() {
        return Err("Requests cannot be parents".into());
    }
    node.get("item")
        .filter(|a| a.array())
        .ok_or_else(|| "Destination is not a folder".into())
}
fn object<'a, 'b>(root: &'a Node<'b>, path: &[usize]) -> Result<&'a Node<'b>> {
    let (&i, parent) = path.split_last().ok_or("Select an item")?;
    array(root, parent)?
        .items
        .get(i)
        .ok_or_else(|| "Missing item".into())
}
pub(super) fn count(node: &Node<'_>) -> usize {
    if node.get("request").is_some() {
        1
    } else {
        node.get("item")
            .map_or(0, |a| a.items.iter().map(count).sum())
    }
}
fn offset(root: &Node<'_>, path: &[usize]) -> Result<usize> {
    let mut n = 0;
    for (level, &i) in path.iter().enumerate() {
        let a = array(root, &path[..level])?;
        n += a
            .items
            .get(..i)
            .ok_or("Invalid position")?
            .iter()
            .map(count)
            .sum::<usize>();
    }
    Ok(n)
}
fn named(name: &str, draft: Option<&Draft>) -> Result<String> {
    if name.trim().is_empty() {
        return Err("Enter a name".into());
    }
    let Some(d) = draft else {
        return Ok(serde_json::json!({"name":name,"item":[]}).to_string());
    };
    if d.socket.is_some() {
        return Ok(mixed::row(name, crate::ws::definition(d, None)?));
    }
    let headers = d
        .headers
        .iter()
        .map(|h| serde_json::json!({"key":h.key,"value":h.value,"disabled":h.disabled}))
        .collect::<Vec<_>>();
    let url: serde_json::Value = serde_json::from_str(&url::render("", d)?).map_err(err)?;
    let mut item =
        serde_json::json!({"name":name,"request":{"method":d.method,"url":url,"header":headers}});
    if let Some(b) = &d.body {
        item["request"]["body"] = b.value()?;
    }
    if let Some(a) = &d.auth {
        item["request"]["auth"] = serde_json::from_str(&a.render(None)?).map_err(err)?
    }
    if let Some(tls) = &d.tls {
        item["request"]["packetkite"] = serde_json::json!({"version":1,"tls":tls});
    }
    if d.bypass || d.redirects {
        item["request"]["protocolProfileBehavior"] =
            serde_json::json!({"disableCookies":d.bypass,"followRedirects":d.redirects});
    }
    Ok(item.to_string())
}
fn insert(text: &mut String, parent: &[usize], index: usize, raw: &str) -> Result<usize> {
    let root = Node::parse(text)?;
    let a = array(&root, parent)?;
    let i = index.min(a.items.len());
    let mut path = parent.to_vec();
    path.push(i);
    let at = offset(&root, &path)?;
    let (pos, item) = if let Some(next) = a.items.get(i) {
        (next.span.start, format!("{raw},"))
    } else if let Some(last) = a.items.last() {
        (last.span.end, format!(",{raw}"))
    } else {
        // Removing the only item leaves its indentation and the closing line.
        // Reuse that space when filling the array again, including CRLF files.
        let start = a.span.start + 1;
        let gap = &text[start..a.span.end - 1];
        let pos = match gap.rsplit_once('\n') {
            Some((prefix, _)) if prefix.contains('\n') => {
                start + prefix.trim_end_matches('\r').len()
            }
            _ => start,
        };
        (pos, raw.to_owned())
    };
    if text.len() + item.len() > MAX_SOURCE as usize {
        return Err("Collection exceeds 32 MiB".into());
    }
    text.insert_str(pos, &item);
    Ok(at)
}
fn remove(text: &mut String, path: &[usize]) -> Result<()> {
    let root = Node::parse(text)?;
    let (&i, parent) = path.split_last().ok_or("Select an item")?;
    let a = array(&root, parent)?;
    let mut span = object(&root, path)?.span.clone();
    if let Some(next) = a.items.get(i + 1) {
        span.end = next.span.start
    } else if i > 0 {
        span.start = a.items[i - 1].span.end
    }
    text.replace_range(span, "");
    Ok(())
}
fn prepare(src: &Snapshot, dst: Option<&Snapshot>, op: &Change) -> Result<Vec<Revision>> {
    let mut text = src.materialize()?;
    let mut order = src.order();
    let mut result = vec![];
    match op {
        Change::Reassign(path, key) => {
            let root = Node::parse(&text)?;
            let node = object(&root, path)?;
            let replaced = src.0.reassign(node.raw, key)?;
            order[offset(&root, path)?] = None;
            text.replace_range(node.span.clone(), &replaced);
        }
        Change::Rename(path, name) => {
            if name.trim().is_empty() {
                return Err("Enter a name".into());
            }
            let root = Node::parse(&text)?;
            let node = if path.is_empty() {
                root.get("info").ok_or("Missing info")?
            } else {
                object(&root, path)?
            };
            let value = serde_json::Value::String(name.clone()).to_string();
            if let Some(old) = node.get("name") {
                text.replace_range(old.span.clone(), &value)
            } else {
                let pos = node.span.start + 1;
                text.insert_str(pos, &format!("\"name\":{value},"))
            }
        }
        Change::Insert(parent, name, draft) => {
            let at = insert(&mut text, parent, usize::MAX, &named(name, draft.as_ref())?)?;
            if draft.is_some() {
                order.insert(at, None)
            }
        }
        Change::Delete(path) => {
            let root = Node::parse(&text)?;
            let i = offset(&root, path)?;
            let n = count(object(&root, path)?);
            order.drain(i..i + n);
            remove(&mut text, path)?;
        }
        Change::Transfer {
            from,
            parent,
            at,
            copy,
        } => {
            let root = Node::parse(&text)?;
            let node = object(&root, from)?;
            let mut raw = text[node.span.clone()].to_owned();
            if dst.is_some() && src.0.is_openapi() {
                if !copy {
                    return Err("Copy operations out of the contract instead of moving them".into());
                }
                {
                    fn detach(v: &mut serde_json::Value) -> Result<()> {
                        if v.get("x-orphan").is_some() || v["request"].get("x-blocked").is_some() {
                            return Err("Reassign or resolve the operation before copying".into());
                        }
                        if v.get("x-operation").is_some()
                            && let Some(req) = v["request"].as_object_mut()
                        {
                            for key in ["x-servers", "x-route", "x-bodies", "x-security"] {
                                req.remove(key);
                            }
                            if let Some(examples) = req.remove("x-responses") {
                                v["response"] = examples
                            }
                        }
                        if let Some(o) = v.as_object_mut() {
                            o.remove("x-operation");
                            o.remove("x-id");
                        }
                        if let Some(rows) = v.get_mut("item").and_then(|v| v.as_array_mut()) {
                            for row in rows {
                                detach(row)?
                            }
                        }
                        Ok(())
                    }
                    let mut item = serde_json::from_str(&raw).map_err(err)?;
                    detach(&mut item)?;
                    raw = item.to_string();
                }
            }
            let start = offset(&root, from)?;
            let n = count(node);
            let mut to = parent.clone();
            let mut index = *at;
            if dst.is_none() {
                if parent.starts_with(from) {
                    return Err("A folder cannot contain itself".into());
                }
                let (&i, base) = from.split_last().ok_or("Select an item")?;
                if !copy && to.starts_with(base) {
                    if to == base && index > i {
                        index -= 1
                    } else if let Some(j) = to.get_mut(base.len())
                        && *j > i
                    {
                        *j -= 1
                    }
                }
            }
            let moved = if *copy {
                vec![None; n]
            } else {
                remove(&mut text, from)?;
                order.drain(start..start + n).collect()
            };
            if let Some(target) = dst {
                let mut other = target.materialize()?;
                let mut ids = target.order();
                let i = insert(&mut other, &to, index, &raw)?;
                ids.splice(i..i, moved);
                result.push(Revision {
                    doc: Document::projected(&target.0.path, other, Some(&target.0))?,
                    origins: ids,
                });
                if *copy {
                    return Ok(result);
                }
            } else {
                let i = insert(&mut text, &to, index, &raw)?;
                order.splice(i..i, moved);
            }
        }
    }
    result.push(Revision {
        doc: Document::projected(&src.0.path, text, Some(&src.0))?,
        origins: order,
    });
    Ok(result)
}

fn stage(path: &Path, text: &str) -> Result<tempfile::NamedTempFile> {
    let mut f =
        tempfile::NamedTempFile::new_in(path.parent().ok_or("Missing parent")?).map_err(err)?;
    if let Ok(meta) = fs::symlink_metadata(path) {
        if !meta.is_file() || meta.permissions().readonly() {
            return Err("Read-only or unsupported file".into());
        }
        fs::OpenOptions::new().write(true).open(path).map_err(err)?;
        f.as_file()
            .set_permissions(meta.permissions())
            .map_err(err)?;
    }
    f.write_all(text.as_bytes())
        .and_then(|_| f.as_file().sync_all())
        .map_err(err)?;
    verify(f.path(), text)?;
    Ok(f)
}
fn err(e: impl ToString) -> String {
    e.to_string()
}
fn verify(path: &Path, expected: &str) -> Result<()> {
    if read(path)? != expected {
        return Err(format!("File changed on disk · {}", path.display()));
    }
    Ok(())
}
fn replace(file: tempfile::NamedTempFile, path: &Path, expected: &str) -> Result<()> {
    verify(path, expected)?;
    file.persist(path).map_err(err)?;
    Ok(())
}
/// Call only after reserving the involved documents. Destination precedes source.
pub fn commit(src: &Snapshot, dst: Option<&Snapshot>, op: &Change) -> Result<Vec<Revision>> {
    run(src, dst, op, |_| Ok(()))
}
fn run(
    src: &Snapshot,
    dst: Option<&Snapshot>,
    op: &Change,
    mut hook: impl FnMut(&str) -> Result<()>,
) -> Result<Vec<Revision>> {
    if dst.is_some_and(|d| d.0.path == src.0.path) {
        return Err("Duplicate document reservation".into());
    }
    hook("prepare")?;
    for doc in std::iter::once(src).chain(dst) {
        verify(&doc.0.path, doc.0.disk())?;
    }
    if dst.is_some() && !matches!(op, Change::Transfer { .. }) {
        return Err("Unexpected second document".into());
    }
    let revisions = prepare(src, dst, op)?;
    for r in &revisions {
        if r.doc.entries.len() != r.origins.len() || r.doc.disk().len() > MAX_SOURCE as usize {
            return Err("Invalid resulting collection size or tree".into());
        }
    }
    let next = &revisions[0].doc;
    let old = &dst.unwrap_or(src).0;
    hook("stage destination")?;
    let first = stage(&next.path, next.disk())?;
    let second = if let Some(r) = revisions.get(1) {
        hook("stage source")?;
        Some(stage(&r.doc.path, r.doc.disk())?)
    } else {
        None
    };
    hook("replace destination")?;
    verify(&src.0.path, src.0.disk())?;
    replace(first, &next.path, old.disk())?;
    if let Some(file) = second {
        let original = &src.0;
        let new_source = &revisions[1].doc;
        let outcome = (|| {
            hook("replace source")?;
            verify(&next.path, next.disk())?;
            replace(file, &original.path, original.disk())
        })();
        if let Err(cause) = outcome {
            let rollback = (|| {
                verify(&original.path, original.disk())?;
                verify(&next.path, next.disk())?;
                let backup = stage(&old.path, old.disk())?;
                hook("rollback")?;
                verify(&original.path, original.disk())?;
                replace(backup, &old.path, next.disk())?;
                verify(&old.path, old.disk())?;
                verify(&original.path, original.disk())
            })();
            if let Err(e) = rollback {
                let state = |before: &Document, after: &Document| {
                    if verify(&before.path, before.disk()).is_ok() {
                        "original"
                    } else if verify(&before.path, after.disk()).is_ok() {
                        "updated"
                    } else {
                        "unknown or externally changed"
                    }
                };
                return Err(format!(
                    "Move incomplete · {} ({}) → {} ({}). {cause}. {e}",
                    original.path.display(),
                    state(original, new_source),
                    old.path.display(),
                    state(old, next)
                ));
            }
            return Err(format!("Move rolled back · {cause}"));
        }
    }
    Ok(revisions)
}

/// A validated replacement is retained so explicit overwrite can compare exact bytes again.
#[derive(Clone)]
pub enum Disk {
    Changed(Arc<Document>),
    Missing,
    Invalid(String),
}
/// Inspect the current source outside the UI thread, returning None for identical bytes.
pub fn inspect(doc: &Document) -> Option<Disk> {
    if matches!(fs::symlink_metadata(&doc.path),Err(e) if e.kind()==std::io::ErrorKind::NotFound) {
        return Some(Disk::Missing);
    }
    match read(&doc.path) {
        Ok(bytes) if bytes == doc.disk() => None,
        Ok(bytes) => Some(match Document::parse(&doc.path, bytes) {
            Ok(d) => Disk::Changed(Arc::new(d)),
            Err(e) => Disk::Invalid(e),
        }),
        Err(e) => Some(Disk::Invalid(e)),
    }
}
/// Associate only unique explicit IDs or unchanged unique folder trails with identical templates.
pub fn reload(old: &Document, new: &Document) -> Vec<Option<(PathBuf, usize)>> {
    fn keys(doc: &Document) -> Vec<Vec<String>> {
        fn visit(
            doc: &Document,
            items: &[Item],
            base: &mut Vec<String>,
            out: &mut Vec<Vec<String>>,
        ) {
            for item in items {
                match item {
                    Item::Folder(name, children) => {
                        base.push(name.clone());
                        visit(doc, children, base, out);
                        base.pop();
                    }
                    Item::Request(i) => {
                        let e = &doc.entries[*i];
                        let mut key = base.clone();
                        key.push(e.name.clone());
                        if let Some(id) = &e.id {
                            key = vec!["id".into(), id.clone()]
                        } else {
                            key.insert(0, "path".into());
                            key.push(e.draft.method.clone());
                            key.push(e.draft.url.clone())
                        }
                        out.push(key);
                    }
                }
            }
        }
        let mut out = vec![];
        visit(doc, &doc.tree, &mut vec![], &mut out);
        out
    }
    let mut ids = BTreeMap::new();
    for (i, key) in keys(old).into_iter().enumerate() {
        ids.entry(key).and_modify(|v| *v = None).or_insert(Some(i));
    }
    let new_keys = keys(new);
    let mut seen = std::collections::HashSet::new();
    for k in &new_keys {
        if !seen.insert(k) {
            ids.remove(k);
        }
    }
    new_keys
        .iter()
        .map(|k| ids.get(k).copied().flatten().map(|i| (old.path.clone(), i)))
        .collect()
}
/// Write a new file without clobbering a file created after selection.
fn publish(path: &Path, text: &str, prior: Option<&str>) -> Result<()> {
    let file = stage(path, text)?;
    if let Some(previous) = prior {
        replace(file, path, previous)?;
    } else {
        file.persist_noclobber(path).map_err(err)?;
    }
    Ok(())
}
/// Native chooser has already confirmed replacement. Reject open paths before calling.
pub fn create(
    path: &Path,
    request: Option<(&str, &Draft)>,
    copy: Option<&Snapshot>,
) -> Result<Document> {
    let prior = if path.try_exists().map_err(err)? {
        Some(read(path)?)
    } else {
        None
    };
    let text = if let Some(source) = copy {
        source.materialize()?
    } else {
        let name = path
            .file_stem()
            .and_then(|s| s.to_str())
            .ok_or("Missing collection name")?;
        let mut text=serde_json::to_string_pretty(&serde_json::json!({
            "info":{"name":name,"schema":"https://schema.getpostman.com/json/collection/v2.1.0/collection.json"},
            "item":[]
        })).map_err(err)?;
        if let Some((name, draft)) = request {
            insert(&mut text, &[], 0, &named(name, Some(draft))?)?;
        }
        text
    };
    let api = path.file_name().and_then(|s| s.to_str()).is_some_and(|s| {
        s.ends_with(".openapi.json") || s.ends_with(".yaml") || s.ends_with(".yml")
    });
    let mut doc = if copy.is_none() && request.is_none() && api {
        let name = path.file_stem().unwrap_or_default().to_string_lossy();
        let v = serde_json::json!({"openapi":"3.1.0","info":{"title":name,"version":"1.0.0"},"paths":{}});
        Document::parse(
            path,
            if path.extension().is_some_and(|v| v == "json") {
                serde_json::to_string_pretty(&v).map_err(err)?
            } else {
                serde_yaml_ng::to_string(&v).map_err(err)?
            },
        )?
    } else {
        Document::projected(path, text, copy.map(|s| s.0.as_ref()))?
    };
    publish(path, doc.disk(), prior.as_deref())?;
    doc.path = path.canonicalize().unwrap_or_else(|_| path.to_owned());
    Ok(doc)
}
/// Explicitly replace only the confirmed external revision, or recreate an absent file.
pub fn recover(src: &Snapshot, disk: &Disk) -> Result<Revision> {
    let doc = Document::projected(&src.0.path, src.materialize()?, Some(&src.0))?;
    let prior = match disk {
        Disk::Missing => None,
        Disk::Changed(other) => Some(other.disk()),
        Disk::Invalid(e) => return Err(e.clone()),
    };
    publish(&doc.path, doc.disk(), prior)?;
    Ok(Revision {
        doc,
        origins: src.order(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn pair() -> (tempfile::TempDir, Snapshot, Snapshot) {
        let dir = tempfile::tempdir().unwrap();
        let make = |file: &str| {
            let p = dir.path().join(file);
            fs::write(&p, include_bytes!("../../fixtures/postman/roundtrip.json")).unwrap();
            let d = Document::open(&p).unwrap();
            let mut draft = d.entries[0].draft.clone();
            draft.headers[0].value = file.into();
            Snapshot(Arc::new(d), Edits::from([(0, draft)]))
        };
        let a = make("A Δ.json");
        let b = make("B file.json");
        (dir, a, b)
    }
    fn transfer(copy: bool) -> Change {
        Change::Transfer {
            from: vec![0],
            parent: vec![],
            at: 0,
            copy,
        }
    }
    #[test]
    fn rollback_matrix() {
        for step in [
            "prepare",
            "stage destination",
            "stage source",
            "replace destination",
            "replace source",
            "rollback",
            "external rollback",
            "external source",
            "external destination",
        ] {
            let (_dir, a, b) = pair();
            let error = run(&a, Some(&b), &transfer(false), |at| {
                if at == "rollback" && step == "external rollback" {
                    fs::write(&b.0.path, "external").unwrap()
                }
                if at == "replace source" && step == "external source" {
                    fs::write(&a.0.path, "external").unwrap()
                }
                if at == "replace source" && step == "external destination" {
                    fs::write(&b.0.path, "external").unwrap()
                }
                if at == step || (at == "replace source" && step.contains("rollback")) {
                    return Err("injected".into());
                }
                Ok(())
            })
            .err()
            .unwrap();
            let incomplete = step.contains("rollback") || step.starts_with("external");
            assert_eq!(error.contains("Move incomplete"), incomplete, "{step}");
            assert_eq!(
                read(&a.0.path).unwrap(),
                if step == "external source" {
                    "external"
                } else {
                    &a.0.source
                }
            );
            if !incomplete {
                verify(&b.0.path, &b.0.source).unwrap()
            } else if matches!(step, "external rollback" | "external destination") {
                verify(&b.0.path, "external").unwrap()
            } else {
                assert_eq!(Document::open(&b.0.path).unwrap().entries.len(), 4)
            }
            assert_eq!(a.1[&0].headers[0].value, "A Δ.json");
            assert_eq!(b.1[&0].headers[0].value, "B file.json");
        }
    }
    #[test]
    fn transfer_keeps_opaque_metadata_and_order() {
        for copy in [true, false] {
            let (_dir, a, b) = pair();
            let out = commit(&a, Some(&b), &transfer(copy)).unwrap();
            let dest = &out[0].doc;
            assert_eq!(dest.entries.len(), 4);
            assert_eq!(dest.entries[0].draft.headers[0].value, "A Δ.json");
            assert_eq!(dest.entries[2].draft.headers[0].value, "B file.json");
            assert_eq!(dest.source.matches("x-keep").count(), 2);
            assert_eq!(dest.source.matches("Saved example").count(), 2);
            if copy {
                verify(&a.0.path, &a.0.source).unwrap()
            } else {
                assert!(Document::open(&a.0.path).unwrap().entries.is_empty())
            }
        }
    }
    #[test]
    fn reject_cycles_and_failed_delete() {
        let (_dir, a, _) = pair();
        let invalid = Change::Transfer {
            from: vec![0],
            parent: vec![0, 0],
            at: 0,
            copy: false,
        };
        assert!(commit(&a, None, &invalid).is_err());
        assert!(
            run(&a, None, &Change::Delete(vec![0]), |s| {
                if s == "replace destination" {
                    Err("failed".into())
                } else {
                    Ok(())
                }
            })
            .is_err()
        );
        verify(&a.0.path, &a.0.source).unwrap();
        assert_eq!(a.0.entries.len(), 2);
    }
    #[test]
    fn overwrite_rechecks_confirmed_bytes_after_staging() {
        let (_dir, a, _) = pair();
        let confirmed = a.0.source.replace("walter-01", "outside");
        fs::write(&a.0.path, &confirmed).unwrap();
        let proposed = a.materialize().unwrap();
        let staged = stage(&a.0.path, &proposed).unwrap();
        let newer = confirmed.replace("outside", "second external edit");
        fs::write(&a.0.path, &newer).unwrap();
        assert!(replace(staged, &a.0.path, &confirmed).is_err());
        verify(&a.0.path, &newer).unwrap();
        assert_eq!(a.materialize().unwrap(), proposed);
    }
    #[test]
    fn revision_conflicts_and_recovery() {
        let (dir, a, _) = pair();
        fs::write(&a.0.path, a.0.source.replace("walter-01", "outside")).unwrap();
        let changed = inspect(&a.0).unwrap();
        fs::write(&a.0.path, a.0.source.replace("walter-01", "again")).unwrap();
        assert!(recover(&a, &changed).is_err());
        let copy = create(&dir.path().join("other.json"), None, Some(&a)).unwrap();
        assert!(copy.source.contains("A Δ.json"));
        assert!(read(&a.0.path).unwrap().contains("again"));
        recover(&a, &inspect(&a.0).unwrap()).unwrap();
        fs::remove_file(&a.0.path).unwrap();
        assert!(matches!(inspect(&a.0), Some(Disk::Missing)));
        assert!(commit(&a, None, &Change::Delete(vec![0])).is_err());
        recover(&a, &Disk::Missing).unwrap();
        assert!(read(&a.0.path).unwrap().contains("A Δ.json"));
    }
}

#[cfg(test)]
mod fidelity {
    use super::*;
    fn edited(doc: Document, op: Change) -> Document {
        commit(&Snapshot(Arc::new(doc), Edits::new()), None, &op)
            .unwrap()
            .remove(0)
            .doc
    }
    #[test]
    fn deep_subtree_copy_move_and_duplicate_names() {
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("walter.v2.json");
        let b = dir.path().join("Δ project.json");
        let mut doc = create(&a, None, None).unwrap();
        assert_eq!(doc.name, "walter.v2");
        let mut addr = vec![];
        for n in 0..15 {
            doc = edited(
                doc,
                Change::Insert(addr.clone(), format!("level {n}"), None),
            );
            addr.push(0);
        }
        let add = |parent| Change::Insert(parent, "Repeated".into(), Some(Draft::default()));
        doc = edited(doc, add(addr.clone()));
        doc = edited(doc, add(vec![]));
        let other = create(&b, None, None).unwrap();
        let result = commit(
            &Snapshot(Arc::new(doc), Edits::new()),
            Some(&Snapshot(Arc::new(other), Edits::new())),
            &Change::Transfer {
                from: vec![0],
                parent: vec![],
                at: 0,
                copy: false,
            },
        )
        .unwrap();
        assert_eq!(
            result[0].origins,
            vec![Some((a.canonicalize().unwrap(), 0))]
        );
        assert_eq!(
            result[1].origins,
            vec![Some((a.canonicalize().unwrap(), 1))]
        );
        let dest = Document::open(&b).unwrap();
        assert_eq!(dest.entries[0].name, "Repeated");
        let dest = edited(
            dest,
            Change::Transfer {
                from: vec![0],
                parent: vec![],
                at: 1,
                copy: true,
            },
        );
        assert_eq!(dest.entries.len(), 2);
        let mut at = addr;
        at.push(0);
        let dest = edited(
            dest,
            Change::Transfer {
                from: at,
                parent: vec![],
                at: 0,
                copy: false,
            },
        );
        assert!(matches!(dest.tree.first(), Some(Item::Request(0))));
        let dest = edited(dest, Change::Rename(vec![0], "Only first".into()));
        assert_eq!(dest.entries[0].name, "Only first");
        assert_eq!(dest.entries[1].name, "Repeated");
    }
    #[test]
    fn scalar_rename_is_surgical_with_and_without_name() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("My project.v2.json");
        let original = include_str!("../../fixtures/postman/roundtrip.json");
        fs::write(&path, original).unwrap();
        let doc = edited(
            Document::open(&path).unwrap(),
            Change::Rename(vec![], "BlueCherry REST API".into()),
        );
        assert_eq!(doc.path, path);
        assert_eq!(
            read(&path).unwrap(),
            original.replacen("PacketKite loopback", "BlueCherry REST API", 1)
        );
        let unnamed = original.replace("\"name\": \"PacketKite loopback\",", "");
        fs::write(&path, &unnamed).unwrap();
        let doc = Document::open(&path).unwrap();
        assert_eq!(doc.name, "My project.v2");
        verify(&path, &unnamed).unwrap();
        let doc = edited(doc, Change::Rename(vec![], "Renamed".into()));
        assert_eq!(doc.name, "Renamed");
    }
}
