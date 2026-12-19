use packetkite::catalog::*;
use std::fs;

const SOURCE: &[u8] = include_bytes!("../fixtures/postman/roundtrip.json");

#[test]
fn discovery_checks_contents_and_stays_local() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::create_dir(root.join("nested")).unwrap();
    for file in ["nested/hidden.json", "collection.JSON", "ignored.txt"] {
        fs::write(root.join(file), SOURCE).unwrap();
    }
    for (name, data) in [
        ("other.yml", "api: example"),
        ("other.json", r#"{"info":{"title":"Other"},"item":[]}"#),
        ("broken.json", "{"),
        (
            "old.yaml",
            "openapi: 2.0.0\ninfo: {title: Old, version: one}",
        ),
        (
            "devices.YML",
            "openapi: 3.1.0\ninfo: {title: Devices, version: one}\npaths: {}",
        ),
        (
            "new.yaml",
            "openapi: 3.2.0\ninfo: {title: Next, version: two}\npaths: {}",
        ),
        (
            "api.json",
            r#"{"openapi":"3.0.3","info":{"title":"API","version":"one"},"paths":{}}"#,
        ),
    ] {
        fs::write(root.join(name), data).unwrap();
    }
    let list = scan(root).unwrap();
    assert_eq!(list.len(), 4);
    assert_eq!(list.iter().filter(|e| e.openapi).count(), 3);
    assert_eq!(fs::read(root.join("collection.JSON")).unwrap(), SOURCE);
    assert!(restore(&root.join("global.json")).unwrap().is_empty());
}

#[test]
fn references_keep_order_names_and_missing_paths() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let index = root.join("global.json");
    let a = root.join("A Δ.json");
    let b = root.join("B.json");
    for path in [&a, &b] {
        fs::write(path, SOURCE).unwrap();
    }
    let first = inspect(&b).unwrap();
    let second = inspect(&a).unwrap();
    assert_eq!(first.name, second.name);
    persist(
        &index,
        &[
            first.clone(),
            second.clone(),
            inspect(&root.join("./B.json")).unwrap(),
        ],
    )
    .unwrap();
    fs::rename(&b, root.join("moved.json")).unwrap();
    let mut list = restore(&index).unwrap();
    assert_eq!(list.len(), 2);
    assert_eq!(list[0].path, first.path);
    assert!(list[0].missing);
    assert_eq!(list[1], second);
    fs::rename(root.join("moved.json"), &b).unwrap();
    assert_eq!(inspect(&b).unwrap(), first);
    list.remove(0);
    persist(&index, &list).unwrap();
    assert_eq!(restore(&index).unwrap(), list);
    assert_eq!(fs::read(b).unwrap(), SOURCE);
}
