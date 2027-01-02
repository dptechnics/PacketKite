//! Synthetic, offline interoperability tests. No credential service or user files.
#[path = "../src/tls/fixture.rs"]
mod fixture;
use fixture::{Lab, Scenario};
use packetkite::{
    document::{Document, Edits},
    request::Draft,
    tls::{
        Check, Exchange, Files, Policy, Trace, Version,
        certificate::{self, Format},
    },
    transport::{self, Pool, Reply},
};
use std::{fs, sync::atomic::Ordering};
fn settings(client: bool) -> Policy {
    Policy {
        ca: Some("root".into()),
        client: Some(client),
        cert: Some("device".into()),
        key: Some("key".into()),
        ..Default::default()
    }
}
fn files(lab: &Lab) -> Files {
    let dir = lab.dir.path();
    Files {
        ca: Some(dir.join("Lab Δ root.der")),
        cert: Some(dir.join("device.pem")),
        key: Some(dir.join("device.key")),
        password: None,
    }
}
async fn run(
    lab: &Lab,
    p: Policy,
    local: Files,
    pool: &Pool,
    trace: &Trace,
) -> Result<Reply, String> {
    let d = Draft {
        url: format!("{}/devices", lab.origin),
        tls: Some(Box::new(p)),
        redirects: true,
        ..Default::default()
    };
    let mut plan = d.plan()?;
    plan.bind_tls(lab.origin.clone(), local, trace.clone(), Some(pool.clone()));
    transport::send(plan).await
}
async fn send(lab: &Lab, p: Policy) -> Result<Reply, String> {
    run(lab, p, files(lab), &Pool::default(), &Trace::default()).await
}

#[tokio::test]
async fn hybrid_classical_and_versions() {
    let lab = Lab::start(Default::default()).await;
    let mut policy = settings(false);
    policy.min = Some(Version::V13);
    policy.custom_only = Some(true);
    policy.exchange = Some(Exchange::RequireHybrid);
    let response = send(&lab, policy.clone()).await.unwrap();
    let tls = response.tls.unwrap();
    assert_eq!(tls.group, Some(rustls::NamedGroup::X25519MLKEM768));
    assert_eq!(tls.chain.len(), 2);
    assert_eq!(tls.chain[0].as_ref(), lab.leaf);
    assert_eq!(tls.evidence.summary.trust, Check::Passed);
    assert!(tls.evidence.summary.signature.contains("Classical"));
    assert_eq!(lab.sockets.load(Ordering::Relaxed), 1);
    let classical = Lab::start(Scenario {
        classical: true,
        ..Default::default()
    })
    .await;
    assert!(
        send(&classical, policy.clone())
            .await
            .unwrap_err()
            .contains("hybrid")
    );
    policy.exchange = Some(Exchange::PreferHybrid);
    let tls = send(&classical, policy.clone()).await.unwrap().tls.unwrap();
    assert_eq!(tls.evidence.summary.classification, "Classical");
    let old = Lab::start(Scenario {
        tls12: true,
        ..Default::default()
    })
    .await;
    assert!(send(&old, policy.clone()).await.is_err());
    policy.max = Some(Version::V12);
    assert!(policy.validate().is_err());
    policy.min = Some(Version::V12);
    assert!(send(&lab, policy.clone()).await.is_err());
    let tls = send(&old, policy).await.unwrap().tls.unwrap();
    assert_eq!(tls.protocol, Some(rustls::ProtocolVersion::TLSv1_2));
    assert!(tls.evidence.summary.signature.contains("ECDSA"));
}
#[tokio::test]
async fn verification_evidence_and_unavailable() {
    let lab = Lab::start(Default::default()).await;
    let trace = Trace::default();
    let e = run(
        &lab,
        Policy::default(),
        Files::default(),
        &Pool::default(),
        &trace,
    )
    .await
    .unwrap_err();
    assert!(e.contains("Unknown CA"), "{e}");
    assert_eq!(trace.snapshots()[0].chain.len(), 2);
    assert_eq!(trace.snapshots()[0].summary.trust, Check::Failed);
    assert_eq!(lab.sockets.load(Ordering::Relaxed), 1);
    assert_eq!(lab.requests.load(Ordering::Relaxed), 0);
    let mut policy = Policy {
        verify: Some(false),
        ..Default::default()
    };
    assert!(policy.insecure().unwrap().contains("Certificate"));
    let result = send(&lab, policy.clone()).await.unwrap();
    assert!(result.previous().omitted && result.previous().handshake.is_none());
    let s = result.tls.unwrap().evidence.summary;
    assert_eq!((s.trust, s.hostname), (Check::Disabled, Check::Passed));
    let wrong = Lab::start(Scenario {
        bad_name: true,
        ..Default::default()
    })
    .await;
    assert!(
        send(&wrong, policy.clone())
            .await
            .unwrap_err()
            .contains("Hostname")
    );
    policy = settings(false);
    policy.hostname = Some(false);
    let tls = send(&wrong, policy).await.unwrap().tls.unwrap();
    assert_eq!(tls.evidence.summary.hostname, Check::Disabled);
    for (scenario, reason) in [
        (
            Scenario {
                expired: true,
                ..Default::default()
            },
            "expired",
        ),
        (
            Scenario {
                future: true,
                ..Default::default()
            },
            "not yet valid",
        ),
        (
            Scenario {
                omit_issuer: true,
                ..Default::default()
            },
            "incomplete",
        ),
    ] {
        let l = Lab::start(scenario).await;
        let error = send(&l, settings(false)).await.unwrap_err();
        assert!(error.contains(reason), "{error}");
    }
    assert_eq!(packetkite::tls::classify(None), "Unavailable");
    assert_eq!(
        packetkite::tls::classify(Some(rustls::NamedGroup::Unknown(0xfe01))),
        "Unknown"
    );
}
#[tokio::test]
async fn mtls_and_pool_boundaries() {
    let lab = Lab::start(Scenario {
        client: true,
        ..Default::default()
    })
    .await;
    let other = Lab::start(Default::default()).await;
    let pool = Pool::default();
    let trace = Trace::default();
    for reused in [false, true] {
        let response = run(&lab, settings(true), files(&lab), &pool, &trace)
            .await
            .unwrap();
        assert!(String::from_utf8_lossy(&response.preview).contains("true"));
        assert!(response.previous().omitted);
        let s = response.tls.unwrap().evidence.summary;
        assert!(s.client.starts_with("Presented"));
        assert_eq!(s.reused, reused);
        assert_eq!(s.resumed, Some(false));
    }
    assert_eq!(lab.sockets.load(Ordering::Relaxed), 1);
    let mut p = settings(true);
    p.min = Some(Version::V13);
    run(&lab, p, files(&lab), &pool, &trace).await.unwrap();
    assert_eq!(lab.sockets.load(Ordering::Relaxed), 2);
    let mut wrong = files(&lab);
    wrong.key = files(&other).key;
    assert!(
        run(&lab, settings(true), wrong, &pool, &trace)
            .await
            .unwrap_err()
            .contains("mismatch")
    );
    run(&lab, settings(true), files(&lab), &pool, &trace)
        .await
        .unwrap();
    let mut rotated = files(&other);
    rotated.ca = files(&lab).ca;
    assert!(
        run(&lab, settings(true), rotated, &pool, &trace)
            .await
            .is_err()
    );
    assert!(
        run(&lab, settings(false), files(&lab), &pool, &trace)
            .await
            .is_err()
    );
    assert_eq!(lab.requests.load(Ordering::Relaxed), 4);
    let response = run(&other, settings(false), files(&other), &pool, &trace)
        .await
        .unwrap();
    assert!(String::from_utf8_lossy(&response.preview).contains("false"));
    let ca = files(&other).ca.unwrap();
    fs::write(&ca, b"broken").unwrap();
    assert!(
        run(&other, settings(false), files(&other), &pool, &trace)
            .await
            .unwrap_err()
            .contains("CA bundle")
    );
    fs::remove_file(&ca).unwrap();
    assert!(
        send(&other, settings(false))
            .await
            .unwrap_err()
            .contains("Cannot open")
    );
}
#[tokio::test]
async fn key_formats_and_passwords() {
    let lab = Lab::start(Scenario {
        client: true,
        ..Default::default()
    })
    .await;
    let mut f = files(&lab);
    let key = f.key.clone().unwrap();
    let bytes = fs::read(&key).unwrap();
    let pk = pkcs8::PrivateKeyInfoRef::try_from(bytes.as_slice()).unwrap();
    let pem = pkcs8::der::EncodePem::to_pem(&pk, pkcs8::LineEnding::LF).unwrap();
    fs::write(&key, pem).unwrap();
    send(&lab, settings(true)).await.unwrap();
    let encrypted = pk
        .encrypt_with_params(
            pkcs8::pkcs5::pbes2::Parameters::generate_pbkdf2_sha256_aes256cbc(
                1000, &[2; 16], [7; 16],
            )
            .unwrap(),
            "fixture-password-525",
        )
        .unwrap();
    fs::write(&key, encrypted.as_bytes()).unwrap();
    assert!(
        send(&lab, settings(true))
            .await
            .unwrap_err()
            .contains("Ask on use")
    );
    f.password = Some(zeroize::Zeroizing::new("wrong-285".into()));
    let failure = run(
        &lab,
        settings(true),
        f.clone(),
        &Pool::default(),
        &Trace::default(),
    )
    .await
    .unwrap_err();
    assert!(failure.contains("password") && !failure.contains("wrong-285"));
    f.password = Some(zeroize::Zeroizing::new("fixture-password-525".into()));
    let result = run(&lab, settings(true), f, &Pool::default(), &Trace::default())
        .await
        .unwrap();
    assert!(
        !serde_json::to_string(&result.previous())
            .unwrap()
            .contains("fixture-password-525")
    );
    fs::write(&key, b"not a key").unwrap();
    assert!(send(&lab, settings(true)).await.is_err());
}
#[tokio::test]
async fn redirect_and_local_approval() {
    for target in ["http://127.0.0.1:1/", "https://127.0.0.1:1/"] {
        let l = Lab::start(Scenario {
            client: true,
            redirect: Some(target.into()),
            ..Default::default()
        })
        .await;
        let r = send(&l, settings(true)).await.unwrap_err();
        assert!(
            r.contains("downgrade") || r.contains("original destination"),
            "{r}"
        );
        let d = Draft {
            url: l.origin.clone(),
            tls: Some(Box::new(settings(true))),
            ..Default::default()
        };
        let mut plan = d.plan().unwrap();
        plan.bind_tls(target.into(), files(&l), Trace::default(), None);
        assert!(transport::send(plan).await.unwrap_err().contains("Review"));
        assert_eq!(l.sockets.load(Ordering::Relaxed), 1);
    }
}
#[test]
fn portable_policy_roundtrip() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("TLS Δ.json");
    let raw = include_str!("../fixtures/postman/roundtrip.json").replacen(
        "\"info\":",
        r#""packetkite":{"version":1,"future":7},"info":"#,
        1,
    );
    fs::write(&path, raw).unwrap();
    let doc = Document::open(&path).unwrap();
    let mut profile = doc.profile.clone();
    let mut parent = settings(true);
    parent.extra.insert("futureField".into(), 42.into());
    profile.tls = Some(Box::new(parent));
    let mut d = doc.entries[0].draft.clone();
    d.tls = Some(Box::new(Policy {
        client: Some(false),
        min: Some(Version::V13),
        ..Default::default()
    }));
    let mut edits = Edits {
        profile: Some(Box::new(profile)),
        ..Default::default()
    };
    edits.insert(0, d);
    let next = doc.save(&edits).unwrap().unwrap();
    let effective = Policy::effective(
        next.profile.tls.as_deref(),
        next.entries[0].draft.tls.as_deref(),
    );
    assert!(effective.has_ca() && !effective.client_auth() && effective.min == Some(Version::V13));
    let raw = fs::read_to_string(&path).unwrap();
    assert!(
        raw.contains("futureField")
            && raw.contains("\"future\":7")
            && !raw.contains("PRIVATE KEY")
            && !raw.contains("device.key")
    );
    if let Some(dir) = std::env::var_os("KITE_EXPORT_TLS") {
        fs::write(std::path::PathBuf::from(dir).join("tls.json"), raw).unwrap();
    }
}
#[test]
fn public_certificates_only() {
    let names = (0..300)
        .map(|i| format!("device{i}.test"))
        .collect::<Vec<_>>();
    let cert = rcgen::generate_simple_self_signed(names).unwrap().cert;
    let der = cert.der();
    let pem = certificate::pem(der);
    let bundle = certificate::decode(format!("{pem}{pem}").as_bytes()).unwrap();
    assert_eq!(bundle.len(), 2);
    let info = certificate::inspect(der);
    assert!(info.self_signed && info.format == Format::X509);
    assert!(
        info.fields
            .iter()
            .any(|(k, v)| *k == "SAN" && v.contains("device299"))
    );
    assert!(certificate::decode(pem.repeat(129).as_bytes()).is_err());
    assert!(
        certificate::decode(b"-----BEGIN PRIVATE KEY-----\nAQID\n-----END PRIVATE KEY-----")
            .is_err()
    );
    assert_eq!(certificate::inspect(b"malformed").format, Format::Unknown);
}

#[test]
fn draft_09_marker_only_is_never_verification() {
    // Equal-length DER algorithm identifiers, no manufactured proof.
    // These are syntax tests. The resulting signature is intentionally invalid.
    let cert = rcgen::generate_simple_self_signed(vec!["localhost".into()])
        .unwrap()
        .cert;
    let mut der = cert.der().to_vec();
    let ecdsa = [6, 8, 42, 134, 72, 206, 61, 4, 3, 3];
    let marker = [6, 8, 43, 6, 1, 5, 5, 7, 6, 67];
    let offsets: Vec<_> = der
        .windows(10)
        .enumerate()
        .filter(|(_, w)| *w == ecdsa)
        .map(|(i, _)| i)
        .collect();
    assert_eq!(offsets.len(), 2);
    for (i, pos) in offsets.iter().enumerate() {
        der[*pos..*pos + 10].copy_from_slice(&marker);
        let info = certificate::inspect(&der);
        assert_eq!(
            info.format,
            if i == 0 {
                Format::MalformedMarker
            } else {
                Format::MtcMarker
            }
        );
        assert!(!info.self_signed);
    }
    assert_eq!(
        certificate::inspect(&der[..der.len() - 1]).format,
        Format::Unknown
    );
    for pos in offsets {
        der[pos + 9] = 112;
    }
    let other = certificate::inspect(&der);
    assert_eq!(other.format, Format::X509);
    assert!(
        other
            .fields
            .iter()
            .any(|(k, v)| *k == "Certificate signature" && v.contains("Unknown"))
    );
}

#[cfg(feature = "review")]
#[tokio::test]
#[ignore = "measure in a standalone release test process"]
async fn release_tls_performance() {
    use std::time::Instant;
    for client in [false, true] {
        let lab = Lab::start(Scenario {
            client,
            ..Default::default()
        })
        .await;
        let pool = Pool::default();
        let kind = if client { "mtls" } else { "https" };
        let policy = settings(client);
        let local = files(&lab);
        for i in 0..=1000 {
            let start = Instant::now();
            let reply = run(
                &lab,
                policy.clone(),
                local.clone(),
                &pool,
                &Trace::default(),
            )
            .await
            .unwrap();
            let us = start.elapsed().as_micros();
            assert_eq!(reply.status, 200);
            let e = reply.tls.unwrap().evidence;
            assert_eq!(e.summary.reused, i > 0);
            println!("SAMPLE,{kind},{i},{us}");
            if i % 100 == 0 {
                tokio::time::sleep(std::time::Duration::from_millis(40)).await;
            }
        }
        assert_eq!(lab.sockets.load(Ordering::Relaxed), 1);
        for i in 1..=100 {
            let mut p = policy.clone();
            p.custom_only = Some(i % 2 == 1);
            let start = Instant::now();
            let r = run(&lab, p, local.clone(), &pool, &Trace::default())
                .await
                .unwrap();
            let us = start.elapsed().as_micros();
            assert!(!r.tls.unwrap().evidence.summary.reused);
            println!("SAMPLE,{kind}-change,{i},{us}");
            if i % 10 == 0 {
                tokio::time::sleep(std::time::Duration::from_millis(40)).await;
            }
        }
        assert_eq!(lab.sockets.load(Ordering::Relaxed), 101);
        let start = Instant::now();
        for _ in 0..1000 {
            std::hint::black_box(certificate::inspect(&lab.leaf));
        }
        println!("SAMPLE,{kind}-parse,1000,{}", start.elapsed().as_micros());
    }
}

#[tokio::test]
async fn sec1_rsa_and_invalid_client_chain() {
    use aws_lc_rs::{
        encoding::{AsDer, EcPrivateKeyRfc5915Der},
        signature::{ECDSA_P384_SHA384_ASN1_SIGNING, EcdsaKeyPair},
    };
    let lab = Lab::start(Scenario {
        client: true,
        ..Default::default()
    })
    .await;
    let local = files(&lab);
    let path = local.key.as_ref().unwrap();
    let cert = local.cert.as_ref().unwrap();
    let key = EcdsaKeyPair::from_pkcs8(&ECDSA_P384_SHA384_ASN1_SIGNING, &fs::read(path).unwrap())
        .unwrap();
    let sec1: EcPrivateKeyRfc5915Der<'_> = key.private_key().as_der().unwrap();
    fs::write(path, sec1.as_ref()).unwrap();
    send(&lab, settings(true)).await.unwrap();
    let bundle = certificate::load(cert).unwrap();
    fs::write(
        cert,
        certificate::pem(&bundle[1]) + &certificate::pem(&bundle[0]),
    )
    .unwrap();
    assert!(
        send(&lab, settings(true))
            .await
            .unwrap_err()
            .contains("chain")
    );
    let rsa = rcgen::KeyPair::generate_for(&rcgen::PKCS_RSA_SHA256).unwrap();
    let der = rsa.serialize_der();
    let info = pkcs8::PrivateKeyInfoRef::try_from(der.as_slice()).unwrap();
    fs::write(path, info.private_key.as_bytes()).unwrap();
    let mut params = rcgen::CertificateParams::new(vec![]).unwrap();
    fs::write(cert, params.self_signed(&rsa).unwrap().der()).unwrap();
    let server = Lab::start(Default::default()).await;
    let mut source = local.clone();
    source.ca = files(&server).ca;
    let unused = run(
        &server,
        settings(true),
        source,
        &Pool::default(),
        &Trace::default(),
    )
    .await
    .unwrap();
    assert!(
        unused
            .tls
            .unwrap()
            .evidence
            .summary
            .client
            .contains("not requested")
    );
    params.not_after = rcgen::date_time_ymd(2000, 1, 1);
    fs::write(cert, params.self_signed(&rsa).unwrap().der()).unwrap();
    assert!(
        send(&lab, settings(true))
            .await
            .unwrap_err()
            .contains("expired")
    );
}
#[tokio::test]
async fn body_echo_on_reused_https_and_mutual_tls() {
    for client in [false, true] {
        let lab = Lab::start(Scenario {
            client,
            ..Default::default()
        })
        .await;
        let pool = Pool::default();
        for bytes in [vec![0, 255, 1], vec![2; 32768]] {
            let draft = Draft {
                method: "POST".into(),
                url: format!("{}/echo", lab.origin),
                body: Some(std::sync::Arc::new(packetkite::body::Body {
                    mode: packetkite::body::Mode::Hex,
                    bytes: bytes.clone(),
                    ..Default::default()
                })),
                tls: Some(Box::new(settings(client))),
                ..Default::default()
            };
            let mut plan = draft.plan().unwrap();
            plan.bind_tls(
                lab.origin.clone(),
                files(&lab),
                Trace::default(),
                Some(pool.clone()),
            );
            assert_eq!(transport::send(plan).await.unwrap().preview, bytes)
        }
        assert_eq!(lab.sockets.load(Ordering::Relaxed), 1)
    }
}
