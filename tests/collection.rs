use packetkite::document::{Document, Edits, Item};
use std::fs;
const INPUT: &str = include_str!("../fixtures/postman/roundtrip.json");
const EXPECTED: &str = include_str!("../fixtures/postman/expected-after-edit.json");

fn fixture() -> (tempfile::TempDir, Document) {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("copy.json");
    fs::write(&path, INPUT).unwrap();
    (temp, Document::open(&path).unwrap())
}
#[test]
fn nested_noop_and_precise_patch() {
    let (_temp, doc) = fixture();
    let Item::Folder(lab, children) = &doc.tree[0] else {
        panic!()
    };
    let Item::Folder(devices, reqs) = &children[0] else {
        panic!()
    };
    assert_eq!(
        (lab.as_str(), devices.as_str(), reqs.len()),
        ("Lab", "Devices", 2)
    );
    assert!(doc.entries[1].scripts);
    assert!(!doc.entries[0].scripts);
    assert!(doc.entries[0].blocked.is_none());
    let mut edits = Edits::from([(0, doc.entries[0].draft.clone())]);
    let time = fs::metadata(&doc.path).unwrap().modified().unwrap();
    assert!(doc.save(&edits).unwrap().is_none());
    assert_eq!(fs::metadata(&doc.path).unwrap().modified().unwrap(), time);
    assert_eq!(fs::read(&doc.path).unwrap(), INPUT.as_bytes());
    edits.get_mut(&0).unwrap().headers[0].value = "walter-02".into();
    let saved = doc.save(&edits).unwrap().unwrap();
    assert_eq!(fs::read(&doc.path).unwrap(), EXPECTED.as_bytes());
    edits.get_mut(&0).unwrap().headers[0].value = "a\"b\\é".into();
    let mut other = saved.entries[1].draft.clone();
    other.method = "HEAD".into();
    edits.insert(1, other);
    let next = saved.save(&edits).unwrap().unwrap();
    assert_eq!(next.entries[0].draft, edits[&0]);
    assert_eq!(next.entries[1].draft, edits[&1]);
    assert!(next.entries[1].scripts);
}
#[test]
fn repeated_subtree_round_trips_restore_both_files_byte_for_byte() {
    use packetkite::document::structure::{Change, Snapshot, commit, create};
    use std::sync::Arc;

    let (temp, source) = fixture();
    let target = temp.path().join("Destination Δ.json");
    create(&target, None, None).unwrap();
    let empty = fs::read(&target).unwrap();
    let reopen =
        |path: &std::path::Path| Snapshot(Arc::new(Document::open(path).unwrap()), Edits::new());
    let transfer = Change::Transfer {
        from: vec![0],
        parent: vec![],
        at: 0,
        copy: false,
    };
    for pass in 0..10 {
        let mut current = reopen(&source.path);
        if pass == 0 {
            let mut draft = source.entries[0].draft.clone();
            draft.headers[0].value = "walter-02".into();
            current.1.insert(0, draft);
        }
        commit(&current, Some(&reopen(&target)), &transfer).unwrap();
        assert!(reopen(&source.path).0.entries.is_empty());
        let moved = reopen(&target);
        assert_eq!(moved.0.entries.len(), 2);
        assert_eq!(moved.0.entries[0].draft.headers[0].value, "walter-02");
        assert!(moved.0.entries[1].scripts);
        commit(&moved, Some(&reopen(&source.path)), &transfer).unwrap();
        assert_eq!(fs::read(&source.path).unwrap(), EXPECTED.as_bytes());
        assert_eq!(fs::read(&target).unwrap(), empty);
    }
}

#[test]
fn missing_and_changed_files_survive() {
    let (_temp, doc) = fixture();
    let mut draft = doc.entries[0].draft.clone();
    draft.headers[0].value = "edited".into();
    let edits = Edits::from([(0, draft)]);
    fs::write(&doc.path, "external").unwrap();
    assert!(doc.save(&edits).is_err());
    assert_eq!(fs::read_to_string(&doc.path).unwrap(), "external");
    fs::remove_file(&doc.path).unwrap();
    assert!(doc.save(&edits).is_err());
    assert!(!doc.path.exists());
}
#[test]
fn duplicate_keys_and_unsupported_schema_rejected() {
    let (_temp, doc) = fixture();
    for invalid in [
        INPUT.replace("\"0007\"", r#""a", "revisio\u006e":"b""#),
        INPUT.replace("v2.1.0", "v2.0.0"),
    ] {
        fs::write(&doc.path, invalid).unwrap();
        assert!(Document::open(&doc.path).is_err());
    }
}
#[test]
fn embedded_cbor_is_supported_and_unresolved_url_is_blocked() {
    let (_temp, doc) = fixture();
    fs::write(&doc.path, include_str!("../fixtures/postman/cbor.json")).unwrap();
    assert!(
        Document::open(&doc.path).unwrap().entries[0]
            .blocked
            .is_none()
    );
    fs::write(&doc.path, include_str!("../fixtures/postman/mixed.json")).unwrap();
    assert!(
        Document::open(&doc.path).unwrap().entries[0]
            .draft
            .plan()
            .is_err()
    );
}
