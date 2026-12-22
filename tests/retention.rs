//! Deterministic loopback retention and direct-download integrity.
use packetkite::{
    request::Draft,
    transport::{self, Reply},
};
use std::{
    io::{Read, Write},
    sync::atomic::AtomicBool,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
};
const M: usize = 1 << 20;
async fn fetch(n: usize, kind: &str, target: Option<std::path::PathBuf>) -> Reply {
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let mut p = Draft {
        url: format!("http://{}/", l.local_addr().unwrap()),
        ..Default::default()
    }
    .plan()
    .unwrap();
    if let Some(t) = target {
        p.save_to(t)
    }
    let (reply, ()) = tokio::join!(transport::send(p), async {
        let (mut s, _) = l.accept().await.unwrap();
        let mut h = vec![];
        while !h.ends_with(b"\r\n\r\n") {
            h.push(s.read_u8().await.unwrap())
        }
        let extra = match kind {
            "chunked" => "Transfer-Encoding: chunked\r\n".into(),
            "unknown" => "Connection: close\r\n".into(),
            _ => format!("Content-Length: {}\r\n", n + usize::from(kind == "short")),
        };
        s.write_all(format!("HTTP/1.1 200 OK\r\n{extra}\r\n").as_bytes())
            .await
            .unwrap();
        let block: Vec<_> = (0..65536).map(|v| v as u8).collect();
        for i in (0..n).step_by(block.len()) {
            let len = (n - i).min(block.len());
            if kind == "chunked" {
                s.write_all(format!("{len:x}\r\n").as_bytes())
                    .await
                    .unwrap()
            }
            if kind == "canary" && i == 12 * 65536 {
                s.write_all(b"PassW").await.unwrap();
                tokio::task::yield_now().await;
                s.write_all(b"ord=KITE-canary-741").await.unwrap();
                s.write_all(&block[24..len]).await.unwrap()
            } else {
                s.write_all(&block[..len]).await.unwrap();
            }
            if kind == "chunked" {
                s.write_all(b"\r\n").await.unwrap()
            }
        }
        if kind == "chunked" {
            s.write_all(b"0\r\n\r\n").await.unwrap()
        }
    });
    reply.unwrap()
}
struct Verify(usize);
impl Write for Verify {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        assert!(b.iter().enumerate().all(|(i, &v)| v == (i + self.0) as u8));
        self.0 += b.len();
        Ok(b.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
fn verify(r: &Reply, n: usize) {
    assert!(r.complete());
    let mut sink = Verify(0);
    r.export(&mut sink, &Default::default()).unwrap();
    assert_eq!(sink.0, n)
}
#[tokio::test]
async fn boundaries() {
    for (n, kind) in [
        (M / 2, ""),
        (M / 2 + 1, "chunked"),
        (4 * M, "unknown"),
        (4 * M + 1, ""),
    ] {
        let r = fetch(n, kind, None).await;
        verify(&r, n);
        assert_eq!(r.spool.is_some(), n > M / 2);
        let mut out = Verify(16383);
        r.export_range(16383..65539, &mut out, &Default::default())
            .unwrap();
        assert_eq!(out.0, 65539);
        assert!(
            r.export_range(0..10, std::io::sink(), &AtomicBool::new(true))
                .is_err()
        )
    }
    let d = tempfile::tempdir().unwrap();
    let r = fetch(M, "short", Some(d.path().join("broken"))).await;
    assert!(!r.complete() && !r.saved && r.interrupted.is_some());
    assert_eq!(std::fs::read_dir(d.path()).unwrap().count(), 0)
}
#[tokio::test]
#[ignore = "optimized standalone disk and shared quota check"]
async fn quota() {
    let a = fetch(256 * M, "", None).await;
    verify(&a, 256 * M);
    let b = fetch(256 * M, "", None).await;
    verify(&b, 256 * M);
    let c = fetch(M, "", None).await;
    assert!(
        !c.complete()
            && c.spool.is_none()
            && c.export(std::io::sink(), &Default::default()).is_err()
    );
    drop((a, b, c));
    let r = fetch(256 * M + 1, "", None).await;
    assert!(!r.complete() && r.retained() == (M / 2) as u64);
    verify(&fetch(M, "", None).await, M);
    for n in [512 * M, 1024 * M] {
        let d = tempfile::tempdir().unwrap();
        let target = d.path().join("saved");
        let timer = std::time::Instant::now();
        let r = fetch(n, "", Some(target.clone())).await;
        assert!(r.saved && r.bytes == n as u64);
        println!("direct {n} {:?}", timer.elapsed());
        let mut file = std::fs::File::open(target).unwrap();
        let mut buf = vec![0; 65536];
        let mut v = Verify(0);
        loop {
            let len = file.read(&mut buf).unwrap();
            if len == 0 {
                break;
            }
            v.write_all(&buf[..len]).unwrap()
        }
        assert_eq!(v.0, n)
    }
}

#[tokio::test]
async fn no_implicit_file_replay() {
    use packetkite::{
        body::{Body, Field, Mode},
        document::profile::Auth,
    };
    for digest in [false, true] {
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let other = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let mut file = tempfile::NamedTempFile::new().unwrap();
        file.write_all(b"first").unwrap();
        let draft = Draft {
            url: format!("http://{}/", l.local_addr().unwrap()),
            method: "POST".into(),
            redirects: true,
            auth: digest.then(|| {
                Box::new(Auth {
                    kind: "digest".into(),
                    user: "probe".into(),
                    secret: "synthetic".into(),
                    ..Default::default()
                })
            }),
            body: Some(std::sync::Arc::new(Body {
                mode: Mode::File,
                rows: vec![Field {
                    file: true,
                    ..Default::default()
                }],
                ..Default::default()
            })),
            ..Default::default()
        };
        let mut plan = draft.plan().unwrap();
        plan.uploads(vec![file.path().into()], Default::default());
        let (reply, ()) = tokio::join!(transport::send(plan), async {
            let (mut socket, _) = l.accept().await.unwrap();
            let mut h = vec![];
            while !h.ends_with(b"\r\n\r\n") {
                h.push(socket.read_u8().await.unwrap())
            }
            let mut bytes = [0; 5];
            socket.read_exact(&mut bytes).await.unwrap();
            assert_eq!(&bytes, b"first");
            file.write_all(b"modified").unwrap();
            let response = if digest {
                String::from(
                    "401 Unauthorized\r\nWWW-Authenticate: Digest realm=\"test\", nonce=\"synthetic\", qop=\"auth\", algorithm=SHA-256",
                )
            } else {
                format!(
                    "307 Redirect\r\nLocation: http://{}/private",
                    other.local_addr().unwrap()
                )
            };
            socket
                .write_all(format!("HTTP/1.1 {response}\r\nContent-Length: 0\r\n\r\n").as_bytes())
                .await
                .unwrap();
        });
        let error = reply.unwrap_err();
        assert!(
            error.contains(if digest {
                "cannot automatically replay"
            } else {
                "Redirect paused"
            }),
            "{error}"
        );
        assert!(
            tokio::time::timeout(std::time::Duration::from_millis(50), other.accept())
                .await
                .is_err()
        );
    }
}

#[tokio::test]
async fn cancel_direct_near_completion() {
    let dir = tempfile::tempdir().unwrap();
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let mut plan = Draft {
        url: format!("http://{}/", l.local_addr().unwrap()),
        ..Default::default()
    }
    .plan()
    .unwrap();
    plan.save_to(dir.path().join("download"));
    let progress = packetkite::body::wire::Progress::default();
    plan.uploads(vec![], progress.clone());
    let task = tokio::spawn(transport::send(plan));
    let (mut s, _) = l.accept().await.unwrap();
    let mut h = vec![];
    while !h.ends_with(b"\r\n\r\n") {
        h.push(s.read_u8().await.unwrap())
    }
    s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 8388609\r\n\r\n")
        .await
        .unwrap();
    s.set_nodelay(true).unwrap();
    for _ in 0..128 {
        s.write_all(&[1; 65536]).await.unwrap();
        tokio::task::yield_now().await;
    }
    tokio::time::timeout(std::time::Duration::from_secs(3), async {
        while progress.2.load(std::sync::atomic::Ordering::Relaxed) < (8 * M * 95 / 100) as u64 {
            tokio::time::sleep(std::time::Duration::from_millis(2)).await
        }
    })
    .await
    .expect("at least 95 percent received while server withholds final byte");
    if let Some(flag) = std::env::var_os("KITE_CRASH_READY") {
        std::fs::write(flag, dir.path().to_str().unwrap()).unwrap();
        tokio::time::sleep(std::time::Duration::from_secs(8)).await;
    }
    task.abort();
    assert!(task.await.unwrap_err().is_cancelled());
    // An outstanding async write may hold the temporary handle briefly.
    tokio::time::timeout(std::time::Duration::from_secs(2), async {
        while std::fs::read_dir(dir.path()).unwrap().count() != 0 {
            assert!(!dir.path().join("download").exists());
            tokio::time::sleep(std::time::Duration::from_millis(5)).await
        }
    })
    .await
    .unwrap()
}

#[cfg(windows)]
#[test]
fn exclusive_stage_dies_with_process() {
    use std::process::Command;
    let dir = tempfile::tempdir().unwrap();
    let ready = dir.path().join("ready");
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "cancel_direct_near_completion"])
        .env("TEMP", dir.path())
        .env("TMP", dir.path())
        .env("KITE_CRASH_READY", &ready)
        .spawn()
        .unwrap();
    let mut stage = None;
    for _ in 0..500 {
        if let Ok(path) = std::fs::read_to_string(&ready)
            && !path.is_empty()
        {
            stage = Some(std::path::PathBuf::from(path));
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10))
    }
    child.kill().unwrap();
    child.wait().unwrap();
    let folder = stage.unwrap();
    assert!(folder.starts_with(dir.path()));
    assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 0);
}
#[tokio::test]
async fn late_private_marker_and_direct_publication() {
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("saved");
    let reply = fetch(M, "", Some(target.clone())).await;
    assert!(reply.saved, "{:?}", reply.interrupted);
    let data = std::fs::read(target).unwrap();
    assert_eq!(data.len(), M);
    assert!(data.iter().enumerate().all(|(i, b)| *b == i as u8));
    let r = fetch(M, "canary", None).await;
    assert!(r.sensitive && r.spool.is_none() && !r.complete());
    assert!(!format!("{r:?}").contains("KITE-canary-741"));
}
