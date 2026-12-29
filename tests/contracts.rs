use packetkite::document::{
    Document, Edits,
    structure::{self, Change, Snapshot},
};
use packetkite::request::Header;
use serde_json::json;
use std::{fs, sync::Arc};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
};
const YAML: &str = include_str!("../fixtures/openapi/with-extension.yaml");
const JSON: &str = include_str!("../fixtures/openapi/with-extension.json");
const CLEAN: &str = include_str!("../fixtures/openapi/clean.yaml");
#[test]
fn extension_ownership_and_variants() {
    let dir = tempfile::tempdir().unwrap();
    for (i, s) in [YAML, JSON, CLEAN].into_iter().enumerate() {
        let path = dir.path().join(format!("case{i}"));
        fs::write(&path, s).unwrap();
        let doc = Document::open(&path).unwrap();
        assert!(doc.is_openapi());
        assert!(doc.save(&Edits::new()).unwrap().is_none());
        assert_eq!(fs::read_to_string(&path).unwrap(), s);
        if i != 2 {
            assert!(doc.entries.last().unwrap().draft.socket.is_some());
            assert!(
                doc.profile
                    .variables
                    .iter()
                    .any(|v| v.ask && v.name == "token")
            )
        }
        let snap = Snapshot(Arc::new(doc), Edits::new());
        let mut revisions = structure::commit(
            &snap,
            None,
            &Change::Transfer {
                from: vec![0, 0],
                parent: vec![0],
                at: 1,
                copy: true,
            },
        )
        .unwrap();
        let doc = revisions.remove(0).doc;
        let mut d = doc.entries[1].draft.clone();
        d.headers.push(Header {
            key: "X-Variant".into(),
            value: "{{token}}".into(),
            disabled: false,
        });
        let edits = Edits::from([(1, d)]);
        doc.save(&edits).unwrap().unwrap();
        let doc = Document::open(&path).unwrap();
        assert_eq!(doc.entries[1].draft.headers[0].value, "{{token}}");
        assert!(doc.entries[0].draft.headers.is_empty());
        assert!(doc.save(&edits).unwrap().is_none());
        let out = dir.path().join(format!("clean{i}"));
        doc.clean_openapi(&out).unwrap();
        let clean = fs::read_to_string(&out).unwrap();
        if i == 1 {
            let mut v: serde_json::Value = serde_json::from_str(JSON).unwrap();
            v.as_object_mut().unwrap().remove("x-packetkite");
            assert_eq!(
                serde_json::from_str::<serde_json::Value>(&clean).unwrap(),
                v
            )
        } else {
            assert_eq!(clean, CLEAN)
        }
        let export = tempfile::tempdir().unwrap();
        doc.export_postman(&Edits::new(), export.path()).unwrap();
        if std::env::var_os("KITE_CHECK_EXPORTS").is_some() {
            assert!(
                std::process::Command::new("python")
                    .args(["-B", "offline/check_postman.py"])
                    .arg(export.path().join("collection.json"))
                    .status()
                    .unwrap()
                    .success()
            );
        }
        let postman = Document::open(&export.path().join("collection.json")).unwrap();
        assert!(!postman.is_openapi());
        assert_eq!(
            postman.entries[1].draft.headers,
            doc.entries[1].draft.headers
        );
        let bytes = fs::read_to_string(&path).unwrap();
        fs::write(&path, bytes.replacen("/devices", "/removed", 1)).unwrap();
        let changed = Document::open(&path).unwrap();
        assert!(changed.diagnostics().contains("Missing"));
        assert!(
            !changed
                .entries
                .iter()
                .any(|e| e.draft.headers.iter().any(|h| h.key == "X-Variant"))
        );
    }
}
#[tokio::test]
async fn wire_equivalence_and_local_references() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("contract.json");
    fs::write(
        dir.path().join("ids.yaml"),
        "device:\n  in: path\n  name: id\n  required: true\n  example: A/B\n",
    )
    .unwrap();
    for version in ["3.0.4", "3.1.2", "3.2.1"] {
        for yaml in [true, false] {
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let v = json!({"openapi":version,"info":{"title":"Lab","version":"1"},"servers":[{"url":format!("http://{}/v1",listener.local_addr().unwrap())}],"paths":{"/devices/{id}":{"parameters":[{"$ref":"ids.yaml#/device"}],"get":{"parameters":[{"in":"query","name":"tag","required":true,"example":["a","b"]}],"responses":{"200":{"description":"ok"}}}}}});
            let input = if yaml {
                serde_yaml_ng::to_string(&v).unwrap()
            } else {
                v.to_string()
            };
            fs::write(&path, &input).unwrap();
            let doc = Document::open(&path).unwrap();
            assert!(doc.diagnostics().is_empty(), "{}", doc.diagnostics());
            assert!(!doc.entries[0].inconsistent);
            let d = &doc.entries[0].draft;
            assert!(
                d.url.ends_with("/v1/devices/A%2FB?tag=a&tag=b"),
                "{}",
                d.url
            );
            let work = tokio::spawn(packetkite::transport::send(d.plan().unwrap()));
            let (mut client, _) = listener.accept().await.unwrap();
            let mut b = [0; 1024];
            let n = client.read(&mut b).await.unwrap();
            assert!(b[..n].starts_with(b"GET /v1/devices/A%2FB?tag=a&tag=b HTTP/1.1"));
            client
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n")
                .await
                .unwrap();
            work.await.unwrap().unwrap();
            assert_eq!(fs::read_to_string(&path).unwrap(), input);
        }
    }
}
#[test]
fn end_marker_cycles_remote_and_invalid_extensions() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.yaml");
    fs::write(&path, format!("{CLEAN}...\n")).unwrap();
    let doc = Document::open(&path).unwrap();
    let mut d = doc.entries[0].draft.clone();
    d.url.push_str("/changed");
    doc.save(&Edits::from([(0, d)])).unwrap().unwrap();
    assert!(fs::read_to_string(&path).unwrap().ends_with("...\n"));
    for target in [
        "https://example.invalid/ref",
        "../escape",
        "#/components/parameters/loop",
    ] {
        let v = json!({"openapi":"3.1.1","info":{"title":"Example","version":"1"},"components":{"parameters":{"loop":{"$ref":target}}},"paths":{"/bad":{"get":{"parameters":[{"$ref":target}]}},"/good":{"get":{}}}});
        fs::write(&path, v.to_string()).unwrap();
        let doc = Document::open(&path).unwrap();
        assert!(doc.entries[0].blocked.is_some());
        assert!(doc.entries[1].blocked.is_none());
    }
    for bad in [
        "x-packetkite: {version: 1}\nx-packetkite: {version: 2}",
        "x-packetkite: &value {version: 1}\nx-copy: *value",
    ] {
        fs::write(&path, format!("{CLEAN}{bad}")).unwrap();
        assert!(Document::open(&path).is_err())
    }
}

#[tokio::test]
async fn prompted_values_are_data_not_separators() {
    use packetkite::access::{Answers, Operation};
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let v = json!({"openapi":"3.1.1","info":{"title":"Path","version":"1"},"servers":[{"url":format!("http://{}",l.local_addr().unwrap())}],"paths":{"/items/{id}":{"get":{"parameters":[{"in":"path","name":"id","required":true},{"in":"query","name":"tag","required":true}]}}},"x-packetkite":{"version":1,"variables":{"id":{"askOnUse":true},"token":{"askOnUse":true},"tag":"a+b&x=y"}}});
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("contract.json");
    fs::write(&path, v.to_string()).unwrap();
    let doc = Document::open(&path).unwrap();
    let mut op = Operation::prepare(&doc.entries[0].draft, &doc.profile, &[0]).unwrap();
    let auth = r#"{"session":["{{token}}"]}"#;
    op.namespace_auth(auth, None).unwrap();
    assert!(op.required.contains("token") && op.required.contains("id"));
    let answers = Answers::from([
        ("id".into(), "A/B?x=%".into()),
        ("token".into(), "quoted\"value".into()),
    ]);
    let actual: serde_json::Value =
        serde_json::from_str(&op.namespace_auth(auth, Some(&answers)).unwrap()).unwrap();
    assert_eq!(actual["session"][0], "quoted\"value");
    let send = tokio::spawn(packetkite::transport::send(
        op.finish(&answers, None).unwrap(),
    ));
    let (mut client, _) = l.accept().await.unwrap();
    let mut b = [0; 1024];
    let n = client.read(&mut b).await.unwrap();
    assert!(
        b[..n].starts_with(b"GET /items/A%2FB%3Fx%3D%25?tag=a%2Bb%26x%3Dy HTTP/1.1"),
        "{}",
        String::from_utf8_lossy(&b[..n])
    );
    client
        .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n")
        .await
        .unwrap();
    send.await.unwrap().unwrap();
    assert_eq!(fs::read_to_string(path).unwrap(), v.to_string());
}
