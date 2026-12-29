//! Privacy boundary for ephemeral HTTP history. No plan, credentials, or live
//! reply is retained. The transport's private spool budget also covers small replies.
use super::{Plan, Reply, hops};
use crate::body::{
    Mode,
    store::{Pack, Spool},
};
use std::sync::Arc;

pub type Headers = Vec<(String, String)>;

fn suspect(s: &str) -> bool {
    let lower = s.to_ascii_lowercase();
    hops::markers(lower.as_bytes()) || matches!(lower.as_str(), "key" | "pass" | "auth" | "pwd")
}

pub(super) fn private_path(path: &str) -> bool {
    // Decode each segment independently, including encoded slash separators.
    if path.len() > 2048 {
        return true;
    }
    let encoded = format!("p={}", path.replace('&', "%26"));
    let Some((_, path)) = url::form_urlencoded::parse(encoded.as_bytes()).next() else {
        return true;
    };
    let path = path.to_ascii_lowercase();
    suspect(&path)
        || path.split('/').any(|p| {
            matches!(
                p,
                "auth"
                    | "login"
                    | "signin"
                    | "oauth"
                    | "authorize"
                    | "key"
                    | "keys"
                    | "basic"
                    | "bearer"
                    | "digest"
                    | "pass"
                    | "pwd"
            ) || p.len() > 48
        })
}

fn headers<'a>(items: impl Iterator<Item = (&'a str, &'a str)>) -> Headers {
    items
        .take(32)
        .map(|(k, v)| {
            let safe = matches!(
                k,
                "accept"
                    | "content-type"
                    | "content-length"
                    | "content-encoding"
                    | "date"
                    | "cache-control"
                    | "connection"
                    | "accept-encoding"
            ) && v.len() <= 128
                && !suspect(v);
            (
                k.chars().take(64).collect(),
                if safe { v } else { "[redacted]" }.to_owned(),
            )
        })
        .collect()
}

/// Bounded, sanitized snapshot of the original logical request before redirects.
pub struct Request {
    pub method: String,
    pub query: Headers,
    pub size: Option<usize>,
    pub url: String,
    pub headers: Headers,
    pub text: Option<String>,
    pub mime: String,
    pub omitted: bool,
    private: bool,
}
impl Request {
    /// Capture only on the dispatch worker. Protected substitutions can occur
    /// anywhere, including in header names and URL paths. The method is a literal.
    pub fn capture(plan: &Plan) -> Self {
        let r = &plan.0;
        let opts = &plan.1;
        let mut out = Self {
            query: vec![],
            size: None,
            method: r.method().as_str().chars().take(32).collect(),
            url: "https://redacted.invalid/".into(),
            headers: vec![],
            text: None,
            mime: String::new(),
            omitted: opts
                .body
                .as_ref()
                .is_some_and(|b| !b.disabled && b.mode != Mode::None),
            private: true,
        };
        if opts.protected || opts.tls.policy.restricted() {
            return out;
        }

        let uri = r.uri().to_string();
        if uri.len() > 2048 {
            return out;
        }
        let Ok(mut url) = url::Url::parse(&uri) else {
            return out;
        };
        if !url.username().is_empty() || url.password().is_some() || private_path(url.path()) {
            return out;
        }
        let query = url.query().is_some();
        if query {
            out.query = url
                .query_pairs()
                .take(32)
                .map(|(k, _)| {
                    let name = match k.as_ref() {
                        "page" | "limit" | "offset" | "q" | "tag" | "sort" | "search" | "id"
                        | "filter" | "api_key" | "token" | "key" => k.into_owned(),
                        _ => "[redacted]".into(),
                    };
                    (name, "[redacted]".into())
                })
                .collect();
            url.set_query(None);
            url.query_pairs_mut().extend_pairs(&out.query);
        }
        url.set_fragment(None);
        out.url = url.into();
        out.headers = headers(
            r.headers()
                .iter()
                .map(|(k, v)| (k.as_str(), v.to_str().unwrap_or(""))),
        );
        out.private = query
            || r.headers().iter().any(|(k, v)| {
                !matches!(
                    k.as_str(),
                    "host" | "accept" | "content-type" | "accept-encoding" | "cache-control"
                ) || v.to_str().map_or(true, suspect)
            });
        if let Some(b) = opts
            .body
            .as_ref()
            .filter(|b| !b.disabled && b.mode != Mode::None)
        {
            out.mime = out
                .headers
                .iter()
                .find(|(k, v)| k == "content-type" && v != "[redacted]")
                .map_or_else(|| b.mode.mime().into(), |(_, v)| v.clone());
            out.size = match b.mode {
                Mode::Json | Mode::Text | Mode::Xml => Some(b.text.len()),
                Mode::Cbor | Mode::Hex => Some(b.bytes.len()),
                _ => None,
            };
            if !out.private
                && matches!(b.mode, Mode::Json | Mode::Text | Mode::Xml)
                && b.text.len() <= 8192
                && !suspect(&b.text)
            {
                out.text = Some(b.text.clone());
                out.omitted = false;
            } else if b.mode == Mode::Form
                && !out.private
                && b.rows
                    .iter()
                    .filter(|r| !r.disabled)
                    .try_fold(0usize, |sum, r| {
                        let size = sum + r.key.len() + r.value.len() + 2;
                        (size <= 8192 && !suspect(&r.key) && !suspect(&r.value)).then_some(size)
                    })
                    .is_some()
            {
                let form = url::form_urlencoded::Serializer::new(String::new())
                    .extend_pairs(
                        b.rows
                            .iter()
                            .filter(|r| !r.disabled)
                            .map(|r| (&r.key, &r.value)),
                    )
                    .finish();
                out.size = Some(form.len());
                if form.len() <= 8192 && !suspect(&form) {
                    out.text = Some(form);
                    out.omitted = false;
                } else {
                    out.private = true;
                }
            } else {
                out.private = true
            }
        } else {
            out.omitted = false
        }
        out
    }

    /// Share full spools and move safe preview copies to private temporary storage.
    pub async fn response(&self, r: &Reply, pack: &Pack) -> Response {
        let private = self.private
            || r.sensitive
            || r.omitted
            || r.redirects > 0
            || r.headers.lines().any(|line| line.starts_with("location: "));
        let mut body = None;
        let mut fields = headers(r.headers.lines().filter_map(|s| s.split_once(": ")));
        if private {
            fields.retain(|(k, _)| {
                matches!(
                    k.as_str(),
                    "content-type" | "content-length" | "date" | "set-cookie" | "location"
                )
            });
            for (_, v) in &mut fields {
                *v = "[redacted]".into();
            }
        }
        if !private {
            body = r.spool.clone();
            if body.is_none() && !r.preview.is_empty() {
                body = pack.append(&r.preview).await;
            }
        }
        let note = if private {
            "Omitted for privacy"
        } else if r.interrupted.is_some() {
            "Interrupted transfer"
        } else if body.as_ref().map_or(0, |b| b.size()) < r.bytes {
            "Incomplete or unavailable body"
        } else {
            ""
        };
        Response {
            redirects: r.redirects,
            interrupted: r.interrupted.as_ref().map(|s| {
                if s.contains("timed out") {
                    "Timed out"
                } else {
                    "Interrupted transfer"
                }
            }),
            status: r.status.as_u16(),
            version: format!("{:?}", r.version),
            bytes: r.bytes,
            headers: fields,
            body,
            note,
        }
    }
}
/// Redacted final response. Read body bytes only on blocking workers.
pub struct Response {
    pub redirects: u8,
    pub interrupted: Option<&'static str>,
    pub status: u16,
    pub version: String,
    pub bytes: u64,
    pub headers: Headers,
    pub body: Option<Arc<Spool>>,
    pub note: &'static str,
}
