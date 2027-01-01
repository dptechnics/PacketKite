//! Independent, loopback-only peers. No application frame encoder on the server.
use aws_lc_rs::digest::{SHA1_FOR_LEGACY_USE_ONLY, digest};
use base64::{Engine, engine::general_purpose::STANDARD};
use packetkite::{
    access::{Operation, SharedJar},
    document::{
        Document, Edits,
        structure::{self, Change, Snapshot},
    },
    request::Draft,
    transport,
    ws::{self, Config, Message},
};
use std::{fs, sync::Arc, time::Duration};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
    time::timeout,
};
const DATA: &[u8] = include_bytes!("../fixtures/binary/read-devices.bin");
#[test]
fn mixed_round_trip_and_export() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("a.json");
    let original = include_str!("../fixtures/postman/mixed.json");
    fs::write(&path, original).unwrap();
    let doc = Document::open(&path).unwrap();
    assert_eq!(doc.entries.len(), 2);
    let mut d = doc.entries[1].draft.clone();
    assert!(d.plan().is_err());
    let c = d.socket.as_mut().unwrap();
    assert_eq!(c.messages[0].payload(c).unwrap().1, DATA);
    assert!(c.reconnect && c.scroll && !c.controls);
    assert_eq!(c.interval_ms, 1000);
    assert!(doc.save(&Edits::new()).unwrap().is_none());
    assert_eq!(fs::read_to_string(&path).unwrap(), original);
    c.messages[0].on_connect = true;
    d.url = "ws://{{host}}/events".into();
    let doc = doc.save(&Edits::from([(1, d)])).unwrap().unwrap();
    let mut snap = Snapshot(Arc::new(doc), Edits::new());
    for change in [
        Change::Transfer {
            from: vec![1],
            parent: vec![],
            at: 0,
            copy: false,
        },
        Change::Rename(vec![0], "Feed".into()),
        Change::Insert(vec![], "Folder".into(), None),
        Change::Transfer {
            from: vec![0],
            parent: vec![2],
            at: 0,
            copy: true,
        },
        Change::Insert(vec![2], "Second".into(), Some(ws::draft())),
    ] {
        let mut rev = structure::commit(&snap, None, &change).unwrap();
        snap.0 = Arc::new(rev.remove(0).doc)
    }
    let doc = Document::open(&path).unwrap();
    assert_eq!(doc.entries.len(), 4);
    assert_eq!(doc.entries[0].name, "Feed");
    assert_eq!(doc.entries[1].name, "Login");
    let c = doc.entries[2].draft.socket.as_ref().unwrap();
    assert!(c.messages[0].on_connect);
    assert_eq!(c.messages[0].payload(c).unwrap().1, DATA);
    let raw = fs::read_to_string(&path).unwrap();
    assert!(!raw.contains("__packetkite_virtual_ws"));
    let export = tempfile::tempdir().unwrap();
    doc.export_postman(&Edits::new(), export.path()).unwrap();
    if std::env::var_os("KITE_CHECK_EXPORTS").is_some() {
        assert!(
            std::process::Command::new("python")
                .args(["-B", "offline/check_postman.py"])
                .arg(export.path().join("collection.json"))
                .arg(&path)
                .status()
                .unwrap()
                .success()
        );
    }
    let file = export.path().join("collection.json");
    assert_eq!(Document::open(&file).unwrap().entries.len(), 1);
    assert!(!fs::read_to_string(file).unwrap().contains("websockets"));
    assert_eq!(fs::read_to_string(&path).unwrap(), raw);
    fs::write(&path, "outside").unwrap();
    assert!(structure::commit(&snap, None, &Change::Delete(vec![0])).is_err());
    assert_eq!(fs::read_to_string(path).unwrap(), "outside");
}
async fn head(s: &mut (impl AsyncReadExt + Unpin)) -> String {
    let mut buf = vec![];
    while !buf.ends_with(b"\r\n\r\n") {
        buf.push(s.read_u8().await.unwrap());
        assert!(buf.len() < 8192)
    }
    String::from_utf8(buf).unwrap()
}
async fn upgrade(s: &mut (impl AsyncReadExt + AsyncWriteExt + Unpin)) -> String {
    let h = head(s).await;
    let key = h
        .lines()
        .find_map(|l| l.strip_prefix("sec-websocket-key: "))
        .unwrap();
    let answer = STANDARD.encode(
        digest(
            &SHA1_FOR_LEGACY_USE_ONLY,
            format!("{key}258EAFA5-E914-47DA-95CA-C5AB0DC85B11").as_bytes(),
        )
        .as_ref(),
    );
    s.write_all(format!("HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {answer}\r\n\r\n").as_bytes()).await.unwrap();
    h
}
async fn receive(s: &mut (impl AsyncReadExt + Unpin), op: u8) -> Vec<u8> {
    assert_eq!(s.read_u8().await.unwrap(), 128 | op);
    let n = s.read_u8().await.unwrap();
    assert!((128..254).contains(&n));
    let mut mask = [0; 4];
    s.read_exact(&mut mask).await.unwrap();
    let mut b = vec![0; (n - 128) as usize];
    s.read_exact(&mut b).await.unwrap();
    for (i, v) in b.iter_mut().enumerate() {
        *v ^= mask[i % 4]
    }
    b
}
async fn send(s: &mut (impl AsyncWriteExt + Unpin), op: u8, b: &[u8]) {
    assert!(b.len() <= 125);
    s.write_all(&[op, b.len() as u8]).await.unwrap();
    s.write_all(b).await.unwrap()
}
fn plan(l: &TcpListener) -> packetkite::request::Plan {
    Draft {
        url: format!("http://{}/", l.local_addr().unwrap()),
        ..Default::default()
    }
    .plan()
    .unwrap()
}
fn message(data: &str, on_connect: bool, on_reconnect: bool) -> Message {
    Message {
        data: data.into(),
        on_connect,
        on_reconnect,
        ..Default::default()
    }
}
#[tokio::test]
async fn recover_and_stop() {
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let p = plan(&l);
    let c = Config {
        interval_ms: 100,
        messages: vec![
            message("Subscribe", true, true),
            message("Hello", true, false),
            message("Update", false, false),
        ],
        ..Default::default()
    };
    let (tx, session) = ws::channel(|_| {});
    let task = tokio::spawn(session.run(p, c));
    timeout(Duration::from_secs(5), async {
        for i in 0..4 {
            let (mut s, _) = l.accept().await.unwrap();
            if i == 1 || i == 2 {
                head(&mut s).await;
                s.write_all(b"HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\n\r\n")
                    .await
                    .unwrap();
                continue;
            }
            upgrade(&mut s).await;
            assert_eq!(receive(&mut s, 1).await, b"Subscribe");
            if i == 0 {
                assert_eq!(receive(&mut s, 1).await, b"Hello")
            }
            send(&mut s, 137, b"?").await;
            assert_eq!(receive(&mut s, 10).await, b"?");
        }
        tokio::time::sleep(Duration::from_millis(30)).await;
        tx.disconnect();
        assert_eq!(task.await.unwrap(), "Disconnected");
        assert!(
            timeout(Duration::from_millis(180), l.accept())
                .await
                .is_err()
        );
    })
    .await
    .unwrap()
}
#[tokio::test]
async fn beta3_auth_rejection_pauses_without_body() {
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let p = plan(&l);
    let (_tx, session) = ws::channel(|_| {});
    let task = tokio::spawn(session.run(p, Config::default()));
    let (mut s, _) = l.accept().await.unwrap();
    head(&mut s).await;
    s.write_all(b"HTTP/1.1 401 Unauthorized\r\nContent-Length: 7\r\n\r\nexpired")
        .await
        .unwrap();
    let result = timeout(Duration::from_secs(2), task)
        .await
        .unwrap()
        .unwrap();
    assert!(
        result.starts_with("Paused") && result.contains("HTTP 401") && !result.contains("expired"),
        "{result}"
    )
}
#[tokio::test]
async fn socket_io_controls_ack_and_attachment() {
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let c = Config {
        protocol: "socket.io".into(),
        namespace: "/chat".into(),
        messages: vec![Message {
            ack: true,
            attachment: "00 FF".into(),
            ..message("[]", true, false)
        }],
        ..Default::default()
    };
    let mut d = ws::draft();
    d.url = format!("ws://{}", l.local_addr().unwrap());
    let p = c.handshake(&d).unwrap().plan().unwrap();
    let (tx, session) = ws::channel(|_| {});
    let task = tokio::spawn(session.run(p, c));
    timeout(Duration::from_secs(4), async {
        let (mut s, _) = l.accept().await.unwrap();
        assert!(
            upgrade(&mut s)
                .await
                .contains("/socket.io/?EIO=4&transport=websocket")
        );
        send(
            &mut s,
            129,
            br#"0{"sid":"x","pingInterval":2000,"pingTimeout":1000}"#,
        )
        .await;
        assert_eq!(receive(&mut s, 1).await, b"40/chat,");
        send(&mut s, 129, b"2").await;
        assert_eq!(receive(&mut s, 1).await, b"3");
        send(&mut s, 129, br#"40/chat,{"sid":"accepted"}"#).await;
        assert_eq!(
            receive(&mut s, 1).await,
            br#"451-/chat,1["message",{"_placeholder":true,"num":0}]"#
        );
        assert_eq!(receive(&mut s, 2).await, [0, 255]);
        send(&mut s, 129, b"43/chat,1[]").await;
        send(&mut s, 129, br#"42/chat,8["question"]"#).await;
        send(&mut s, 129, b"2").await;
        assert_eq!(receive(&mut s, 1).await, b"3");
        tx.send
            .send(Message {
                reply_id: Some(8),
                data: "[]".into(),
                ..Default::default()
            })
            .await
            .unwrap();
        assert_eq!(receive(&mut s, 1).await, b"43/chat,8[]");
        send(&mut s, 129, b"2").await;
        assert_eq!(receive(&mut s, 1).await, b"3");
        tx.disconnect();
        assert_eq!(receive(&mut s, 8).await, 1000u16.to_be_bytes());
        send(&mut s, 136, &[]).await;
        assert_eq!(task.await.unwrap(), "Disconnected");
    })
    .await
    .unwrap()
}
#[tokio::test]
async fn https_cookie_wss_echo_and_isolation() {
    let identity = rcgen::generate_simple_self_signed(vec!["127.0.0.1".into()]).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("lab.der");
    fs::write(&path, identity.cert.der()).unwrap();
    let key = rustls::pki_types::PrivatePkcs8KeyDer::from(identity.signing_key.serialize_der());
    let mut config = rustls::ServerConfig::builder_with_provider(
        rustls::crypto::aws_lc_rs::default_provider().into(),
    )
    .with_safe_default_protocol_versions()
    .unwrap()
    .with_no_client_auth()
    .with_single_cert(vec![identity.cert.der().clone()], key.into())
    .unwrap();
    config.alpn_protocols = vec![b"http/1.1".to_vec()];
    let accept = tokio_rustls::TlsAcceptor::from(Arc::new(config));
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("https://{}", l.local_addr().unwrap());
    let peer = tokio::spawn(async move {
        for i in 0..3 {
            let mut s = accept.accept(l.accept().await.unwrap().0).await.unwrap();
            if i == 0 {
                head(&mut s).await;
                s.write_all(b"HTTP/1.1 200 OK\r\nSet-Cookie: lab=yes; Secure; Path=/events\r\nContent-Length: 2\r\n\r\nok").await.unwrap();
                continue;
            }
            let h = upgrade(&mut s).await;
            assert_eq!(h.contains("cookie: lab=yes"), i == 1);
            let b = receive(&mut s, 2).await;
            assert_eq!(b, DATA);
            send(&mut s, 2, &b[..4]).await;
            send(&mut s, 128, &b[4..]).await;
            send(&mut s, 136, &1000u16.to_be_bytes()).await;
            assert_eq!(receive(&mut s, 8).await, 1000u16.to_be_bytes())
        }
    });
    let prepare = |route: &str, jar: SharedJar| {
        let d = Draft {
            url: format!("{origin}/{route}"),
            tls: Some(Box::new(packetkite::tls::Policy {
                ca: Some("lab".into()),
                ..Default::default()
            })),
            ..Default::default()
        };
        let mut p = Operation::prepare(&d, &Default::default(), &[])
            .unwrap()
            .finish(&Default::default(), Some(jar))
            .unwrap();
        p.bind_tls(
            origin.clone(),
            packetkite::tls::Files {
                ca: Some(path.clone()),
                ..Default::default()
            },
            Default::default(),
            None,
        );
        p
    };
    let jar = SharedJar::default();
    transport::send(prepare("login", jar.clone()))
        .await
        .unwrap();
    for j in [jar, SharedJar::default()] {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let (_ch, session) = ws::channel(move |e| {
            if e.label == "Received" {
                tx.send(e.bytes).unwrap()
            }
        });
        let c = Config {
            reconnect: false,
            messages: vec![Message {
                kind: "hex".into(),
                ..message(&ws::hex(DATA), true, false)
            }],
            ..Default::default()
        };
        let result = timeout(Duration::from_secs(3), session.run(prepare("events", j), c))
            .await
            .unwrap();
        assert!(result.contains("1000"), "{result}");
        assert_eq!(rx.recv().await.unwrap(), DATA);
    }
    peer.await.unwrap()
}

#[tokio::test]
async fn sustained_raw_echo_and_concurrent_http() {
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let p = plan(&l);
    let get = plan(&l);
    let count = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let received = count.clone();
    let (_tx, session) = ws::channel(move |e| {
        if e.label == "Received" {
            received.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        }
    });
    let c = Config {
        reconnect: false,
        messages: vec![message("hello", true, false)],
        ..Default::default()
    };
    let task = tokio::spawn(session.run(p, c));
    timeout(Duration::from_secs(10), async {
        let (mut s, _) = l.accept().await.unwrap();
        upgrade(&mut s).await;
        let b = receive(&mut s, 1).await;
        assert_eq!(b, b"hello");
        let http = tokio::spawn(transport::send(get));
        let (mut other, _) = l.accept().await.unwrap();
        head(&mut other).await;
        for i in 0..10000 {
            if i == 5000 {
                other
                    .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok")
                    .await
                    .unwrap()
            }
            send(&mut s, 129, &b).await;
        }
        assert_eq!(http.await.unwrap().unwrap().preview, b"ok");
        send(&mut s, 137, b"done").await;
        assert_eq!(receive(&mut s, 10).await, b"done");
        assert_eq!(count.load(std::sync::atomic::Ordering::Relaxed), 10000);
        s.write_all(&[130, 127, 0, 0, 0, 0, 0, 64, 0, 1])
            .await
            .unwrap();
        assert!(task.await.unwrap().contains("exceeds"))
    })
    .await
    .unwrap()
}
#[tokio::test]
async fn rejected_namespace_does_not_trigger() {
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let c = Config {
        protocol: "socket.io".into(),
        messages: vec![message("[]", true, true)],
        ..Default::default()
    };
    let (_tx, session) = ws::channel(|_| {});
    let task = tokio::spawn(session.run(plan(&l), c));
    let (mut s, _) = l.accept().await.unwrap();
    upgrade(&mut s).await;
    send(
        &mut s,
        129,
        br#"0{"sid":"x","pingInterval":2000,"pingTimeout":1000}"#,
    )
    .await;
    assert_eq!(receive(&mut s, 1).await, b"40");
    send(&mut s, 129, br#"44{"message":"forbidden"}"#).await;
    assert!(
        timeout(Duration::from_secs(2), task)
            .await
            .unwrap()
            .unwrap()
            .starts_with("Paused")
    );
    assert!(s.read_u8().await.is_err());
}

#[tokio::test]
async fn retry_budget_and_disabled_reconnect() {
    for (enabled, retries) in [(false, 0), (true, 2)] {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let (_ch, session) = ws::channel(|_| {});
        let cfg = Config {
            attempts: 2,
            interval_ms: 100,
            reconnect: enabled,
            ..Default::default()
        };
        let task = tokio::spawn(session.run(plan(&listener), cfg));
        timeout(Duration::from_secs(5), async {
            let (mut stream, _) = listener.accept().await.unwrap();
            upgrade(&mut stream).await;
            send(&mut stream, 137, b"ready").await;
            assert_eq!(receive(&mut stream, 10).await, b"ready");
            let start = tokio::time::Instant::now();
            drop(stream);
            for _ in 0..retries {
                let (mut retry, _) = listener.accept().await.unwrap();
                head(&mut retry).await;
                retry
                    .write_all(b"HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\n\r\n")
                    .await
                    .unwrap();
            }
            assert!(task.await.unwrap().starts_with("Failed"));
            assert!(start.elapsed() >= Duration::from_millis(100 * retries));
            assert!(
                timeout(Duration::from_millis(150), listener.accept())
                    .await
                    .is_err()
            );
        })
        .await
        .unwrap()
    }
}

#[test]
fn shared_layout_reuse_detach_and_conflicting_copy() {
    let tmp = tempfile::tempdir().unwrap();
    let create = |name: &str, other: bool| {
        let path = tmp.path().join(name);
        fs::write(&path, include_str!("../fixtures/postman/mixed.json")).unwrap();
        let doc = Document::open(&path).unwrap();
        let mut d = doc.entries[1].draft.clone();
        let c = d.socket.as_mut().unwrap();
        c.layout_ref = "Gateway".into();
        c.layout = ws::layout::gateway();
        c.protocol = "custom".into();
        c.messages[0].values = ws::layout::decode(&c.layout, DATA).unwrap();
        if other {
            c.layout[0].name = "Other".into()
        }
        doc.save(&Edits::from([(1, d)])).unwrap().unwrap()
    };
    let doc = create("first.json", false);
    let transfer = Change::Transfer {
        from: vec![1],
        parent: vec![],
        at: 2,
        copy: true,
    };
    let snap = Snapshot(Arc::new(doc), Edits::new());
    let other = Snapshot(Arc::new(create("second.json", true)), Edits::new());
    assert!(structure::commit(&snap, Some(&other), &transfer).is_err());
    let doc = structure::commit(&snap, None, &transfer)
        .unwrap()
        .remove(0)
        .doc;
    let disk: serde_json::Value = serde_json::from_slice(&fs::read(&doc.path).unwrap()).unwrap();
    assert_eq!(
        disk["packetkite"]["layouts"]["Gateway"]
            .as_array()
            .unwrap()
            .len(),
        8
    );
    for (i, s) in disk["packetkite"]["websockets"]
        .as_array()
        .unwrap()
        .iter()
        .enumerate()
    {
        assert_eq!(s["layoutRef"], "Gateway");
        assert!(s.get("layout").is_none());
        let c = doc.entries[i + 1].draft.socket.as_ref().unwrap();
        assert_eq!(c.messages[0].payload(c).unwrap().1, DATA);
    }
    let mut d = doc.entries[1].draft.clone();
    d.socket.as_mut().unwrap().layout_ref.clear();
    let doc = doc.save(&Edits::from([(1, d)])).unwrap().unwrap();
    assert!(
        doc.entries[1]
            .draft
            .socket
            .as_ref()
            .unwrap()
            .layout_ref
            .is_empty()
    );
    assert_eq!(
        doc.entries[2].draft.socket.as_ref().unwrap().layout_ref,
        "Gateway"
    );
    let out = tempfile::tempdir().unwrap();
    doc.export_postman(&Edits::new(), out.path()).unwrap();
    assert!(
        !fs::read_to_string(out.path().join("collection.json"))
            .unwrap()
            .contains("layouts")
    );
}

#[tokio::test]
#[ignore = "requires Node and Socket.IO 4 on NODE_PATH"]
async fn external_socket_io_peer() {
    use std::{
        io::{BufRead, BufReader},
        process::{Command, Stdio},
    };
    let mut node = Command::new("node")
        .arg("tools/socketio_peer.cjs")
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut lines = BufReader::new(node.stdout.take().unwrap()).lines();
    let port: u16 = lines.next().unwrap().unwrap().parse().unwrap();
    let config = Config {
        protocol: "socket.io".into(),
        namespace: "/chat".into(),
        messages: vec![Message {
            ack: true,
            attachment: "00 FF".into(),
            ..message("[]", true, false)
        }],
        ..Default::default()
    };
    let mut draft = ws::draft();
    draft.url = format!("ws://127.0.0.1:{port}");
    let plan = config.handshake(&draft).unwrap().plan().unwrap();
    let (tx, session) = ws::channel(|_| {});
    let task = tokio::spawn(session.run(plan, config));
    let result = tokio::task::spawn_blocking(move || {
        let status = node.wait().unwrap();
        (status, lines.next())
    })
    .await
    .unwrap();
    tx.disconnect();
    timeout(Duration::from_secs(5), task)
        .await
        .unwrap()
        .unwrap();
    assert!(result.0.success());
    assert_eq!(result.1.unwrap().unwrap(), "ok");
}

#[test]
fn beta3_nested_shared_layout_preserves_envelope() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("mixed.json");
    let mut root: serde_json::Value =
        serde_json::from_str(include_str!("../fixtures/postman/mixed.json")).unwrap();
    let ext = root.as_object_mut().unwrap().remove("packetkite").unwrap();
    root["item"] = serde_json::json!([{"name":"Folder","item":root["item"],"packetkite":ext}]);
    for (before, after) in [("", "\n"), ("\u{feff} \n", "\r\n  "), ("  ", "")] {
        fs::write(&path, format!("{before}{root}{after}")).unwrap();
        let doc = Document::open(&path).unwrap();
        let mut d = doc.entries[1].draft.clone();
        let c = d.socket.as_mut().unwrap();
        c.layout_ref = "Gateway".into();
        c.layout = ws::layout::gateway();
        c.protocol = "custom".into();
        c.messages[0].values = ws::layout::decode(&c.layout, DATA).unwrap();
        doc.save(&Edits::from([(1, d)])).unwrap().unwrap();
        let s = fs::read_to_string(&path).unwrap();
        assert!(s.starts_with(&format!("{before}{{")) && s.ends_with(&format!("}}{after}")));
        let doc = Document::open(&path).unwrap();
        let c = doc.entries[1].draft.socket.as_ref().unwrap();
        assert_eq!(c.layout_ref, "Gateway");
        assert_eq!(c.messages[0].payload(c).unwrap().1, DATA);
    }
}

#[tokio::test]
async fn beta3_engine_close_stops_unlimited_reconnect() {
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let c = Config {
        protocol: "socket.io".into(),
        reconnect: true,
        attempts: 0,
        interval_ms: 100,
        ..Default::default()
    };
    let (_tx, session) = ws::channel(|_| {});
    let task = tokio::spawn(session.run(plan(&l), c));
    timeout(Duration::from_secs(3), async {
        let (mut s, _) = l.accept().await.unwrap();
        upgrade(&mut s).await;
        send(
            &mut s,
            129,
            br#"0{"sid":"x","pingInterval":2000,"pingTimeout":1000}"#,
        )
        .await;
        assert_eq!(receive(&mut s, 1).await, b"40");
        send(&mut s, 129, br#"40{"sid":"ok"}"#).await;
        send(&mut s, 129, b"1").await;
        tokio::select! {
            result=task=>assert_eq!(result.unwrap(),"Disconnected"),
            _=l.accept()=>panic!("reconnected after CLOSE")
        }
    })
    .await
    .unwrap()
}

#[tokio::test]
async fn beta3_inactive_socket_body_and_private_upgrade() {
    use packetkite::body::{Body, Mode};
    for (disabled, mode) in [(true, Mode::Text), (false, Mode::None)] {
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let mut d = ws::draft();
        d.url = format!("ws://{}", l.local_addr().unwrap());
        d.body = Some(Arc::new(Body {
            disabled,
            mode,
            text: "unused".into(),
            ..Default::default()
        }));
        let p = Config::default().handshake(&d).unwrap().plan().unwrap();
        let (_tx, session) = ws::channel(|_| {});
        let task = tokio::spawn(session.run(p, Config::default()));
        let (mut s, _) = timeout(Duration::from_secs(3), l.accept())
            .await
            .unwrap()
            .unwrap();
        assert!(!head(&mut s).await.contains("unused"));
        s.write_all(
            b"HTTP/1.1 403 Forbidden\r\nSet-Cookie: id=a\r\nContent-Length: 6\r\n\r\nsecret",
        )
        .await
        .unwrap();
        let result = timeout(Duration::from_secs(2), task)
            .await
            .unwrap()
            .unwrap();
        assert!(
            result.starts_with("Paused")
                && result.contains("HTTP 403")
                && !result.contains("secret")
        );
    }
}
