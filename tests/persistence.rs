//! Check actual persisted values independently of the editor's spans and indexes.
use packetkite::{
    document::{
        Document, Edits,
        structure::{Change, Disk, Snapshot, commit, create, inspect, recover},
    },
    request::{Draft, Header},
};
use serde_json::{Value, json};
use std::{fs, path::Path, sync::Arc};

fn snapshot(path: &Path) -> Snapshot {
    Snapshot(Arc::new(Document::open(path).unwrap()), Edits::new())
}

fn check(path: &Path, expected: &Value, count: usize, label: &str) {
    let bytes = fs::read(path).unwrap();
    assert_eq!(
        serde_json::from_slice::<Value>(&bytes).unwrap(),
        *expected,
        "{label}"
    );
    assert_eq!(
        Document::open(path).unwrap().entries.len(),
        count,
        "{label}"
    );
    if let Some(output) = std::env::var_os("KITE_EXPORT_CASES") {
        use std::io::Write;
        fs::File::create_new(Path::new(&output).join(format!("{label}.json")))
            .unwrap()
            .write_all(&bytes)
            .unwrap();
    }
}

#[test]
fn persisted_edit_sequence() {
    let dir = tempfile::tempdir().unwrap();
    let a = dir.path().join("lab.v2.json");
    let b = dir.path().join("source.json");
    let c = dir.path().join("existing.json");
    let d = dir.path().join("saved-as.json");
    let mut empty = json!({"info":{"name":"lab.v2","schema":"https://schema.getpostman.com/json/collection/v2.1.0/collection.json"},"item":[]});
    create(&a, None, None).unwrap();
    check(&a, &empty, 0, "01-empty");
    let draft = Draft {
        method: "POST".into(),
        url: "http://127.0.0.1:18080/check?x=1&x=2".into(),
        headers: vec![Header {
            key: "X-Test".into(),
            value: "pending".into(),
            disabled: true,
        }],
    };
    let item = json!({"name":"Check Δ","request":{"method":"POST","url":"http://127.0.0.1:18080/check?x=1&x=2","header":[{"key":"X-Test","value":"pending","disabled":true}]}});
    let mut source = empty.clone();
    source["info"]["name"] = "source".into();
    source["item"] = json!([item]);
    create(&b, Some(("Check Δ", &draft)), None).unwrap();
    check(&b, &source, 1, "02-first-save");
    let fixture = include_bytes!("../fixtures/postman/roundtrip.json");
    fs::write(&c, fixture).unwrap();
    let mut existing: Value = serde_json::from_slice(fixture).unwrap();
    check(&c, &existing, 2, "03-before-insert");
    let edit = |path: &Path, change| commit(&snapshot(path), None, &change).unwrap();
    edit(
        &c,
        Change::Insert(vec![0, 0], "Check Δ".into(), Some(draft)),
    );
    existing["item"][0]["item"][0]["item"]
        .as_array_mut()
        .unwrap()
        .push(item);
    check(&c, &existing, 3, "04-nested-save");
    edit(&c, Change::Rename(vec![], "Renamed Δ".into()));
    existing["info"]["name"] = "Renamed Δ".into();
    check(&c, &existing, 3, "05-rename");
    edit(
        &c,
        Change::Transfer {
            from: vec![0, 0, 2],
            parent: vec![0, 0],
            at: 0,
            copy: false,
        },
    );
    existing["item"][0]["item"][0]["item"]
        .as_array_mut()
        .unwrap()
        .rotate_right(1);
    check(&c, &existing, 3, "06-reorder");
    let before = fs::read(&c).unwrap();
    let transfer = |copy| Change::Transfer {
        from: vec![0, 0],
        parent: vec![],
        at: 0,
        copy,
    };
    commit(&snapshot(&c), Some(&snapshot(&b)), &transfer(true)).unwrap();
    assert_eq!(fs::read(&c).unwrap(), before);
    source["item"]
        .as_array_mut()
        .unwrap()
        .insert(0, existing["item"][0]["item"][0].clone());
    check(&c, &existing, 3, "07-copy-origin");
    check(&b, &source, 4, "08-copy-target");
    commit(&snapshot(&c), Some(&snapshot(&a)), &transfer(false)).unwrap();
    empty["item"] = existing["item"][0]["item"].take();
    existing["item"][0]["item"] = json!([]);
    check(&c, &existing, 0, "09-move-origin");
    check(&a, &empty, 3, "10-move-target");
    edit(&b, Change::Delete(vec![0]));
    source["item"].as_array_mut().unwrap().remove(0);
    check(&b, &source, 1, "11-delete");
    let mut local = snapshot(&b);
    let mut changed = local.0.entries[0].draft.clone();
    changed.headers[0].value = "local".into();
    local.1.insert(0, changed);
    create(&d, None, Some(&local)).unwrap();
    check(&b, &source, 1, "12-save-as-origin");
    source["item"][0]["request"]["header"][0]["value"] = "local".into();
    check(&d, &source, 1, "13-save-as-target");
    fs::remove_file(&b).unwrap();
    assert!(matches!(inspect(&local.0), Some(Disk::Missing)));
    recover(&local, &Disk::Missing).unwrap();
    check(&b, &source, 1, "14-recreated");
    assert_eq!(fs::read(&b).unwrap(), fs::read(&d).unwrap());
}
