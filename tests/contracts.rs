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

#[test]
fn operation_choices_survive_save_and_convert_examples() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("spec.json");
    let contract = json!({
        "openapi":"3.1.0","info":{"title":"Examples"},
        "servers":[{"url":"https://one.invalid/v1"},{"url":"https://two.invalid/v2"}],
        "components":{"securitySchemes":{"token":{"type":"http","scheme":"bearer"}}},
        "paths":{"/items/{id}":{"post":{
          "security":[{},{"token":[]}],
          "parameters":[
          {"name":"id","in":"path","style":"matrix","explode":true,"example":["a/b","x"]},
          {"name":"color","in":"query","required":true,"example":["a,b","c"],"explode":false},
          {"name":"filter","in":"query","required":true,"style":"deepObject","explode":true,"example":{"x":"a b"}},
          {"name":"extra","in":"query","example":"disabled"},
          {"name":"X-Map","in":"header","required":true,"explode":true,"example":{"role":"user","id":9}}],
          "requestBody":{"required":true,"content":{"application/json":{"example":{"a":1}},"text/plain":{"examples":{"alt":{"value":"hello"}}}}},
          "responses":{"200":{"description":"OK","content":{"application/json":{"examples":{"answer":{"value":{"ok":true}}}}}}}
        }}}
    });
    fs::write(&path, contract.to_string()).unwrap();
    let doc = Document::open(&path).unwrap();
    assert_eq!(doc.diagnostics(), "");
    let entry = &doc.entries[0];
    let mut d = entry.draft.clone();
    assert!(!entry.documentation.as_ref().unwrap().contains("null"));
    let c = entry.choices.as_ref().unwrap();
    c.server(&mut d, &c.servers[1]);
    c.body(&mut d, 1);
    d.auth = Some(Box::new(c.security[1].1.clone()));
    assert_eq!(
        d.url,
        "https://two.invalid/v2/items/;id=a%2Fb;id=x?color=a%2Cb,c&filter%5Bx%5D=a%20b"
    );
    assert!(d.params.iter().any(|r| r.disabled));
    assert!(
        d.headers
            .iter()
            .any(|h| h.value == "id=9,role=user" || h.value == "role=user,id=9")
    );
    let saved = doc.save(&Edits::from([(0, d.clone())])).unwrap().unwrap();
    let next = &saved.entries[0].draft;
    assert_eq!(next.url, d.url);
    assert_eq!(next.auth, d.auth);
    assert_eq!(next.body.as_ref().unwrap().open().unwrap().text, "hello");
    let out = tempfile::tempdir().unwrap();
    saved.export_postman(&Edits::new(), out.path()).unwrap();
    if std::env::var_os("KITE_CHECK_EXPORTS").is_some() {
        assert!(
            std::process::Command::new("python")
                .args(["-B", "offline/check_postman.py"])
                .arg(out.path().join("collection.json"))
                .status()
                .unwrap()
                .success()
        );
    }
    let export = fs::read_to_string(out.path().join("collection.json")).unwrap();
    let json: serde_json::Value = serde_json::from_str(&export).unwrap();
    assert_eq!(json["item"][0]["item"][0]["response"][0]["code"], 200);
    assert!(!export.contains("x-bodies"));
    assert_eq!(json["variable"][1]["value"], "https://two.invalid/v2");
    let converted = Document::open(&out.path().join("collection.json")).unwrap();
    assert!(!converted.entries[0].inconsistent);
    assert!(
        converted.entries[0]
            .draft
            .url
            .starts_with("{{server_2}}/items/")
    );
}
#[test]
fn reassign_missing_operation_preserves_sibling_and_resets_destination() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("contract.json");
    let spec = json!({"openapi":"3.1.0","info":{"title":"Recovery"},"paths":{"/new":{"get":{}}},"x-packetkite":{"version":1,"requests":[{"name":"mine","operationId":"gone","overrides":{"url":"https://old.invalid","header":[{"key":"X-Var","value":"{{key}}"}]}}]}});
    fs::write(&path, spec.to_string()).unwrap();
    let doc = Document::open(&path).unwrap();
    assert!(doc.entries[1].orphan && doc.entries[1].blocked.is_some());
    let saved = structure::commit(
        &Snapshot(Arc::new(doc), Edits::new()),
        None,
        &Change::Reassign(vec![1], "GET /new".into()),
    )
    .unwrap()
    .remove(0)
    .doc;
    assert!(saved.entries[0].draft.headers.is_empty());
    assert_eq!(saved.entries[1].draft.headers[0].value, "{{key}}");
    assert_eq!(saved.entries[1].draft.url, "{{base_url}}/new");
    assert!(saved.diagnostics().is_empty());
}

#[test]
fn parameter_style_matrix_and_operation_isolation() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("styles.json");
    let spec = json!({
        "openapi":"3.1.0","info":{"title":"Parameters"},
        "paths":{
            "/demo/{label}":{"get":{"parameters":[
                {"in":"path","name":"label","style":"label","example":["a/b","c?d"],"explode":true},
                {"in":"query","name":"ids","style":"pipeDelimited","example":["a|b","c"],"required":true},
                {"in":"query","name":"spaces","style":"spaceDelimited","example":["a","b"],"required":true},
                {"in":"cookie","name":"profile","example":{"mode":"a;b"},"required":true},
                {"in":"query","name":"json","content":{"application/json":{"example":{"k":1}}},"required":true}
            ]}},
            "/unavailable":{"get":{"parameters":[{"in":"query","name":"bad","style":"matrix"}]}}
        }
    });
    fs::write(&path, spec.to_string()).unwrap();
    let doc = Document::open(&path).unwrap();
    let d = &doc.entries[0].draft;
    assert_eq!(
        d.url,
        "{{base_url}}/demo/.a%2Fb.c%3Fd?ids=a%7Cb%7Cc&json=%7B%22k%22%3A1%7D&spaces=a%20b"
    );
    assert_eq!(d.headers[0].value, "mode=a%3Bb");
    assert!(doc.entries[0].blocked.is_none());
    assert!(doc.entries[1].blocked.is_some());
}

#[test]
fn beta3_yaml_hash_roundtrip() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("spec.yaml");
    fs::write(&path, CLEAN).unwrap();
    for value in [r#"Get \"item\" #1"#, "see #42"] {
        let doc = Document::open(&path).unwrap();
        let mut d = doc.entries[0].draft.clone();
        d.headers = vec![Header {
            key: "X-Label".into(),
            value: value.into(),
            disabled: false,
        }];
        doc.save(&Edits::from([(0, d)])).unwrap().unwrap();
        let saved = Document::open(&path).unwrap();
        assert_eq!(saved.entries[0].draft.headers[0].value, value);
    }
    let out = dir.path().join("clean.yaml");
    Document::open(&path).unwrap().clean_openapi(&out).unwrap();
    assert_eq!(fs::read_to_string(out).unwrap(), CLEAN);
    let source = fs::read_to_string(&path).unwrap();
    fs::write(&path, format!("{} # preserve\n", source.trim_end())).unwrap();
    assert!(
        Document::open(&path)
            .unwrap()
            .clean_openapi(&dir.path().join("unsafe.yaml"))
            .is_err()
    );
}

#[test]
fn beta3_legacy_orphans_precede_sockets() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("spec.json");
    let mut spec: serde_json::Value = serde_json::from_str(JSON).unwrap();
    let ext = &mut spec["x-packetkite"];
    ext["requests"]
        .as_array_mut()
        .unwrap()
        .push(json!({"name":"Gone","operationId":"gone"}));
    ext["websockets"]
        .as_array_mut()
        .unwrap()
        .push(json!({"name":"Second","url":"ws://127.0.0.1/","protocol":"raw"}));
    fs::write(&path, spec.to_string()).unwrap();
    let doc = Document::open(&path).unwrap();
    assert_eq!(
        doc.entries
            .iter()
            .map(|e| e.draft.socket.is_some())
            .collect::<Vec<_>>(),
        [false, false, false, true, true]
    );
}
