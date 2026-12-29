//! RFC 6455 handshake through the existing authenticated HTTP/1 transport.
use super::*;
use aws_lc_rs::digest::{SHA1_FOR_LEGACY_USE_ONLY, digest};
use base64::{Engine, engine::general_purpose::STANDARD};
pub(crate) async fn upgrade(
    plan: &Plan,
    protocols: &str,
) -> Result<(TokioIo<hyper::upgrade::Upgraded>, String), String> {
    let mut request = plan.0.clone();
    let mut options = plan.1.clone();
    options.redirects = false;
    options.tls.pool = None;
    if request.method() != "GET"
        || options.body.is_some()
        || request
            .headers()
            .keys()
            .any(|k| k.as_str().starts_with("sec-websocket-"))
    {
        return Err("Use GET without a body or managed WebSocket headers".into());
    }
    let h = request.headers_mut();
    let nonce = aws_lc_rs::rand::generate::<[u8; 16]>(&aws_lc_rs::rand::SystemRandom::new())
        .map_err(|_| "Randomness unavailable")?
        .expose();
    let key = STANDARD.encode(nonce);
    let expected = STANDARD.encode(
        digest(
            &SHA1_FOR_LEGACY_USE_ONLY,
            format!("{key}258EAFA5-E914-47DA-95CA-C5AB0DC85B11").as_bytes(),
        )
        .as_ref(),
    );
    for (k, v) in [
        ("upgrade", "websocket"),
        ("connection", "Upgrade"),
        ("sec-websocket-key", &key),
        ("sec-websocket-version", "13"),
    ] {
        h.insert(k, v.parse().map_err(|_| "Invalid upgrade")?);
    }
    if !protocols.is_empty() {
        let mut seen = std::collections::HashSet::new();
        for p in protocols.split(',').map(str::trim) {
            if hyper::header::HeaderName::from_bytes(p.as_bytes()).is_err() || !seen.insert(p) {
                return Err("Invalid or repeated subprotocol".into());
            }
        }
        h.insert(
            "sec-websocket-protocol",
            protocols.parse().map_err(|_| "Invalid subprotocol")?,
        );
    }
    let roots = RootCertStore::from_iter(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    let (mut res, _, _driver, _, _) = hops::run(Plan(request, options), roots).await?;
    if res.status() != 101 {
        let mut detail = String::new();
        if let Ok(Some(Ok(frame))) =
            timeout(Duration::from_millis(300), res.body_mut().frame()).await
            && let Some(data) = frame.data_ref()
        {
            detail = String::from_utf8_lossy(&data[..data.len().min(2048)]).into_owned()
        }
        return Err(format!("HTTP {} {detail}", res.status()));
    }
    let h = res.headers();
    let single = |name: &str| {
        let mut all = h.get_all(name).iter();
        let v = all.next()?.to_str().ok()?;
        all.next().is_none().then_some(v)
    };
    let protocol = single("sec-websocket-protocol").unwrap_or("");
    if single("sec-websocket-accept") != Some(&expected)
        || !single("upgrade").is_some_and(|s| s.eq_ignore_ascii_case("websocket"))
        || !single("connection").is_some_and(|s| {
            s.split(',')
                .any(|v| v.trim().eq_ignore_ascii_case("upgrade"))
        })
        || h.contains_key("sec-websocket-extensions")
        || h.contains_key("sec-websocket-protocol")
            && (protocol.is_empty() || !protocols.split(',').any(|v| v.trim() == protocol))
    {
        return Err("Invalid HTTP 101 upgrade or unsolicited protocol".into());
    }
    let status = format!("HTTP 101 Switching Protocols {protocol}");
    let stream = hyper::upgrade::on(&mut res)
        .await
        .map_err(|_| "Upgrade failed")?;
    Ok((TokioIo::new(stream), status))
}
