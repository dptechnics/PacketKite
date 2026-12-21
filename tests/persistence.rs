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
        ..Draft::default()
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

#[test]
fn structured_url_and_header_changes_keep_metadata() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("query.json");
    let mut expected: Value =
        serde_json::from_slice(include_bytes!("../fixtures/postman/roundtrip.json")).unwrap();
    let req = &mut expected["item"][0]["item"][0]["item"][0]["request"];
    req["header"][0]["description"] = "keep".into();
    req["url"] = json!({
        "protocol":"http","host":["[::1]"],"port":"18181","path":[{"value":":id","type":"string","extra":3}],
        "variable":[{"key":"id","value":"{{device}}"}],
        "raw":"http://[::1]:18181/:id?tag=a%26b&tag=&flag&=x%3Dy",
        "query":[{"key":"tag","value":"a%26b","description":{"content":"Label","type":"text/plain"},"other":true},
                 {"key":"skip","disabled":true,"value":"untouched"},{"key":"tag","value":""},
                 {"key":"flag"},{"key":"","value":"x%3Dy"}],"extension":{"value":7}
    });
    fs::write(&path, serde_json::to_vec_pretty(&expected).unwrap()).unwrap();
    check(&path, &expected, 2, "15-query-origin");
    let doc = Document::open(&path).unwrap();
    assert!(!doc.entries[0].inconsistent);
    let mut d = doc.entries[0].draft.clone();
    assert_eq!(d.params.len(), 5);
    d.params[0].description = "Edited Δ".into();
    d.params.swap(2, 3);
    d.params[3].value = Some("{{site}}".into());
    d.url = d.url.replace("18181", "18080");
    d.rebuild_url();
    assert_eq!(
        d.url,
        "http://[::1]:18080/:id?tag=a%26b&flag&tag={{site}}&=x%3Dy"
    );
    d.headers[0].disabled = true;
    d.headers.remove(1);
    d.header_meta.remove(1);
    let saved = doc.save(&Edits::from([(0, d.clone())])).unwrap().unwrap();
    assert!(!saved.entries[0].inconsistent);
    assert_eq!(saved.entries[0].draft, d);
    let req = &mut expected["item"][0]["item"][0]["item"][0]["request"];
    req["header"][0]["disabled"] = true.into();
    req["header"].as_array_mut().unwrap().remove(1);
    req["url"]["raw"] = d.url.into();
    req["url"]["port"] = "18080".into();
    req["url"]["query"][0]["description"]["content"] = "Edited Δ".into();
    req["url"]["query"].as_array_mut().unwrap().swap(2, 3);
    req["url"]["query"][3]["value"] = "{{site}}".into();
    check(&path, &expected, 2, "16-query-edited");
}

#[test]
fn string_url_promotes_only_for_metadata() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("strings.json");
    let mut d = Draft {
        url: "http://127.0.0.1:8080/a%2Fb?=x&flag&empty=&tag=Δ&tag=b".into(),
        ..Default::default()
    };
    d.parse_url();
    let initial = create(&path, Some(("Lookup", &d)), None).unwrap();
    d.params[4].value = Some("c%26d".into());
    d.rebuild_url();
    let doc = initial
        .save(&Edits::from([(0, d.clone())]))
        .unwrap()
        .unwrap();
    let mut tree = json!({"info":{"name":"strings","schema":"https://schema.getpostman.com/json/collection/v2.1.0/collection.json"},
        "item":[{"name":"Lookup","request":{"method":"GET","header":[],"url":"http://127.0.0.1:8080/a%2Fb?=x&flag&empty=&tag=Δ&tag=c%26d"}}]});
    check(&path, &tree, 1, "17-query-string");
    d.params[3].disabled = true;
    d.params[3].description = "Optional".into();
    d.rebuild_url();
    doc.save(&Edits::from([(0, d)])).unwrap();
    tree["item"][0]["request"]["url"] = json!({
        "raw":"http://127.0.0.1:8080/a%2Fb?=x&flag&empty=&tag=c%26d",
        "protocol":"http","host":["127","0","0","1"],"port":"8080","path":["a%2Fb"],
        "query":[{"key":"","value":"x"},{"key":"flag"},{"key":"empty","value":""},
        {"key":"tag","value":"Δ","description":"Optional","disabled":true},{"key":"tag","value":"c%26d"}]});
    check(&path, &tree, 1, "18-query-promoted");
}

#[test]
fn raw_query_reordering_keeps_surviving_descriptions_and_unknown_fields() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("metadata.json");
    let mut expected: Value =
        serde_json::from_slice(include_bytes!("../fixtures/postman/roundtrip.json")).unwrap();
    let req = &mut expected["item"][0]["item"][0]["item"][0]["request"];
    req["url"] = json!({"raw":"http://127.0.0.1/?tag=a&tag=b&flag",
        "protocol":"http","host":["127","0","0","1"],"path":[""],
        "query":[{"key":"tag","value":"a","description":"remove"},
            {"key":"hidden","disabled":true,"other":17},
            {"key":"tag","value":"b","description":"second","other":18},
            {"key":"flag","description":"bare"}]});
    fs::write(&path, serde_json::to_vec(&expected).unwrap()).unwrap();
    let doc = Document::open(&path).unwrap();
    let mut d = doc.entries[0].draft.clone();
    d.url = "http://127.0.0.1/?flag&tag=b".into();
    d.parse_url();
    assert_eq!(d.params[0].description, "bare");
    assert!(d.params[1].disabled);
    assert_eq!(d.params[2].description, "second");
    let saved = doc.save(&Edits::from([(0, d.clone())])).unwrap().unwrap();
    assert!(!saved.entries[0].inconsistent);
    let url = &mut expected["item"][0]["item"][0]["item"][0]["request"]["url"];
    url["raw"] = d.url.into();
    url["query"].as_array_mut().unwrap().swap_remove(0);
    check(&path, &expected, 2, "19-query-raw");
}

#[test]
fn conflicting_representations_require_a_choice_before_url_rewrite() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("conflict.json");
    let mut expected: Value =
        serde_json::from_slice(include_bytes!("../fixtures/postman/roundtrip.json")).unwrap();
    let req = &mut expected["item"][0]["item"][0]["item"][0]["request"];
    req["url"] = json!({"raw":"http://127.0.0.1/a","protocol":"http","host":["127","0","0","1"],"path":["b"],"extra":42});
    let before = serde_json::to_vec_pretty(&expected).unwrap();
    fs::write(&path, &before).unwrap();
    let doc = Document::open(&path).unwrap();
    assert!(doc.entries[0].inconsistent);
    let mut d = doc.entries[0].draft.clone();
    d.url.push_str("/edited");
    assert!(doc.save(&Edits::from([(0, d)])).is_err());
    assert_eq!(fs::read(&path).unwrap(), before);
    let mut d = doc.entries[0].draft.clone();
    d.reconcile = true;
    let saved = doc.save(&Edits::from([(0, d)])).unwrap().unwrap();
    assert!(!saved.entries[0].inconsistent);
    expected["item"][0]["item"][0]["item"][0]["request"]["url"]["path"][0] = "a".into();
    check(&path, &expected, 2, "20-query-choice");
}
