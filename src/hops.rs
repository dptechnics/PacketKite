//! One outbound request per hop. Authorization and Cookie are generated only on this copy.
use super::*;
use hyper::{Uri, header};
use url::Url;

type Hop = (Response<Incoming>, Option<Tls>, Driver, bool, u8);
pub(super) async fn run(plan: Plan, roots: RootCertStore) -> Result<Hop, String> {
    let Plan(mut template, opts) = plan;
    let mut entity = crate::body::wire::Entity::prepare(
        opts.body.as_ref(),
        template.headers_mut(),
        &opts.paths,
        opts.progress.clone(),
    )
    .await?;
    let mut private = opts.protected
        || !opts.paths.is_empty()
        || template.headers().iter().any(|(k, v)| {
            sensitive(k.as_str()) || k.as_str().ends_with("-key") || v.to_str().is_ok_and(sensitive)
        })
        || opts.body.as_ref().is_some_and(|b| {
            !b.disabled
                && (late_marker(&mut Vec::new(), b.text.as_bytes())
                    || sensitive(&b.variables)
                    || b.rows
                        .iter()
                        .any(|f| !f.disabled && (sensitive(&f.key) || sensitive(&f.value))))
        })
        || template.headers().keys().any(|k| {
            matches!(
                k.as_str(),
                "cookie" | "authorization" | "proxy-authorization" | "x-api-key"
            )
        });
    let mut challenge = None;
    let mut redirects = 0;
    let mut changed_origin = false;
    loop {
        let mut req = template.clone();
        let mut url = Url::parse(&req.uri().to_string()).map_err(|_| "Invalid HTTP destination")?;
        private |= capture::private_path(url.path())
            || url.query_pairs().any(|(k, v)| {
                sensitive(&k)
                    || sensitive(&v)
                    || matches!(
                        k.to_ascii_lowercase().as_str(),
                        "key" | "auth" | "pwd" | "pass"
                    )
            });
        if let Some((key, value)) = &opts.query {
            if url.query_pairs().any(|(k, _)| k == key.as_str()) {
                return Err("Query already contains the API key name".into());
            }
            let extra = url::form_urlencoded::Serializer::new(String::new())
                .append_pair(key, value)
                .finish();
            let sep = if req.uri().query().is_some() {
                "&"
            } else {
                "?"
            };
            *req.uri_mut() = format!("{}{sep}{extra}", req.uri())
                .parse()
                .map_err(|_| "Invalid API key query")?;
        }
        if let Some(jar) = &opts.jar {
            let cookies = jar
                .lock()
                .map_err(|_| "Cookie jar unavailable")?
                .header(&url);
            if !cookies.is_empty() {
                if changed_origin {
                    return Err("Redirect paused before sending cookies to another origin".into());
                }
                if req.headers().contains_key(header::COOKIE) {
                    return Err(
                        "Manual Cookie conflicts with collection cookies. Enable Bypass cookies."
                            .into(),
                    );
                }
                private = true;
                req.headers_mut().insert(
                    header::COOKIE,
                    cookies.parse().map_err(|_| "Invalid cookie")?,
                );
            }
        }
        let digest_sent = challenge.is_some();
        if let Some(value) = challenge.take() {
            req.headers_mut().insert(header::AUTHORIZATION, value);
        }
        let uri = req
            .uri()
            .path_and_query()
            .map_or("/", |v| v.as_str())
            .to_owned();
        let (response, tls, driver) = connect(
            {
                let body = entity.take()?;
                req.map(|_| body)
            },
            roots.clone(),
            &opts.tls,
        )
        .await
        .map_err(|e| {
            if private && !e.starts_with("TLS ·") {
                if e.contains("DNS") {
                    "DNS or connection failed".to_owned()
                } else {
                    "Protected HTTP exchange failed".to_owned()
                }
            } else {
                e
            }
        })?;
        let headers = response.headers();
        if headers.contains_key(header::SET_COOKIE) {
            private = true;
            if let Some(jar) = &opts.jar {
                let mut jar = jar.lock().map_err(|_| "Cookie jar unavailable")?;
                for value in headers.get_all(header::SET_COOKIE) {
                    if let Ok(line) = value.to_str() {
                        jar.receive(&url, line)
                    }
                }
            }
        }
        if response.status() == 401
            && !digest_sent
            && let Some((user, password)) = &opts.digest
        {
            let text = headers
                .get_all(header::WWW_AUTHENTICATE)
                .iter()
                .filter_map(|v| v.to_str().ok())
                .find(|s| {
                    s.get(..7)
                        .is_some_and(|v| v.eq_ignore_ascii_case("Digest "))
                })
                .ok_or("Server did not offer Digest authentication")?;
            let mut prompt =
                digest_auth::WwwAuthenticateHeader::parse(&format!("Digest {}", &text[7..]))
                    .map_err(|_| "Unsupported Digest challenge")?;
            let context = digest_auth::AuthContext::new_with_method(
                user.as_str(),
                password.as_str(),
                uri,
                Some(
                    entity
                        .replay
                        .as_deref()
                        .ok_or("File upload cannot automatically replay a Digest challenge. Use a pre-authorized endpoint or a replayable in-memory body.")?,
                ),
                template.method().as_str().into(),
            );
            let answer = prompt
                .respond(&context)
                .map_err(|_| "Unsupported Digest mode")?;
            challenge = Some(
                answer
                    .to_header_string()
                    .parse()
                    .map_err(|_| "Invalid Digest response")?,
            );
            continue;
        }
        if opts.redirects
            && matches!(response.status().as_u16(), 301 | 302 | 303 | 307 | 308)
            && let Some(location) = headers.get(header::LOCATION)
        {
            if opts.body.is_some() {
                return Err("Redirect paused. Resending can repeat the operation and expose the body to another origin. Verify the destination before sending manually.".into());
            }
            if redirects == 5 {
                return Err("Stopped after five redirects".into());
            }
            if !matches!(template.method().as_str(), "GET" | "HEAD") {
                return Err(
                    "Redirect paused. Review the destination before resending this method.".into(),
                );
            }
            let next = url
                .join(location.to_str().map_err(|_| "Invalid redirect")?)
                .map_err(|_| "Invalid redirect")?;
            if !matches!(next.scheme(), "http" | "https")
                || next.password().is_some()
                || !next.username().is_empty()
            {
                return Err("Unsafe redirect".into());
            }
            prevent_downgrade(&url, &next)?;
            changed_origin |= url.origin() != next.origin();
            if changed_origin && opts.tls.policy.restricted() {
                return Err("TLS settings are scoped to the original destination".into());
            }
            if changed_origin && (private || template.headers().keys().any(|k| k != header::HOST)) {
                return Err(
                    "Redirect paused before sending credentials or headers to another origin"
                        .into(),
                );
            }
            url = next;
            url.set_fragment(None);
            let target: Uri = url.as_str().parse().map_err(|_| "Invalid redirect URL")?;
            let host = target
                .authority()
                .ok_or("Missing redirect host")?
                .as_str()
                .parse()
                .map_err(|_| "Invalid redirect host")?;
            template.headers_mut().insert(header::HOST, host);
            *template.uri_mut() = target;
            redirects += 1;
            continue;
        }
        return Ok((
            response,
            tls,
            driver,
            private || opts.tls.policy.restricted(),
            redirects,
        ));
    }
}
pub(super) fn sensitive(s: &str) -> bool {
    markers(s.to_ascii_lowercase().as_bytes())
}
pub(super) fn markers(s: &[u8]) -> bool {
    [
        "token",
        "password",
        "secret",
        "api_key",
        "apikey",
        "api-key",
        "credential",
        "authorization",
        "session",
        "private key",
        "private_key",
        "bearer",
        "basic ",
        "digest ",
        "cookie",
        "passwd",
        "access_key",
        "access-key",
        "accesskey",
        "x-auth",
        "signature",
        "pwd",
        "pass=",
        "auth=",
        "jwt",
        "key=",
    ]
    .iter()
    .any(|key| memchr::memmem::find(s, key.as_bytes()).is_some())
}

fn prevent_downgrade(from: &Url, to: &Url) -> Result<(), String> {
    if from.scheme() == "https" && to.scheme() == "http" {
        return Err("HTTPS downgrade blocked".into());
    }
    Ok(())
}

#[test]
fn https_never_redirects_to_cleartext() {
    let from = Url::parse("https://localhost:9001/").unwrap();
    let to = Url::parse("http://localhost:9001/").unwrap();
    assert!(prevent_downgrade(&from, &to).is_err());
    assert!(prevent_downgrade(&to, &from).is_ok());
}
