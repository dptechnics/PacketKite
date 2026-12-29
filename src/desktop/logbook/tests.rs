use super::*;
use packetkite::{
    request::{Draft, Header},
    transport,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

async fn server(bytes: Vec<u8>, headers: &'static str) -> Draft {
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/sample", l.local_addr().unwrap());
    tokio::spawn(async move {
        let (mut s, _) = l.accept().await.unwrap();
        let mut buf = [0; 4096];
        assert!(s.read(&mut buf).await.unwrap() > 0);
        let head = format!(
            "HTTP/1.1 200 OK\r\n{headers}Content-Length: {}\r\nConnection: close\r\n\r\n",
            bytes.len()
        );
        s.write_all(head.as_bytes()).await.unwrap();
        s.write_all(&bytes).await.unwrap();
    });
    Draft {
        url,
        ..Default::default()
    }
}
fn on() -> PanelState {
    PanelState {
        keep: true,
        ..Default::default()
    }
}
fn begin(p: &mut PanelState, plan: &Plan) -> Recording {
    p.ticket()
        .unwrap()
        .begin(plan, &Context::default())
        .unwrap()
}
async fn roundtrip(p: &mut PanelState, d: Draft) -> Reply {
    let plan = d.plan().unwrap();
    let record = begin(p, &plan);
    let result = transport::send(plan).await;
    record.finish(&result).await;
    result.unwrap()
}
fn export(p: &PanelState) -> String {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("session.har");
    har::write(&path, &p.rows).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(har::write(&path, &[]).is_err());
    assert_eq!(text, std::fs::read_to_string(&path).unwrap());
    text
}
#[tokio::test]
async fn isolation_order_switch_clear_and_har() {
    let mut a = PanelState::default();
    let mut b = PanelState::default();
    assert!(a.ticket().is_none());
    a.keep = true;
    let first = server(b"first".to_vec(), "").await.plan().unwrap();
    let handle = begin(&mut a, &first);
    let mut second = server(vec![255, 0], "").await;
    second.url.push_str("/two");
    roundtrip(&mut a, second).await;
    a.keep = false;
    assert!(b.ticket().is_none() && a.ticket().is_none());
    handle.finish(&transport::send(first).await).await;
    let data: serde_json::Value = serde_json::from_str(&export(&a)).unwrap();
    let log = &data["log"];
    assert_eq!(log["version"], "1.2");
    let rows = log["entries"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0]["response"]["content"]["text"], "first");
    assert_eq!(rows[1]["response"]["content"]["text"], "/wA=");
    assert_eq!(rows[1]["response"]["content"]["encoding"], "base64");
    assert!(har::inspect(&a.rows[0], 0).unwrap().contains("first"));
    a.keep = true;
    let late = server(b"late".to_vec(), "").await.plan().unwrap();
    let handle = begin(&mut a, &late);
    let waiting = a.ticket().unwrap();
    a.clear();
    assert!(waiting.begin(&late, &Context::default()).is_none());
    handle.finish(&transport::send(late).await).await;
    assert!(a.keep && a.rows.is_empty());
}
#[tokio::test]
async fn private_headers_query_echo_and_error_never_reach_har() {
    let mut p = on();
    for variant in 0..4 {
        let mut d = server(
            b"canary".to_vec(),
            if variant == 0 {
                "Set-Cookie: id=canary\r\n"
            } else {
                ""
            },
        )
        .await;
        match variant {
            1 => d.url.push_str("?random=canary"),
            2 | 3 => d.headers.push(Header {
                key: if variant == 2 {
                    "Authorization"
                } else {
                    "Cookie"
                }
                .into(),
                value: "canary".into(),
                disabled: false,
            }),
            _ => {}
        }
        roundtrip(&mut p, d).await;
    }
    let plan = Draft {
        url: "http://127.0.0.1/".into(),
        ..Default::default()
    }
    .plan()
    .unwrap();
    begin(&mut p, &plan).finish(&Err("canary".into())).await;
    drop(begin(&mut p, &plan));
    let text = export(&p);
    assert!(!text.contains("canary"));
    assert!(text.contains("Cancelled") && text.contains("HTTP request failed"));
    assert_eq!(text.matches("Omitted for privacy").count(), 4);
}
#[tokio::test]
async fn shared_spool_survives_clear_and_tab_replacement() {
    let mut p = on();
    let r = roundtrip(&mut p, server(vec![65; 700000], "").await).await;
    let spool = r.spool.as_ref().unwrap();
    assert_eq!(Arc::strong_count(spool), 2);
    assert!(export(&p).contains("base64"));
    assert!(har::inspect(&p.rows[0], 696320).unwrap().contains("AAAA"));
    p.clear();
    assert_eq!(Arc::strong_count(spool), 1);
    assert_eq!(r.window(699999, 1).unwrap(), b"A");
    let r = roundtrip(&mut p, server(vec![66; 700000], "").await).await;
    let weak = Arc::downgrade(r.spool.as_ref().unwrap());
    drop(r);
    assert!(har::inspect(&p.rows[0], 0).unwrap().contains("BBBBB"));
    drop(p);
    assert!(weak.upgrade().is_none());
}
#[test]
fn explicit_limit_no_silent_eviction() {
    let mut p = on();
    let tickets: Vec<_> = (0..LIMIT).map(|_| p.ticket().unwrap()).collect();
    assert!(p.ticket().is_none() && !p.keep && !p.notice.is_empty());
    assert_eq!(tickets.len(), p.rows.len());
}

#[tokio::test]
async fn two_tabs_one_window_and_a_second_window() {
    use crate::desktop::{
        Desktop, Tab, style,
        tests::{choose, draw},
    };
    let mut a = Desktop::default();
    let mut b = Desktop::new(a.shared.clone());
    let ctx = Context::default();
    let other = Context::default();
    style::setup(&ctx);
    style::setup(&other);
    choose(&ctx, &mut a, "Keep log");
    a.tabs.push(Tab::temporary());
    for i in 0..3 {
        let (app, c, index) = if i == 2 {
            (&mut b, &other, 0)
        } else {
            (&mut a, &ctx, i)
        };
        app.current = index;
        app.tabs[index].draft = server(b"accepted".to_vec(), "").await;
        choose(c, app, "     Send");
        tokio::time::timeout(std::time::Duration::from_secs(5), async {
            while app.tabs[index].reply.is_none() {
                draw(c, app, vec![]);
                tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            }
        })
        .await
        .unwrap();
        assert_eq!(
            app.tabs[index]
                .reply
                .as_ref()
                .unwrap()
                .as_ref()
                .unwrap()
                .preview,
            b"accepted"
        );
    }
    assert!(b.logbook.rows.is_empty());
    assert_eq!(a.logbook.rows.len(), 2);
    let unchanged = a.tabs[1].draft.url.clone();
    a.logbook.inspect(&ctx, a.logbook.rows[0].clone());
    assert_eq!(a.tabs[1].draft.url, unchanged);
    choose(&ctx, &mut a, "Clear log");
    assert!(a.logbook.keep && a.logbook.rows.is_empty());
    assert!(a.tabs.iter().all(|t| t.reply.is_some()));
    b.logbook.keep = true;
    roundtrip(&mut b.logbook, server(b"other".to_vec(), "").await).await;
    a.logbook.clear();
    drop(a);
    assert!(export(&b.logbook).contains("other"));
}

#[tokio::test]
async fn export_controls_and_inflight_snapshot() {
    let mut p = on();
    roundtrip(&mut p, server(vec![], "").await).await;
    roundtrip(
        &mut p,
        server(vec![0, 255, 1], "Content-Type: application/cbor\r\n").await,
    )
    .await;
    let mut r = transport::send(server(vec![65; 32], "").await.plan().unwrap())
        .await
        .unwrap();
    let plan = Draft {
        url: "http://127.0.0.1/test".into(),
        ..Default::default()
    }
    .plan()
    .unwrap();
    r.preview.truncate(8);
    begin(&mut p, &plan).finish(&Ok(r)).await;
    begin(&mut p, &plan)
        .finish(&Err("secret Canary928".into()))
        .await;
    drop(begin(&mut p, &plan));
    begin(&mut p, &plan)
        .finish(&Err("Timed out waiting for response".into()))
        .await;
    roundtrip(&mut p, server(vec![66; 9000], "").await).await;
    assert!(har::inspect(&p.rows[1], 0).unwrap().contains("00 FF 01"));
    let snapshot = p.rows.clone();
    let late = begin(&mut p, &plan);
    p.inspect(&Context::default(), p.rows[1].clone());
    p.clear();
    drop(late);
    assert!(p.reading.is_none() && p.selected.is_none() && p.rows.is_empty());
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join("export.har");
    assert!(har::write(&file.join("missing/dest"), &snapshot).is_err());
    har::write(&file, &snapshot).unwrap();
    let data = std::fs::read_to_string(&file).unwrap();
    assert!(data.contains("Truncated retained body") && !data.contains("Canary928"));
    if let Some(dir) = std::env::var_os("KITE_HAR_DIR") {
        har::write(
            &std::path::PathBuf::from(dir).join("controls.har"),
            &snapshot,
        )
        .unwrap();
    }
}

#[tokio::test]
async fn privacy_path_api_key_echo_and_late_marker() {
    let mut p = on();
    for suffix in [
        "/%61uth/Canary928",
        "/api-key/Canary928",
        "?key=Canary928&tag=Canary928",
    ] {
        let mut d = server(b"Canary928".to_vec(), "").await;
        d.url.push_str(suffix);
        roundtrip(&mut p, d).await;
    }
    for key in ["X-Key", "Proxy-Authorization", "X-API-Key", "X-Custom"] {
        let mut d = server(b"Canary928".to_vec(), "").await;
        d.headers.push(Header {
            key: key.into(),
            value: "Canary928".into(),
            disabled: false,
        });
        roundtrip(&mut p, d).await;
    }
    let mut bytes = vec![b'a'; 700000];
    bytes.extend_from_slice(b"Bearer Canary928");
    let reply = roundtrip(&mut p, server(bytes, "").await).await;
    assert!(reply.sensitive && reply.spool.is_none());
    for slot in &p.rows {
        assert!(!har::inspect(slot, 0).unwrap().contains("Canary928"));
    }
    assert!(!export(&p).contains("Canary928"));
}

#[tokio::test]
async fn switches_cycles_and_released_ranges() {
    let mut p = PanelState::default();
    for _ in 0..5 {
        let d = server(b"off".to_vec(), "").await;
        assert!(p.ticket().is_none());
        assert_eq!(
            transport::send(d.plan().unwrap()).await.unwrap().preview,
            b"off"
        );
    }
    p.keep = true;
    for _ in 0..10 {
        for b in [1, 2] {
            roundtrip(&mut p, server(vec![b], "").await).await;
        }
        p.keep = false;
        assert!(p.ticket().is_none());
        let d = server(vec![3], "").await;
        transport::send(d.plan().unwrap()).await.unwrap();
        assert_eq!(p.rows.len(), 2);
        p.keep = true;
        roundtrip(&mut p, server(vec![4], "").await).await;
        assert_eq!(p.rows.len(), 3);
        let body = p.rows[0]
            .entry
            .get()
            .unwrap()
            .result
            .get()
            .unwrap()
            .reply
            .as_ref()
            .unwrap()
            .body
            .as_ref()
            .unwrap();
        let weak = Arc::downgrade(body);
        p.clear();
        assert!(weak.upgrade().is_none());
    }
}

#[tokio::test]
async fn cancel_during_headers_or_body_and_drop_tab() {
    use crate::desktop::Tab;
    for partial in [false, true] {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let mut p = on();
        let mut t = Tab::temporary();
        t.draft.url = format!("http://{}/", listener.local_addr().unwrap());
        t.recording = p.ticket();
        t.dispatch(&Context::default(), None);
        let (mut socket, _) = listener.accept().await.unwrap();
        let mut buf = [0; 512];
        assert!(socket.read(&mut buf).await.unwrap() > 0);
        if partial {
            socket
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 1000000\r\n\r\npart")
                .await
                .unwrap();
            socket.write_all(&[0x41; 65536]).await.unwrap();
            tokio::time::timeout(std::time::Duration::from_secs(3), async {
                while t.progress.2.load(std::sync::atomic::Ordering::Relaxed) == 0 {
                    tokio::time::sleep(std::time::Duration::from_millis(5)).await;
                }
            })
            .await
            .unwrap();
        }
        drop(t);
        tokio::time::timeout(std::time::Duration::from_secs(3), async {
            while p.rows[0].entry.get().unwrap().result.get().is_none() {
                tokio::time::sleep(std::time::Duration::from_millis(5)).await;
            }
        })
        .await
        .unwrap();
        assert!(export(&p).contains("Cancelled"));
    }
}

#[tokio::test]
async fn redirect_and_interrupted_http_error() {
    let mut p = on();
    for redirect in [true, false] {
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let d = Draft {
            url: format!("http://{}/first", l.local_addr().unwrap()),
            redirects: redirect,
            ..Default::default()
        };
        tokio::spawn(async move {
            for i in 0..=usize::from(redirect) {
                let (mut s, _) = l.accept().await.unwrap();
                let mut buf = [0; 512];
                assert!(s.read(&mut buf).await.unwrap() > 0);
                if redirect && i == 0 {
                    s.write_all(b"HTTP/1.1 302 Found\r\nLocation: /next?key=Canary928\r\nConnection: close\r\nContent-Length: 0\r\n\r\n").await.unwrap();
                } else {
                    s.write_all(b"HTTP/1.1 503 Busy\r\nContent-Length: 40\r\nConnection: close\r\n\r\npartial").await.unwrap();
                    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
                }
            }
        });
        let r = roundtrip(&mut p, d).await;
        assert!(r.interrupted.is_some());
        assert_eq!(r.bytes, 7);
    }
    let raw = export(&p);
    assert!(!raw.contains("Canary928"));
    let data: serde_json::Value = serde_json::from_str(&raw).unwrap();
    let rows = &data["log"]["entries"];
    assert_eq!(rows[0]["response"]["_redirectsFollowed"], 1);
    assert_eq!(rows[1]["response"]["status"], 503);
    assert_eq!(rows[1]["response"]["content"]["text"], "partial");
    assert_eq!(rows[1]["response"]["comment"], "Interrupted transfer");
}

#[tokio::test]
async fn failed_stream_and_cancelled_snapshot_leave_history() {
    struct Fault(std::io::ErrorKind);
    impl std::io::Write for Fault {
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
        fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
            Err(self.0.into())
        }
    }
    let mut p = on();
    roundtrip(&mut p, server(vec![b'x'; 20000], "").await).await;
    for kind in [
        std::io::ErrorKind::StorageFull,
        std::io::ErrorKind::PermissionDenied,
    ] {
        assert_eq!(
            har::test_stream(&mut Fault(kind), &p.rows[0])
                .unwrap_err()
                .kind(),
            kind
        );
    }
    let snapshot = p.rows.clone();
    drop(snapshot);
    assert_eq!(p.rows.len(), 1);
    assert!(export(&p).contains("base64"));
}
