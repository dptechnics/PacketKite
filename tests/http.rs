use packetkite::{
    request::{Draft, Header},
    transport::{PREVIEW, send},
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
    time::{Duration, timeout},
};

async fn server() -> (TcpListener, Draft) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!(
        "http://{}/devices?tag=a&tag=b",
        listener.local_addr().unwrap()
    );
    (
        listener,
        Draft {
            url,
            ..Draft::default()
        },
    )
}
#[tokio::test]
async fn status_and_bounded_stream() {
    for (status, size) in [(200, 0), (404, 8), (200, 100 * 1024 * 1024)] {
        let (listener, draft) = server().await;
        let worker = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut buf = [0; 1024];
            let n = socket.read(&mut buf).await.unwrap();
            assert!(buf[..n].starts_with(b"GET /devices?tag=a&tag=b HTTP/1.1"));
            socket
                .write_all(
                    format!("HTTP/1.1 {status} Smoke\r\nContent-Length: {size}\r\n\r\n").as_bytes(),
                )
                .await
                .unwrap();
            let block = vec![b'a'; 65536];
            for i in (0..size).step_by(block.len()) {
                socket
                    .write_all(&block[..block.len().min(size - i)])
                    .await
                    .unwrap();
            }
        });
        let result = send(draft.plan().unwrap()).await.unwrap();
        worker.await.unwrap();
        assert_eq!(result.status.as_u16(), status);
        assert!(result.interrupted.is_none());
        assert_eq!(result.bytes, size as u64);
        assert_eq!(result.preview.len(), size.min(PREVIEW));
        assert!(result.preview.capacity() <= PREVIEW * 2);
    }
}
#[tokio::test]
async fn cancel_drops_socket_before_headers_and_during_body() {
    for partial in [false, true] {
        let (listener, draft) = server().await;
        let job = tokio::spawn(send(draft.plan().unwrap()));
        let (mut socket, _) = timeout(Duration::from_secs(3), listener.accept())
            .await
            .unwrap()
            .unwrap();
        let mut buf = [0; 1024];
        assert!(socket.read(&mut buf).await.unwrap() > 0);
        if partial {
            socket
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 100\r\n\r\nx")
                .await
                .unwrap();
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        job.abort();
        assert!(job.await.unwrap_err().is_cancelled());
        let closed = timeout(Duration::from_secs(1), socket.read(&mut buf))
            .await
            .unwrap();
        assert!(matches!(closed, Ok(0) | Err(_)));
    }
}
#[test]
fn reject_ambiguous_framing_or_injection() {
    for (key, value) in [
        ("Content-length", "12"),
        ("Transfer-Encoding", "chunked"),
        ("X", "a\r\nb"),
        ("invalid name", "a"),
    ] {
        let d = Draft {
            url: "http://localhost/".into(),
            headers: vec![Header {
                key: key.into(),
                value: value.into(),
                disabled: false,
            }],
            ..Draft::default()
        };
        assert!(d.plan().is_err());
    }
}

#[tokio::test]
async fn custom_method_preserves_encoded_delimiters_and_encodes_utf8_once() {
    let (listener, mut d) = server().await;
    d.method = "PROPFIND".into();
    d.url = d.url.replace("tag=a&tag=b", "tag=a%26b&tag=Δ&flag&empty=");
    let worker = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        let mut buf = [0; 1024];
        let n = socket.read(&mut buf).await.unwrap();
        assert!(
            buf[..n].starts_with(b"PROPFIND /devices?tag=a%26b&tag=%CE%94&flag&empty= HTTP/1.1")
        );
        socket
            .write_all(b"HTTP/1.1 204 No Content\r\n\r\n")
            .await
            .unwrap();
    });
    let result = send(d.plan().unwrap()).await.unwrap();
    worker.await.unwrap();
    assert_eq!(result.status, 204);
    d.url = "http://[::1]:8080/:device".into();
    assert!(d.plan().is_err());
    d.url = "http://[::1]:8080/123".into();
    assert!(d.plan().is_ok());
}
