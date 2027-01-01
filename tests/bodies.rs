//! Synthetic byte-for-byte requests and private response checks. Loopback only.
use packetkite::{
    access::{Answers, Operation},
    body::{Body, Field, Mode, data},
    document::{
        Document, Edits,
        profile::{Profile, Variable},
    },
    request::{Draft, Header},
    transport,
};
use std::{
    fs,
    path::PathBuf,
    sync::{Arc, atomic::AtomicBool},
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
};
fn body(mode: Mode, text: &str) -> Body {
    Body {
        mode,
        text: text.into(),
        ..Default::default()
    }
}
fn row(k: &str, v: &str) -> Field {
    Field {
        key: k.into(),
        value: v.into(),
        ..Default::default()
    }
}
fn draft(url: String, b: Body) -> Draft {
    Draft {
        method: "PATCH".into(),
        url,
        body: Some(Arc::new(b)),
        ..Default::default()
    }
}
async fn server(response: Vec<u8>) -> (String, tokio::task::JoinHandle<(String, Vec<u8>)>) {
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/data", l.local_addr().unwrap());
    (
        url,
        tokio::spawn(async move {
            let (mut socket, _) = l.accept().await.unwrap();
            let mut head = vec![];
            while !head.ends_with(b"\r\n\r\n") {
                head.push(socket.read_u8().await.unwrap())
            }
            let head = String::from_utf8(head).unwrap();
            let len = head
                .lines()
                .find_map(|s| s.strip_prefix("content-length: "))
                .unwrap_or("0")
                .parse()
                .unwrap();
            let mut data = vec![0; len];
            socket.read_exact(&mut data).await.unwrap();
            socket
                .write_all(
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n",
                        response.len()
                    )
                    .as_bytes(),
                )
                .await
                .unwrap();
            socket.write_all(&response).await.unwrap();
            (head, data)
        }),
    )
}
async fn wire(b: Body, files: Vec<PathBuf>, manual: bool) -> (String, Vec<u8>) {
    let (url, job) = server(vec![]).await;
    let mut d = draft(url, b);
    if manual {
        d.headers.push(Header {
            key: "Content-Type".into(),
            value: "application/x-lab".into(),
            ..Default::default()
        })
    }
    let mut plan = d.plan().unwrap();
    plan.uploads(files, Default::default());
    transport::send(plan).await.unwrap();
    let (head, data) = job.await.unwrap();
    assert!(head.starts_with("PATCH "));
    assert!(head.contains(&format!("content-length: {}\r\n", data.len())));
    assert_eq!(head.matches("content-type:").count(), 1);
    assert!(!head.contains("transfer-encoding:"));
    (head, data)
}
#[tokio::test]
async fn wire_text_form_graphql_and_binary() {
    for m in [Mode::Json, Mode::Xml, Mode::Text] {
        for text in ["", "{broken", "\u{feff}hi Δ\0\r\n"] {
            let (h, v) = wire(body(m, text), vec![], false).await;
            assert_eq!(v, text.as_bytes());
            assert!(h.contains(m.mime()))
        }
    }
    let (h, _) = wire(body(Mode::Json, "null"), vec![], true).await;
    assert!(h.contains("application/x-lab"));
    let mut form = body(Mode::Form, "");
    form.rows = vec![
        row("k", " +&=%Δ"),
        row("k", ""),
        Field {
            disabled: true,
            ..row("skip", "{{none}}")
        },
        row("", "0"),
    ];
    assert_eq!(
        wire(form, vec![], false).await.1,
        b"k=+%2B%26%3D%25%CE%94&k=&=0"
    );
    let mut query = body(Mode::Graphql, "query D {\n  name\n}");
    query.operation = "D".into();
    query.variables = r#"{"id":999999999999999999999999999}"#.into();
    let text = String::from_utf8(wire(query, vec![], false).await.1).unwrap();
    assert_eq!(
        text,
        r#"{"query":"query D {\n  name\n}","variables":{"id":999999999999999999999999999},"operationName":"D"}"#
    );
    for mode in [Mode::Hex, Mode::Cbor] {
        let b = Body {
            mode,
            bytes: vec![0, 255, 1, 128],
            ..Default::default()
        };
        assert_eq!(wire(b, vec![], false).await.1, [0, 255, 1, 128]);
    }
}
#[tokio::test]
async fn actual_files_need_approval_and_multipart_matches_boundary() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("Δ file.bin");
    let empty = dir.path().join("0.bin");
    fs::write(&p, [0, 1, 255]).unwrap();
    fs::write(&empty, []).unwrap();
    let b = Body::parse(serde_json::json!({"mode":"file","file":{"src":p}}));
    let d = draft("http://127.0.0.1:1/".into(), b.clone());
    assert!(
        transport::send(d.plan().unwrap())
            .await
            .unwrap_err()
            .contains("approve")
    );
    assert_eq!(wire(b.clone(), vec![p.clone()], false).await.1, [0, 1, 255]);
    let f = Field {
        key: "sample".into(),
        file: true,
        ..Default::default()
    };
    let form = Body {
        mode: Mode::Multipart,
        rows: vec![row("text", "Δ"), f.clone(), f],
        ..Default::default()
    };
    let (h, v) = wire(form, vec![p.clone(), empty], false).await;
    let boundary = h.split("boundary=").nth(1).unwrap().lines().next().unwrap();
    assert!(v.ends_with(format!("--{boundary}--\r\n").as_bytes()));
    assert!(v.windows(3).any(|s| s == [0, 1, 255]));
    assert_eq!(
        String::from_utf8_lossy(&v)
            .matches("name=\"sample\"")
            .count(),
        2
    );
    let mut plan = d.plan().unwrap();
    plan.uploads(vec![dir.path().join("missing")], Default::default());
    assert!(
        transport::send(plan)
            .await
            .unwrap_err()
            .contains("Cannot open")
    );
}
#[tokio::test]
async fn body_canary_and_incomplete_private_preview() {
    let canary = "runtime-only-397b";
    let (url, job) = server(canary.as_bytes().repeat(50000)).await;
    let d = draft(
        url,
        body(Mode::Json, r#"{"password":"{{ask}}","n":{{number}}}"#),
    );
    let mut p = Profile::default();
    p.variables.push(Variable {
        name: "ask".into(),
        ask: true,
        ..Default::default()
    });
    p.variables.push(Variable {
        name: "number".into(),
        value: "123".into(),
        ..Default::default()
    });
    let op = Operation::prepare(&d, &p, &[]).unwrap();
    assert!(op.required.contains("ask"));
    let plan = op
        .finish(&Answers::from([("ask".into(), canary.into())]), None)
        .unwrap();
    let reply = transport::send(plan).await.unwrap();
    assert!(reply.sensitive && !reply.complete() && reply.spool.is_none());
    assert!(!format!("{d:?}{reply:?}").contains(canary));
    assert!(!serde_json::to_string(&d).unwrap().contains(canary));
    let payload = String::from_utf8(job.await.unwrap().1).unwrap();
    assert!(payload.contains(canary) && payload.contains(":123"));
}
#[tokio::test]
async fn paged_search_export_and_cancel() {
    let mut bytes = vec![b'x'; 1 << 20];
    bytes[65534..65540].copy_from_slice(b"Target");
    let (url, job) = server(bytes.clone()).await;
    let reply = transport::send(
        Draft {
            url,
            ..Default::default()
        }
        .plan()
        .unwrap(),
    )
    .await
    .unwrap();
    assert!(job.await.unwrap().1.is_empty());
    assert!(reply.complete() && reply.spool.is_some());
    let stop = AtomicBool::new(false);
    for back in [false, true] {
        assert_eq!(
            reply
                .find(
                    b"target",
                    if back { reply.bytes } else { 0 },
                    back,
                    false,
                    &stop
                )
                .unwrap(),
            65534
        )
    }
    let mut out = vec![];
    reply.export(&mut out, &stop).unwrap();
    assert_eq!(out, bytes);
    assert!(
        reply
            .find(b"x", 0, false, true, &AtomicBool::new(true))
            .is_err()
    )
}
#[test]
fn lossless_syntax_and_limits() {
    let stop = AtomicBool::new(false);
    let s = r#"{"x":123456789012345678901234567890,"x":1.2300000000000000001e99,"é":"\u0000\"\\","a":[null,true]}"#;
    let pretty = data::json(s, true, &stop).unwrap();
    assert_eq!(data::json(&pretty, false, &stop).unwrap(), s);
    assert_eq!(data::children(s, 0..s.len()).unwrap().len(), 4);
    for s in ["true", "1", "null", "\"a\""] {
        assert_eq!(data::json(s, false, &stop).unwrap(), s)
    }
    for s in ["[", r#"{"a":1,}"#, &"[".repeat(128)] {
        assert!(data::json(s, true, &stop).is_err())
    }
    let xml = r#"<x:r xmlns:x="urn:t">hello <x:b/>!<![CDATA[<>]]></x:r>"#;
    assert_eq!(data::xml(xml, &stop).unwrap(), xml);
    assert!(
        data::xml("<a><b/></a>", &stop)
            .unwrap()
            .contains("\n  <b/>")
    );
    for x in ["<x>", "<!DOCTYPE r><r/>", "<r>&missing;</r>"] {
        assert!(data::xml(x, &stop).is_err())
    }
    assert!(data::json(s, false, &AtomicBool::new(true)).is_err());
}
#[test]
fn typed_cbor_hex_and_endian() {
    let stop = AtomicBool::new(false);
    for hex in ["0x01, 0x02, 0xFF", "0102ff", "01 02 FF"] {
        assert_eq!(data::hex(hex).unwrap(), [1, 2, 255])
    }
    for bad in ["0x", "0", "0xGH", "1f 0"] {
        assert!(data::hex(bad).is_err())
    }
    assert!(data::inspect(&[1, 2], true).contains("u16 513"));
    assert!(data::inspect(&[1, 2], false).contains("u16 258"));
    assert!(!data::inspect(&[1], true).contains("u16"));
    for raw in [
        "A301190CE402F94DA0034300FF80",
        "BF01D82A42FFFF01F7FF",
        "9FF6F5F97C00FF",
        "5F410041FFFF",
        "7F6161FF",
    ] {
        let v = data::hex(raw).unwrap();
        assert!(!data::cbor(&v, false, &stop).unwrap().is_empty())
    }
    for raw in [
        "FF",
        "BF01FF",
        "A1",
        "1B00",
        "5BFFFFFFFFFFFFFFFF",
        "9BFFFFFFFFFFFFFFFF",
        "0102",
        "5F01FF",
    ] {
        assert!(data::cbor(&data::hex(raw).unwrap(), false, &stop).is_err())
    }
    assert!(data::cbor(&[1, 2], true, &stop).is_ok());
}
#[test]
fn native_roundtrips_and_extraction() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("bodies.json");
    let original = include_str!("../fixtures/postman/roundtrip.json");
    for mode in Mode::ALL.into_iter().skip(1) {
        fs::write(&path, original).unwrap();
        let doc = Document::open(&path).unwrap();
        let mut d = doc.entries[0].draft.clone();
        let mut b = body(mode, "{{value}}");
        b.meta = serde_json::json!({"unknown":{"a":1}});
        b.bytes = vec![0x42, 0, 255];
        b.variables = "{}".into();
        if matches!(mode, Mode::Multipart | Mode::Form) {
            b.rows.push(Field {
                meta: serde_json::json!({"description":"preserve","custom":7}),
                ..row("k", "{{value}}")
            });
            if mode == Mode::Multipart {
                b.rows.push(Field {
                    file: true,
                    token: "a".repeat(32),
                    ..row("file", "")
                })
            }
        }
        d.body = Some(Arc::new(b));
        d.tls = Some(Box::default());
        let doc = doc.save(&Edits::from([(0, d)])).unwrap().unwrap();
        let e = &doc.entries[0];
        let opened = e.draft.body.as_ref().unwrap().open().unwrap();
        assert_eq!(opened.mode, mode);
        assert_eq!(opened.meta["unknown"]["a"], 1);
        assert!(
            doc.save(&Edits::from([(0, e.draft.clone())]))
                .unwrap()
                .is_none()
        );
        if let Some(dest) = std::env::var_os("KITE_EXPORT_BODIES") {
            fs::copy(&path, PathBuf::from(dest).join(format!("{mode:?}.json"))).unwrap();
        }
        if matches!(mode, Mode::Hex | Mode::Cbor) {
            let out = tempfile::tempdir().unwrap();
            let before = fs::read(&path).unwrap();
            doc.export_postman(&Edits::new(), out.path()).unwrap();
            assert_eq!(before, fs::read(&path).unwrap());
            assert_eq!(
                fs::read(out.path().join("payload-0001.bin")).unwrap(),
                [0x42, 0, 255]
            );
            if let Some(dest) = std::env::var_os("KITE_EXPORT_BODIES") {
                fs::copy(
                    out.path().join("collection.json"),
                    PathBuf::from(dest).join(format!("export-{mode:?}.json")),
                )
                .unwrap();
            }
        }
    }
}
#[test]
fn ambiguous_payload_fails_closed() {
    for ext in [
        serde_json::json!({"version":1,"base64":"??","format":"hex"}),
        serde_json::json!({"version":2,"base64":"","format":"hex"}),
    ] {
        let b = Body::parse(serde_json::json!({"mode":"file","options":{"packetkite":ext}}));
        assert_eq!(b.mode, Mode::Unsupported);
        assert!(draft("http://127.0.0.1/".into(), b).plan().is_err())
    }
}

#[tokio::test]
async fn explicit_download_and_no_overwrite() {
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("download");
    let (url, job) = server(vec![7; 1 << 20]).await;
    let draft = Draft {
        url,
        ..Default::default()
    };
    let mut plan = draft.plan().unwrap();
    plan.save_to(target.clone());
    let reply = transport::send(plan).await.unwrap();
    job.await.unwrap();
    assert!(reply.saved && reply.spool.is_none());
    assert_eq!(fs::read(&target).unwrap(), vec![7; 1 << 20]);
    let mut plan = draft.plan().unwrap();
    plan.save_to(target);
    assert!(
        transport::send(plan)
            .await
            .unwrap_err()
            .contains("Nothing sent")
    )
}
#[tokio::test]
async fn digest_replays_memory_and_redirect_pauses() {
    use packetkite::document::profile::Auth;
    for digest in [true, false] {
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let mut d = draft(
            format!("http://{}/a", l.local_addr().unwrap()),
            body(Mode::Text, "echo"),
        );
        d.redirects = true;
        if digest {
            d.auth = Some(Box::new(Auth {
                kind: "digest".into(),
                user: "probe".into(),
                secret: "example".into(),
                ..Default::default()
            }))
        }
        let (reply, ()) = tokio::join!(transport::send(d.plan().unwrap()), async {
            for index in 0..=usize::from(digest) {
                let (mut s, _) = l.accept().await.unwrap();
                let mut head = vec![];
                while !head.ends_with(b"\r\n\r\n") {
                    head.push(s.read_u8().await.unwrap())
                }
                let mut bytes = [0; 4];
                s.read_exact(&mut bytes).await.unwrap();
                assert_eq!(&bytes, b"echo");
                let response = if !digest {
                    "307 Temporary Redirect\r\nLocation: /b"
                } else if index == 0 {
                    "401 Unauthorized\r\nWWW-Authenticate: Digest realm=\"test\", nonce=\"synthetic\", qop=\"auth\", algorithm=SHA-256"
                } else {
                    assert!(String::from_utf8_lossy(&head).contains("authorization: Digest"));
                    "200 OK"
                };
                s.write_all(format!("HTTP/1.1 {response}\r\nContent-Length: 0\r\n\r\n").as_bytes())
                    .await
                    .unwrap()
            }
        });
        if digest {
            assert!(reply.unwrap().status.is_success())
        } else {
            assert!(reply.unwrap_err().contains("Redirect paused"))
        }
    }
}

#[test]
fn template_syntax_and_lossless_modes() {
    assert!(data::check_template(r#"{"name":"{{device}}","active":{{enabled}}}"#).is_ok());
    assert!(data::check_template(r#"{"name":{{device}},}"#).is_err());
    assert!(Mode::Text.compatible(Mode::Json) && Mode::Hex.compatible(Mode::Cbor));
    assert!(!Mode::Hex.compatible(Mode::File));
    assert!(data::text(&[255, 254, 0x41, 0], "").unwrap().ends_with('A'));
    assert!(data::text(&[0x80], "").is_err());
    assert_eq!(
        data::xml("<r><x>hello</x></r>", &Default::default()).unwrap(),
        "<r>\n  <x>hello</x>\n</r>"
    );
}

#[tokio::test]
async fn long_text_and_json_replies_keep_the_tail_outside_the_preview() {
    for (mime, edge) in [("application/json", b'"'), ("text/plain", b'x')] {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/line", listener.local_addr().unwrap());
        let size = 10usize << 20;
        let worker = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut headers = Vec::new();
            while !headers.ends_with(b"\r\n\r\n") {
                headers.push(socket.read_u8().await.unwrap());
            }
            socket
                .write_all(
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: {mime}\r\nContent-Length: {size}\r\n\r\n"
                    )
                    .as_bytes(),
                )
                .await
                .unwrap();
            let mut block = vec![b'x'; 65536];
            for index in 0..size / block.len() {
                block[0] = if index == 0 { edge } else { b'x' };
                if index + 1 == size / block.len() {
                    block[65532..].copy_from_slice(&[b'e', b'n', b'd', edge]);
                }
                socket.write_all(&block).await.unwrap();
            }
        });
        let reply = transport::send(
            Draft {
                url,
                ..Default::default()
            }
            .plan()
            .unwrap(),
        )
        .await
        .unwrap();
        worker.await.unwrap();
        assert!(reply.complete());
        assert_eq!(reply.bytes, size as u64);
        assert!(reply.preview.len() <= 512 << 10);
        assert_eq!(
            reply.window(size as u64 - 4, 4).unwrap(),
            [b'e', b'n', b'd', edge]
        );
    }
}

#[tokio::test]
async fn search_counts_wrap_and_privacy_boundary() {
    let mut b = vec![b' '; 1 << 20];
    for i in [16382, 65534, 131070] {
        b[i..i + 4].copy_from_slice(b"Test")
    }
    b[16381] = b'x';
    b[262143..262147].copy_from_slice(&[0, 255, 1, 0]);
    let (url, job) = server(b).await;
    let r = transport::send(
        Draft {
            url,
            ..Default::default()
        }
        .plan()
        .unwrap(),
    )
    .await
    .unwrap();
    job.await.unwrap();
    let stop = AtomicBool::new(false);
    assert_eq!(
        r.matches(b"test", 0, false, false, true, &stop).unwrap(),
        (65534, 1, 2)
    );
    assert_eq!(
        r.matches(b"Test", 0, true, true, true, &stop).unwrap(),
        (131070, 2, 2)
    );
    assert_eq!(
        r.matches(b"Test", 131071, false, true, false, &stop)
            .unwrap(),
        (16382, 1, 3)
    );
    assert!(r.matches(b"test", 0, true, true, true, &stop).is_err());
    assert_eq!(
        r.matches(&[0, 255, 1, 0], 0, false, true, false, &stop)
            .unwrap()
            .0,
        262143
    );
    assert!(r.matches(b" ", 0, false, true, false, &stop).unwrap().2 > 1000000);
    assert!(
        r.matches(b"x", 0, false, true, false, &AtomicBool::new(true))
            .is_err()
    );
    let mut b = vec![b'x'; 1 << 20];
    b[524283..524291].copy_from_slice(b"password");
    let (url, job) = server(b).await;
    let r = transport::send(
        Draft {
            url,
            ..Default::default()
        }
        .plan()
        .unwrap(),
    )
    .await
    .unwrap();
    job.await.unwrap();
    assert!(r.sensitive && r.spool.is_none() && !r.complete());
}
#[tokio::test]
async fn preserved_binary_and_unicode() {
    for source in [
        "\u{feff}e\u{301}🌊\r\n\n\r",
        r#"{"a":1,"a":9007199254740993,"d":0.0000000000000000000123}"#,
    ] {
        let mut b = body(Mode::Text, source);
        let snapshot = Arc::new(b.clone());
        b.mode = Mode::Json;
        let json = serde_json::to_string(&b).unwrap();
        let loaded: Body = serde_json::from_str(&json).unwrap();
        assert_eq!(wire(loaded, vec![], false).await.1, source.as_bytes());
        assert_eq!(snapshot.text, source)
    }
    for bytes in [
        (0..=255).collect::<Vec<u8>>(),
        vec![0xbf, 1, 0x18, 1, 1, 0xc0, 0x60, 255],
        vec![255, 254, 0, 0, 0x3d, 0xd8, 0, 0xde],
    ] {
        let mut b = Body {
            mode: Mode::Hex,
            bytes: bytes.clone(),
            ..Default::default()
        };
        b.mode = Mode::Cbor;
        let saved = serde_json::to_vec(&b).unwrap();
        let loaded = serde_json::from_slice(&saved).unwrap();
        assert_eq!(wire(loaded, vec![], false).await.1, bytes)
    }
}

#[test]
fn beta3_lazy_disabled_body_has_no_redirect_warning() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("disabled.json");
    for disabled in [true, false] {
        let mut v: serde_json::Value =
            serde_json::from_str(include_str!("../fixtures/postman/mixed.json")).unwrap();
        v["item"][0]["request"]["body"] =
            serde_json::json!({"mode":"raw","raw":"payload","disabled":disabled});
        fs::write(&path, v.to_string()).unwrap();
        let doc = Document::open(&path).unwrap();
        let d = &doc.entries[0].draft;
        assert!(d.body.as_ref().unwrap().lazy.is_some());
        assert_eq!(d.has_active_body(), !disabled);
    }
}
