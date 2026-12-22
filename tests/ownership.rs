//! Profile a prebuilt template independently from fixture construction.
use packetkite::body::{Body, data};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};
#[test]
#[ignore = "run with tools/payload_windows.py and synthetic files"]
fn ownership() {
    for case in [
        "json1", "json10", "json50", "text10", "text50", "xml10", "many", "hex10",
    ] {
        let path = format!(".local/ownership/{case}");
        let n = std::fs::metadata(&path).unwrap().len();
        let mut t = Instant::now();
        let mut mark = |name: &str| {
            println!("SAMPLE,{name},{n},{}", t.elapsed().as_micros());
            std::thread::sleep(Duration::from_millis(45));
            t = Instant::now()
        };
        println!("BEGIN,{case},{n}");
        mark("baseline");
        let raw = std::fs::read_to_string(path).unwrap();
        mark("disk");
        let src = Body::source(&raw);
        drop(raw);
        mark("source");
        let edit = src.open().unwrap();
        mark("open");
        let mut snapshot = Arc::new(edit);
        mark("publish");
        for _ in 0..20 {
            let edit = Arc::get_mut(&mut snapshot).unwrap();
            if !edit.text.is_empty() {
                let mid = edit.text.len() / 2;
                edit.text.replace_range(mid..mid + 1, "x");
            }
            snapshot = Arc::new(std::mem::take(edit));
            std::hint::black_box(&snapshot);
        }
        mark("edits");
        let stop = Default::default();
        let orig = src.open().unwrap();
        mark("reopen");
        if case.starts_with("json") || case == "many" {
            serde_json::from_str::<&serde_json::value::RawValue>(&orig.text).unwrap();
            mark("validate");
            if orig.text.len() <= 16 << 20 {
                for (name, pretty) in [("pretty", true), ("minify", false)] {
                    let formatted = data::json(&orig.text, pretty, &stop).unwrap();
                    mark(name);
                    drop(formatted);
                }
            }
        }
        let buffer = serde_json::to_vec(&orig).unwrap();
        mark("serialize");
        drop((snapshot, src, orig, buffer));
        mark("closed");
    }
}

#[tokio::test]
#[ignore = "standalone release phase measurements"]
async fn phases() {
    use packetkite::{
        access::Operation,
        document::{
            Document, Edits,
            profile::{Profile, Variable},
        },
        request::Draft,
        transport,
    };
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpListener,
    };
    let size = 10 << 20;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("sample.json");
    std::fs::write(&path, include_bytes!("../fixtures/postman/roundtrip.json")).unwrap();
    let mut t = Instant::now();
    let mut mark = |name: &str| {
        println!("SAMPLE,{name},{size},{}", t.elapsed().as_micros());
        std::thread::sleep(Duration::from_millis(45));
        t = Instant::now()
    };
    println!("BEGIN,workflow,{size}");
    mark("baseline");
    let mut xml = String::with_capacity(size + 7);
    xml.push_str("<a>");
    xml.extend(std::iter::repeat_n('x', size));
    xml.push_str("</a>");
    mark("generate-xml");
    assert!(data::validate_xml(&xml, &Default::default()).is_err());
    drop(xml);
    mark("xml-limit");
    let xml = format!("<a>{}</a>", "v".repeat(1 << 20));
    data::validate_xml(&xml, &Default::default()).unwrap();
    mark("xml-validate-1m");
    let formatted = data::xml(&xml, &Default::default()).unwrap();
    mark("xml-format-1m");
    drop((xml, formatted));
    let src = std::fs::read_to_string(".local/ownership/json10").unwrap();
    let b: Body = serde_json::from_str(&src).unwrap();
    drop(src);
    mark("read-body");
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let mut d = Draft {
        url: format!("http://{}/", listener.local_addr().unwrap()),
        method: "POST".into(),
        body: Some(Arc::new(b)),
        ..Default::default()
    };
    let plan = d.plan().unwrap();
    mark("http-plan");
    let (reply, ()) = tokio::join!(transport::send(plan), async {
        let (mut sock, _) = listener.accept().await.unwrap();
        let mut h = vec![];
        while !h.ends_with(b"\r\n\r\n") {
            h.push(sock.read_u8().await.unwrap())
        }
        assert_eq!(sock.read_u8().await.unwrap(), 34);
        let mut buf = vec![0; 65536];
        for _ in 0..size / 65536 {
            sock.read_exact(&mut buf).await.unwrap();
            assert!(buf.iter().all(|&b| b == b'x'))
        }
        assert_eq!(sock.read_u8().await.unwrap(), 34);
        sock.write_all(b"HTTP/1.1 204 No Content\r\n\r\n")
            .await
            .unwrap()
    });
    assert!(reply.unwrap().complete());
    mark("http-send");
    let doc = Document::open(&path).unwrap();
    let mut draft = doc.entries[0].draft.clone();
    draft.body = d.body.clone();
    let saved = doc.save(&Edits::from([(0, draft)])).unwrap().unwrap();
    mark("collection-save");
    drop((doc, saved));
    mark("collection-close");
    for _ in 0..5 {
        let doc = Document::open(&path).unwrap();
        let value = doc.entries[0].draft.body.as_ref().unwrap().open().unwrap();
        assert_eq!(value.text.len(), size + 2);
        assert_eq!(
            data::json(&value.text, true, &Default::default()).unwrap(),
            value.text
        );
    }
    mark("five-open-format-close");
    let mut profile = Profile::default();
    profile.variables.push(Variable {
        name: "site".into(),
        value: "west".into(),
        ..Default::default()
    });
    d.body = Some(Arc::new(Body {
        mode: packetkite::body::Mode::Text,
        text: "{{site}}".repeat(2048),
        ..Default::default()
    }));
    mark("template");
    let op = Operation::prepare(&d, &profile, &[]).unwrap();
    mark("discover");
    let resolved = op.finish(&Default::default(), None).unwrap();
    mark("resolve");
    drop((d, resolved));
    mark("closed")
}
