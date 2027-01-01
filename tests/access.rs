//! Synthetic loopback and source preservation tests for M2c.
use packetkite::{
    access::{Answers, Jar, Operation, SharedJar},
    document::{
        Document, Edits,
        profile::{Auth, Profile, Variable},
    },
    request::{Draft, Header},
    transport,
};
use std::fs;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
};
use url::Url;
fn auth(kind: &str) -> Auth {
    Auth {
        kind: kind.into(),
        user: "sample".into(),
        secret: "{{token}}".into(),
        query: false,
    }
}
fn var(key: &str, value: &str, ask: bool) -> Variable {
    Variable {
        name: key.into(),
        value: value.into(),
        ask,
        ..Default::default()
    }
}
fn draft(url: &str) -> Draft {
    Draft {
        url: url.into(),
        ..Default::default()
    }
}
fn answers() -> Answers {
    Answers::from([("token".into(), "m2c-test-c4ef".into())])
}

#[test]
fn settings_persist_as_native_postman_without_rewriting_siblings() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("access.json");
    let original=include_str!("../fixtures/postman/roundtrip.json").replace("\"variable\": [","\"original-variable\": [").replacen("\"info\":",r#""packetkite":{"version":1,"extra":true},"variable":[{"key":"base","value":"before","metadata":123,"description":{"content":"description","type":"text/plain"}}],"auth":{"type":"oauth2","opaque":{"x":1}},"info":"#,1);
    fs::write(&path, &original).unwrap();
    let mut doc = Document::open(&path).unwrap();
    assert!(Operation::prepare(&doc.entries[0].draft, &doc.profile, &[0, 0]).is_err());
    let mut profile = doc.profile.clone();
    profile.variables[0].value = "after".into();
    let mut edits = Edits {
        profile: Some(Box::new(profile)),
        ..Default::default()
    };
    doc = doc.save(&edits).unwrap().unwrap();
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        original.replacen("before", "after", 1)
    );
    let p = edits.profile.as_mut().unwrap();
    p.variables.push(var("token", "", true));
    p.scopes.get_mut(&vec![0]).unwrap().1 = auth("basic");
    let mut d = doc.entries[0].draft.clone();
    d.bypass = true;
    d.redirects = true;
    edits.insert(0, d);
    for kind in ["inherit", "bearer", "apikey", "digest", "noauth", "basic"] {
        if kind != "inherit" {
            let mut a = auth(kind);
            a.query = kind == "apikey";
            edits.get_mut(&0).unwrap().auth = Some(Box::new(a))
        }
        let next = doc.save(&edits).unwrap().unwrap();
        let e = &next.entries[0];
        let a = Auth::default();
        let (effective, _) = next
            .profile
            .effective(&e.folder, e.draft.auth.as_deref().unwrap_or(&a));
        assert_eq!(
            effective.kind,
            if kind == "inherit" { "basic" } else { kind }
        );
        assert!(e.draft.bypass && e.draft.redirects);
        let bytes = fs::read(&path).unwrap();
        let value: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(value["packetkite"]["askOnUse"][0], "token");
        assert_eq!(value["packetkite"]["extra"], true);
        assert_eq!(value["variable"][1]["value"], "");
        assert_eq!(value["variable"][0]["metadata"], 123);
        assert_eq!(value["auth"]["type"], "oauth2");
        assert_eq!(value["auth"]["opaque"]["x"], 1);
        assert!(!String::from_utf8_lossy(&bytes).contains("m2c-test-c4ef"));
        if let Some(dir) = std::env::var_os("KITE_EXPORT_ACCESS") {
            let out = std::path::PathBuf::from(dir).join(format!("{kind}.json"));
            assert!(!out.exists());
            fs::write(out, &bytes).unwrap();
        }
        doc = next;
    }
}
#[test]
fn isolated_scope_cycles_disabled_and_overridden() {
    let mut p = Profile {
        variables: vec![
            var("base", "http://127.0.0.1:8081", false),
            var("token", "", true),
        ],
        ..Default::default()
    };
    let mut d = draft("{{base}}/path");
    d.headers.push(Header {
        key: "X-Test".into(),
        value: "{{token}}".into(),
        disabled: true,
    });
    p.scopes.insert(vec![], ("root".into(), auth("basic")));
    p.scopes.insert(vec![0], ("folder".into(), auth("bearer")));
    p.scopes
        .insert(vec![0, 1], ("child".into(), auth("noauth")));
    assert!(
        Operation::prepare(&d, &p, &[0, 1])
            .unwrap()
            .required
            .is_empty()
    );
    assert!(
        Operation::prepare(&d, &p, &[0])
            .unwrap()
            .required
            .contains("token")
    );
    d.auth = Some(Box::new(auth("noauth")));
    assert!(
        Operation::prepare(&d, &p, &[0])
            .unwrap()
            .required
            .is_empty()
    );
    let mut other = p.clone();
    other.variables[0].value = "http://127.0.0.1:8082".into();
    assert_ne!(
        Operation::prepare(&d, &p, &[]).unwrap().origin,
        Operation::prepare(&d, &other, &[]).unwrap().origin
    );
    assert!(Operation::prepare(&d, &Profile::default(), &[]).is_err());
    p.variables[0].value = "{{cycle}}".into();
    p.variables.push(var("cycle", "{{base}}", false));
    assert!(Operation::prepare(&d, &p, &[]).is_err());
}

#[tokio::test]
async fn query_substitution_keeps_boundaries_and_origin() {
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let mut d = draft(&format!(
        "http://{}/?existing=%26&key={{{{token}}}}",
        l.local_addr().unwrap()
    ));
    let p = Profile {
        variables: vec![var("token", "", true)],
        ..Default::default()
    };
    let values = Answers::from([("token".into(), "a&extra=2#".into())]);
    let op = Operation::prepare(&d, &p, &[]).unwrap();
    let (result, wire) = tokio::join!(
        transport::send(op.finish(&values, None).unwrap()),
        serve(&l, OK)
    );
    assert!(result.unwrap().sensitive);
    assert!(wire.contains("existing=%26&key=a%26extra=2%23 "));
    d.url = "http://127.1/".into();
    assert!(Operation::prepare(&d, &p, &[]).is_err());
    d.url = "http://{{token}}/".into();
    assert!(
        Operation::prepare(&d, &p, &[])
            .unwrap()
            .finish(&answers(), None)
            .is_err()
    );
}

#[test]
fn cookie_scope_secure_expiry_and_replacement() {
    let mut jar = Jar::default();
    let url = |s: &str| Url::parse(s).unwrap();
    let here = url("https://a.example.test/team/start");
    for line in [
        "host=one; HttpOnly",
        "team=two; Domain=example.test; Path=/; Secure",
        "bad=three; Domain=test; Path=/",
        "expired=old; Max-Age=0",
        "past=x; Expires=Thu, 01 Jan 1970 00:00:00 GMT",
    ] {
        jar.receive(&here, line)
    }
    assert_eq!(jar.header(&here), "host=one; team=two");
    assert_eq!(jar.header(&url("https://a.example.test/team2")), "team=two");
    assert_eq!(jar.header(&url("https://b.example.test/team")), "team=two");
    assert!(jar.header(&url("http://b.example.test/")).is_empty());
    jar.receive(&here, "host=updated; HttpOnly");
    assert!(jar.header(&here).contains("host=updated"));
    jar.receive(&here, "host=; Max-Age=0");
    assert_eq!(jar.header(&here), "team=two");
    jar.disabled = true;
    assert!(jar.header(&here).is_empty());
}
async fn serve(listener: &TcpListener, response: &str) -> String {
    let (mut socket, _) =
        tokio::time::timeout(std::time::Duration::from_secs(3), listener.accept())
            .await
            .unwrap()
            .unwrap();
    let mut bytes = Vec::new();
    while !bytes.ends_with(b"\r\n\r\n") {
        bytes.push(socket.read_u8().await.unwrap())
    }
    socket.write_all(response.as_bytes()).await.unwrap();
    String::from_utf8(bytes).unwrap()
}
const OK: &str = "HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok";
fn plan(d: &Draft, jar: Option<SharedJar>) -> Result<packetkite::request::Plan, String> {
    let p = Profile {
        variables: vec![var("token", "", true)],
        ..Default::default()
    };
    Operation::prepare(d, &p, &[])?.finish(&answers(), jar)
}
#[tokio::test]
async fn wire_auth_digest_and_collisions() {
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let mut d = draft(&format!("http://{}/a?x=1", l.local_addr().unwrap()));
    for (kind, query, expected) in [
        (
            "basic",
            false,
            "authorization: Basic c2FtcGxlOm0yYy10ZXN0LWM0ZWY=",
        ),
        ("bearer", false, "authorization: Bearer m2c-test-c4ef"),
        ("apikey", false, "sample: m2c-test-c4ef"),
        ("apikey", true, "/a?x=1&sample=m2c-test-c4ef"),
    ] {
        let mut a = auth(kind);
        a.query = query;
        d.auth = Some(Box::new(a));
        let (r, text) = tokio::join!(transport::send(plan(&d, None).unwrap()), serve(&l, OK));
        assert!(text.contains(expected));
        assert!(r.unwrap().sensitive);
    }
    d.auth = Some(Box::new(auth("digest")));
    let (r, text) = tokio::join!(transport::send(plan(&d, None).unwrap()), async {
        let first=serve(&l,"HTTP/1.1 401 Unauthorized\r\nWWW-Authenticate: Digest realm=\"test\", nonce=\"synthetic\", qop=\"auth\", algorithm=SHA-256\r\nContent-Length: 0\r\n\r\n").await;
        assert!(!first.contains("authorization:"));
        serve(&l, OK).await
    });
    assert_eq!(r.unwrap().status, 200);
    assert!(text.contains("authorization: Digest") && text.contains("uri=\"/a?x=1\""));
    d.headers.push(Header {
        key: "Authorization".into(),
        value: "literal".into(),
        disabled: false,
    });
    assert!(plan(&d, None).is_err());
}
#[tokio::test]
async fn jar_boundaries_and_redirects() {
    let a = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let b = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let dest = format!("http://{}/new", b.local_addr().unwrap());
    let mut d = draft(&format!("http://{}/start", a.local_addr().unwrap()));
    d.redirects = true;
    let jar = SharedJar::default();
    let (r, wire) = tokio::join!(
        transport::send(plan(&d, Some(jar.clone())).unwrap()),
        async {
            serve(&a,"HTTP/1.1 302 Found\r\nLocation: /next\r\nSet-Cookie: session=jar1; Path=/; HttpOnly\r\nSet-Cookie: path=jar2; Path=/admin\r\nContent-Length: 0\r\n\r\n").await;
            serve(&a, OK).await
        }
    );
    assert!(r.unwrap().sensitive);
    assert!(wire.contains("cookie: session=jar1"));
    assert!(!wire.contains("jar2"));
    d.auth = Some(Box::new(auth("noauth")));
    for j in [None, Some(SharedJar::default())] {
        let (_, wire) = tokio::join!(transport::send(plan(&d, j).unwrap()), serve(&a, OK));
        assert!(!wire.contains("cookie:"));
    }
    d.bypass = true;
    let (_, wire) = tokio::join!(
        transport::send(plan(&d, Some(jar.clone())).unwrap()),
        serve(
            &a,
            "HTTP/1.1 200 OK\r\nSet-Cookie: session=bad; Path=/\r\nContent-Length: 0\r\n\r\n"
        )
    );
    assert!(!wire.contains("cookie:"));
    d.bypass = false;
    d.headers.push(Header {
        key: "Cookie".into(),
        value: "manual=1".into(),
        disabled: false,
    });
    assert!(
        transport::send(plan(&d, Some(jar.clone())).unwrap())
            .await
            .is_err()
    );
    d.headers.clear();
    d.auth = Some(Box::new(auth("bearer")));
    let redirect = format!("HTTP/1.1 302 Found\r\nLocation: {dest}\r\nContent-Length: 0\r\n\r\n");
    let (r, wire) = tokio::join!(
        transport::send(plan(&d, Some(jar)).unwrap()),
        serve(&a, &redirect)
    );
    assert!(wire.contains("session=jar1") && r.is_err());
    assert!(
        tokio::time::timeout(std::time::Duration::from_millis(100), b.accept())
            .await
            .is_err()
    );
}

#[cfg(feature = "review")]
#[tokio::test]
#[ignore = "run sequentially on an idle machine"]
async fn release_access_measurements() {
    use std::time::Instant;
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let mut d = draft(&format!("http://{}/work", listener.local_addr().unwrap()));
    let mut p = Profile::default();
    for i in 0..100 {
        p.variables.push(var(&format!("var{i}"), "device", false));
        d.headers.push(Header {
            key: format!("X-Field-{i}"),
            value: format!("{{{{var{i}}}}}"),
            disabled: false,
        });
    }
    let start = Instant::now();
    for _ in 0..1000 {
        std::hint::black_box(
            Operation::prepare(&d, &p, &[])
                .unwrap()
                .finish(&Answers::new(), None)
                .unwrap(),
        );
    }
    println!("1000 x 100 fields with 100 variables {:?}", start.elapsed());
    let mut d = draft(&d.url);
    d.auth = Some(Box::new(auth("bearer")));
    let jar = SharedJar::default();
    let start = Instant::now();
    for _ in 0..100 {
        let (r, text) = tokio::join!(
            transport::send(plan(&d, Some(jar.clone())).unwrap()),
            serve(&listener, OK)
        );
        assert_eq!(r.unwrap().status, 200);
        assert!(text.contains("authorization: Bearer"));
    }
    println!("100 authenticated GETs {:?}", start.elapsed());
    let url = Url::parse(&d.url).unwrap();
    let start = Instant::now();
    let mut jars = Vec::new();
    for i in 0..100 {
        let mut jar = Jar::default();
        for j in 0..10 {
            jar.receive(&url, &format!("c{j}=v{i}; HttpOnly; Path=/"))
        }
        jars.push(jar);
    }
    println!("100 jars x 10 cookies {:?}", start.elapsed());
    let start = Instant::now();
    for _ in 0..100 {
        for (i, jar) in jars.iter().enumerate() {
            assert!(jar.header(&url).contains(&format!("c1=v{i}")))
        }
    }
    println!("10000 jar lookups {:?}", start.elapsed());
}

#[tokio::test]
async fn protected_redirect_matrix_never_reaches_second_listener() {
    let from = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let to = TcpListener::bind("127.0.0.1:0").await.unwrap();
    for host in ["localhost", "127.0.0.1"] {
        let redirect = format!(
            "HTTP/1.1 307 Temporary Redirect\r\nLocation: http://{host}:{}/other\r\nContent-Length: 0\r\n\r\n",
            to.local_addr().unwrap().port()
        );
        for kind in [
            "basic",
            "bearer",
            "apikey",
            "query",
            "digest",
            "manual",
            "protected",
        ] {
            let mut d = draft(&format!("http://{}/start", from.local_addr().unwrap()));
            d.redirects = true;
            match kind {
                "manual" => d.headers.push(Header {
                    key: "Authorization".into(),
                    value: "Bearer synthetic-86fa".into(),
                    disabled: false,
                }),
                "protected" => d.url.push_str("?private={{token}}"),
                "query" => {
                    let mut a = auth("apikey");
                    a.query = true;
                    d.auth = Some(Box::new(a));
                }
                other => d.auth = Some(Box::new(auth(other))),
            }
            let (r, _) = tokio::join!(
                transport::send(plan(&d, None).unwrap()),
                serve(&from, &redirect)
            );
            let error = r.unwrap_err();
            assert!(error.contains("origin"));
            assert!(!error.contains("m2c-test-c4ef") && !error.contains("synthetic-86fa"));
        }
    }
    assert!(
        tokio::time::timeout(std::time::Duration::from_millis(100), to.accept())
            .await
            .is_err()
    );
}

#[tokio::test]
async fn beta3_inactive_bodies_follow_redirects() {
    use packetkite::body::{Body, Mode};
    for (disabled, mode) in [(true, Mode::Text), (false, Mode::None)] {
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let d = Draft {
            url: format!("http://{}/", l.local_addr().unwrap()),
            redirects: true,
            body: Some(
                Body {
                    mode,
                    disabled,
                    text: "unused".into(),
                    ..Default::default()
                }
                .into(),
            ),
            ..Default::default()
        };
        let task = tokio::spawn(transport::send(d.plan().unwrap()));
        serve(
            &l,
            "HTTP/1.1 302 Found\r\nLocation: /next\r\nContent-Length: 0\r\n\r\n",
        )
        .await;
        assert!(serve(&l, OK).await.starts_with("GET /next "));
        task.await.unwrap().unwrap();
    }
}

#[test]
fn beta3_explicit_tls_requires_secure_transport() {
    use packetkite::tls::{Exchange, Policy, Version};
    for policy in [
        Policy {
            min: Some(Version::V13),
            ..Default::default()
        },
        Policy {
            max: Some(Version::V12),
            ..Default::default()
        },
        Policy {
            exchange: Some(Exchange::RequireHybrid),
            ..Default::default()
        },
        Policy {
            exchange: Some(Exchange::PreferHybrid),
            ..Default::default()
        },
    ] {
        let d = draft("http://127.0.0.1/");
        let mut profile = Profile {
            tls: Some(Box::new(policy)),
            ..Default::default()
        };
        assert_eq!(
            Operation::prepare(&d, &profile, &[]).err().as_deref(),
            Some("Use HTTPS for this TLS configuration")
        );
        let mut secure = d.clone();
        secure.url = "https://127.0.0.1/".into();
        assert!(Operation::prepare(&secure, &profile, &[]).is_ok());
        profile.tls = Some(Box::new(Policy {
            min: Some(Version::Auto),
            max: Some(Version::Auto),
            exchange: Some(Exchange::Automatic),
            ..Default::default()
        }));
        assert!(Operation::prepare(&d, &profile, &[]).is_ok());
    }
}
