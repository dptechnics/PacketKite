//! Optimized, isolated loopback probes. Observe this entire process including the fixture.
use packetkite::{
    body::{Body, Field, Mode, data},
    request::Draft,
    transport,
};
use std::{
    io::Write,
    sync::{Arc, atomic::AtomicBool},
    time::{Duration, Instant},
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
};
fn tick(case: &str, n: usize, start: Instant) {
    println!("SAMPLE,{case},{n},{}", start.elapsed().as_micros())
}
fn begin(case: &str, n: usize) {
    println!("BEGIN,{case},{n}");
    std::thread::sleep(Duration::from_millis(45))
}
async fn endpoint(
    n: usize,
    upload: bool,
    multipart: bool,
    stall: bool,
) -> (String, tokio::task::JoinHandle<()>) {
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/stream", l.local_addr().unwrap());
    (
        url,
        tokio::spawn(async move {
            let (mut sock, _) = l.accept().await.unwrap();
            let mut head = vec![];
            while !head.ends_with(b"\r\n\r\n") {
                head.push(sock.read_u8().await.unwrap())
            }
            let buf = vec![0u8; 65536];
            if upload {
                let s = String::from_utf8(head).unwrap();
                let len: usize = s
                    .lines()
                    .find_map(|s| s.strip_prefix("content-length: "))
                    .unwrap()
                    .parse()
                    .unwrap();
                assert!(if multipart {
                    len > n && len < n + 2048
                } else {
                    len == n
                });
                let mut left = len;
                let mut data = buf;
                let mut nonzero = 0;
                while left > 0 {
                    let size = left.min(data.len());
                    sock.read_exact(&mut data[..size]).await.unwrap();
                    nonzero += data[..size].iter().filter(|x| **x != 0).count();
                    left -= size;
                    if stall {
                        tokio::time::sleep(Duration::from_secs(10)).await;
                        return;
                    }
                }
                assert_eq!(nonzero, len - n);
                sock.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n")
                    .await
                    .unwrap()
            } else {
                sock.write_all(
                    format!("HTTP/1.1 200 OK\r\nContent-Length: {n}\r\n\r\n").as_bytes(),
                )
                .await
                .unwrap();
                for _ in 0..n / 65536 {
                    sock.write_all(&buf).await.unwrap();
                    if stall {
                        tokio::time::sleep(Duration::from_secs(10)).await;
                        return;
                    }
                }
            }
        }),
    )
}
#[tokio::test]
async fn cancel_upload_and_download() {
    for up in [false, true] {
        let n = 100 << 20;
        let (url, server) = endpoint(n, up, false, true).await;
        let file = tempfile::NamedTempFile::new().unwrap();
        file.as_file().set_len(n as u64).unwrap();
        let b = Body {
            mode: Mode::File,
            rows: vec![Field {
                file: true,
                ..Default::default()
            }],
            ..Default::default()
        };
        let mut plan = Draft {
            url,
            method: "POST".into(),
            body: up.then(|| Arc::new(b)),
            ..Default::default()
        }
        .plan()
        .unwrap();
        if up {
            plan.uploads(vec![file.path().into()], Default::default())
        }
        let job = tokio::spawn(transport::send(plan));
        tokio::time::sleep(Duration::from_millis(90)).await;
        let start = Instant::now();
        job.abort();
        assert!(job.await.unwrap_err().is_cancelled());
        tick(
            if up {
                "cancel-upload"
            } else {
                "cancel-download"
            },
            n,
            start,
        );
        server.abort()
    }
}
#[test]
fn brotli_response_and_decoded_limit() {
    fn encoded(bytes: &[u8]) -> Vec<u8> {
        let mut output = Vec::new();
        {
            let mut writer = brotli::CompressorWriter::new(&mut output, 16384, 1, 20);
            writer.write_all(bytes).unwrap();
        }
        output
    }
    let stop = AtomicBool::new(false);
    let plain = b"PacketKite\0response";
    let compressed = encoded(plain);
    assert_eq!(
        data::decompress(&compressed[..], "br", &stop).unwrap(),
        plain
    );
    let large = encoded(&vec![0; (4 << 20) + 1]);
    assert!(
        data::decompress(&large[..], "br", &stop)
            .unwrap_err()
            .contains("exceeds")
    );
}

#[test]
fn compression_and_limits() {
    use flate2::{
        Compression,
        write::{GzEncoder, ZlibEncoder},
    };
    let stop = AtomicBool::new(false);
    let mut z = ZlibEncoder::new(vec![], Compression::fast());
    z.write_all(b"hello").unwrap();
    assert_eq!(
        data::decompress(&z.finish().unwrap()[..], "deflate", &stop).unwrap(),
        b"hello"
    );
    let mut z = GzEncoder::new(vec![], Compression::fast());
    for _ in 0..80 {
        z.write_all(&[0; 65536]).unwrap()
    }
    assert!(
        data::decompress(&z.finish().unwrap()[..], "gzip", &stop)
            .unwrap_err()
            .contains("exceeds")
    );
    assert!(data::decompress(&[1, 2][..], "gzip", &stop).is_err());
}
#[tokio::test]
#[ignore = "standalone release benchmark with Windows sampling"]
async fn release_payloads() {
    let stop = AtomicBool::new(false);
    for (case, n) in [
        ("download", 100 << 20),
        ("upload", 100 << 20),
        ("multipart", 100 << 20),
        ("upload-gib", 1 << 30),
    ] {
        let up = case != "download";
        let multi = case == "multipart";
        let (url, server) = endpoint(n, up, multi, false).await;
        let file = tempfile::NamedTempFile::new().unwrap();
        if up {
            file.as_file().set_len(n as u64).unwrap()
        }
        let b = Body {
            mode: if multi { Mode::Multipart } else { Mode::File },
            rows: vec![Field {
                file: true,
                key: "data".into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        begin(case, n);
        let t = Instant::now();
        let mut plan = Draft {
            url,
            method: if up { "POST" } else { "GET" }.into(),
            body: up.then(|| Arc::new(b)),
            ..Default::default()
        }
        .plan()
        .unwrap();
        if up {
            plan.uploads(vec![file.path().into()], Default::default());
            tick("upload-plan", n, t)
        }
        let r = if up {
            transport::send(plan).await.unwrap()
        } else {
            let progress = packetkite::body::wire::Progress::default();
            plan.uploads(vec![], progress.clone());
            let task = tokio::spawn(transport::send(plan));
            while progress.3.get().is_none() && !task.is_finished() {
                tokio::task::yield_now().await
            }
            assert!(progress.3.get().is_some());
            tick("first-preview", n, t);
            task.await.unwrap().unwrap()
        };
        server.await.unwrap();
        tick(case, n, t);
        assert!(r.status.is_success() && r.complete());
        tokio::time::sleep(Duration::from_millis(80)).await;
        if !up {
            assert_eq!(r.bytes, n as u64);
            let t = Instant::now();
            assert_eq!(r.window(73 << 20, 16384).unwrap(), vec![0; 16384]);
            tick("page", n, t);
            let t = Instant::now();
            let page = r.window(60 << 20, 16384).unwrap();
            std::hint::black_box(data::text(&page, "utf-8").unwrap());
            tick("raw", n, t);
            let t = Instant::now();
            let page = r.window(65 << 20, 16384).unwrap();
            for bytes in page.chunks(16).take(16) {
                std::hint::black_box(format!("{bytes:02X?}"));
            }
            tick("hex", n, t);
            let t = Instant::now();
            assert!(
                r.find(b"missing", 0, false, true, &stop)
                    .unwrap_err()
                    .contains("No further")
            );
            tick("search", n, t);
            let mut out = tempfile::tempfile().unwrap();
            let t = Instant::now();
            r.export(&mut out, &stop).unwrap();
            tick("export", n, t);
            use std::io::{Read, Seek};
            out.rewind().unwrap();
            let mut buf = [0; 65536];
            for _ in 0..n / 65536 {
                out.read_exact(&mut buf).unwrap();
                assert!(buf.iter().all(|v| *v == 0))
            }
        }
        drop(r);
        tokio::time::sleep(Duration::from_millis(80)).await;
        tick("closed", n, Instant::now());
    }
    for n in [1024, 100 << 10, 1 << 20, 10 << 20] {
        begin("editing", n);
        let source = format!("\"{}\"", "x".repeat(n - 2));
        let raw =
            serde_json::json!({"mode":"raw","raw":source,"options":{"raw":{"language":"json"}}})
                .to_string();
        let original = Body::source(&raw);
        let t = Instant::now();
        let mut b = original.open().unwrap();
        tick("open", n, t);
        let t = Instant::now();
        b.mode = Mode::Text;
        std::hint::black_box(&b);
        b.mode = Mode::Json;
        tick("switch", n, t);
        let t = Instant::now();
        b.text.replace_range(n / 2..n / 2 + 1, "y");
        tick("edit", n, t);
        let t = Instant::now();
        std::hint::black_box(
            serde_json::from_str::<&serde_json::value::RawValue>(&b.text).unwrap(),
        );
        tick("validate", n, t);
        let t = Instant::now();
        std::hint::black_box(data::json(&b.text, true, &stop).unwrap());
        tick("pretty", n, t);
        let t = Instant::now();
        std::hint::black_box(serde_json::to_vec(&b).unwrap());
        tick("serialize", n, t);
        if n <= data::LIMIT {
            let xml = format!("<a>{}</a>", "v".repeat(n - 7));
            let t = Instant::now();
            std::hint::black_box(data::xml(&xml, &stop).unwrap());
            tick("xml", n, t);
            let mut enc = minicbor::Encoder::new(Vec::new());
            enc.str(&"x".repeat(n - 8)).unwrap();
            let t = Instant::now();
            std::hint::black_box(data::cbor(&enc.into_writer(), false, &stop).unwrap());
            tick("cbor", n, t);
        }
    }
    let cancel = Arc::new(AtomicBool::new(false));
    let flag = cancel.clone();
    let s = format!("\"{}\"", "a".repeat(10 << 20));
    let (sync, ready) = std::sync::mpsc::channel();
    let worker = std::thread::spawn(move || {
        sync.send(()).unwrap();
        data::json(&s, true, &flag)
    });
    ready.recv().unwrap();
    std::thread::sleep(Duration::from_millis(1));
    let t = Instant::now();
    cancel.store(true, std::sync::atomic::Ordering::Relaxed);
    assert_eq!(worker.join().unwrap().unwrap_err(), "Cancelled");
    tick("cancel-parse", 10 << 20, t);
    let n = 100000;
    begin("array", n);
    let s = format!("[{}0]", "1,".repeat(n - 1));
    let t = Instant::now();
    std::hint::black_box(data::json(&s, true, &stop).unwrap());
    tick("array-pretty", n, t);
    let t = Instant::now();
    assert!(data::children(&s, 0..s.len()).is_err());
    tick("tree-limit", n, t);
    let mut z = flate2::write::GzEncoder::new(vec![], flate2::Compression::fast());
    for _ in 0..1600 {
        z.write_all(&[0; 65536]).unwrap()
    }
    let bytes = z.finish().unwrap();
    let t = Instant::now();
    assert!(data::decompress(&bytes[..], "gzip", &stop).is_err());
    tick("gzip-limit", 100 << 20, t);
    begin("replacement", 1 << 20);
    let t = Instant::now();
    for _ in 0..100 {
        let (url, server) = endpoint(1 << 20, false, false, false).await;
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
        assert!(r.complete());
        server.await.unwrap();
    }
    tick("replacement", 1 << 20, t);
    tokio::time::sleep(Duration::from_millis(100)).await;
}
