//! Resolve one immutable template in its owning collection, then build a private wire plan.
use crate::{
    document::profile::{Auth, Profile},
    request::{Draft, Header, Plan},
};
use base64::{Engine, engine::general_purpose::STANDARD};
use cookie_store::{CookieDomain, CookieStore, RawCookie};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{Arc, Mutex},
};
use url::Url;

pub type Answers = BTreeMap<String, String>;
#[derive(Default)]
pub struct Jar {
    pub disabled: bool,
    pub store: CookieStore,
}
pub type SharedJar = Arc<Mutex<Jar>>;
impl Jar {
    pub fn receive(&mut self, url: &Url, line: &str) {
        if self.disabled || line.len() > 4096 {
            return;
        }
        let Ok(cookie) = RawCookie::parse(line) else {
            return;
        };
        if cookie.secure() == Some(true) && url.scheme() != "https" {
            return;
        }
        if cookie.name().starts_with("__Secure-") && cookie.secure() != Some(true) {
            return;
        }
        if cookie.name().starts_with("__Host-")
            && (cookie.secure() != Some(true)
                || cookie.domain().is_some()
                || cookie.path() != Some("/"))
        {
            return;
        }
        if let Some(domain) = cookie.domain() {
            let Ok(url::Host::Domain(host)) = url::Host::parse(domain) else {
                return;
            };
            if psl::domain_str(&host).is_none() {
                return;
            }
        }
        let Ok(parsed) = cookie_store::Cookie::try_from_raw_cookie(&cookie, url) else {
            return;
        };
        if url.scheme() != "https"
            && self.store.iter_unexpired().any(|c| {
                c.name() == parsed.name()
                    && c.secure() == Some(true)
                    && c.domain == parsed.domain
                    && c.path == parsed.path
            })
        {
            return;
        }
        if self.store.iter_any().count() >= 512 {
            let remove = self
                .store
                .iter_any()
                .find(|c| c.is_expired())
                .or_else(|| self.store.iter_any().next())
                .map(cookie_id);
            if let Some((domain, path, name)) = remove {
                self.store.remove(&domain, &path, &name);
            }
        }
        let _ = self.store.insert_raw(&cookie, url);
    }
    pub fn header(&self, url: &Url) -> String {
        if self.disabled {
            return String::new();
        }
        let mut cookies = self.store.matches(url);
        cookies.retain(|c| url.scheme() == "https" || c.secure() != Some(true));
        cookies.sort_by_key(|c| std::cmp::Reverse(c.path.as_ref().len()));
        cookies
            .into_iter()
            .map(|c| format!("{}={}", c.name(), c.value()))
            .collect::<Vec<_>>()
            .join("; ")
    }
}
pub fn cookie_id(c: &cookie_store::Cookie<'_>) -> (String, String, String) {
    (
        match &c.domain {
            CookieDomain::HostOnly(d) | CookieDomain::Suffix(d) => d.clone(),
            _ => String::new(),
        },
        c.path.as_ref().into(),
        c.name().into(),
    )
}

#[derive(Default, Clone)]
pub(crate) struct Options {
    pub body: Option<std::sync::Arc<crate::body::Body>>,
    pub paths: Vec<std::path::PathBuf>,
    pub download: Option<std::path::PathBuf>,
    pub progress: crate::body::wire::Progress,
    pub tls: Box<crate::tls::Context>,
    pub digest: Option<(String, String)>,
    pub query: Option<(String, String)>,
    pub jar: Option<SharedJar>,
    pub redirects: bool,
    pub protected: bool,
}

/// Preparation discovers referenced names without contacting the credential backend.
/// A GUI snapshot validated for origin and credentials, awaiting lazy body resolution.
pub struct Pending(Operation, Option<std::sync::Arc<crate::body::Body>>);
impl Pending {
    pub fn capture(d: &Draft, p: &Profile, folder: &[usize]) -> Result<Self, String> {
        let mut head = d.clone();
        let body = head.body.take();
        Ok(Self(Operation::prepare(&head, p, folder)?, body))
    }
    pub fn prepare(self) -> Result<Operation, String> {
        let Self(mut op, body) = self;
        if let Some(b) = body {
            op.draft.body = Some(if b.lazy.is_some() {
                std::sync::Arc::new(b.open()?)
            } else {
                b
            });
            op.required = op.resolve(None)?.2;
        }
        Ok(op)
    }
}
pub struct Operation {
    pub tls: crate::tls::Policy,
    draft: Draft,
    auth: Auth,
    vars: Vec<crate::document::profile::Variable>,
    pub required: BTreeSet<String>,
    pub origin: String,
}
struct Resolver<'a> {
    vars: &'a [crate::document::profile::Variable],
    answers: Option<&'a Answers>,
    required: BTreeSet<String>,
    remaining: usize,
    steps: usize,
}
impl Resolver<'_> {
    fn expand(&mut self, mut text: &str, stack: &mut Vec<String>) -> Result<String, String> {
        if stack.len() > 16 {
            return Err("Variable nesting exceeds 16 levels".into());
        }
        let mut output = String::new();
        while let Some((before, tail)) = text.split_once("{{") {
            self.steps += 1;
            if self.steps > 4096 {
                return Err("Too many variable references".into());
            }
            self.consume(before.len())?;
            output.push_str(before);
            let (name, rest) = tail
                .split_once("}}")
                .ok_or("Close the variable placeholder with }}")?;
            if name.contains('\0') {
                return Err("Invalid variable name".into());
            }
            if stack.iter().any(|s| s == name) {
                return Err("Circular collection variable reference".into());
            }
            let mut found = self.vars.iter().filter(|v| !v.disabled && v.name == name);
            let v = found.next().ok_or_else(|| {
                format!("Define or enable {{{{{name}}}}} in Collection settings → Variables")
            })?;
            if found.next().is_some() {
                return Err("Duplicate enabled variable names".into());
            }
            if v.ask {
                self.required.insert(name.into());
                let secret = match self.answers {
                    None => "placeholder",
                    Some(map) => map
                        .get(name)
                        .filter(|s| !s.is_empty())
                        .ok_or("Protected value required")?,
                };
                self.consume(secret.len())?;
                output.push_str(secret)
            } else {
                stack.push(name.into());
                output.push_str(&self.expand(&v.value, stack)?);
                stack.pop();
            }
            text = rest;
        }
        self.consume(text.len())?;
        output.push_str(text);
        Ok(output)
    }
    fn consume(&mut self, n: usize) -> Result<(), String> {
        self.remaining = self
            .remaining
            .checked_sub(n)
            .ok_or("Expanded fields exceed 1 MiB")?;
        Ok(())
    }
}
impl Operation {
    /// Resolve only JSON string values on an ephemeral namespace CONNECT
    /// copy. The discovery pass collects the same Ask-on-use IDs as HTTP.
    pub fn namespace_auth(
        &mut self,
        template: &str,
        answers: Option<&Answers>,
    ) -> Result<String, String> {
        if template.is_empty() {
            return Ok(String::new());
        }
        if template.len() > 65536 {
            return Err("Namespace auth exceeds 64 KiB".into());
        }
        let mut value: serde_json::Value =
            serde_json::from_str(template).map_err(|_| "Invalid namespace auth JSON")?;
        if !value.is_object() {
            return Err("Namespace auth must be a JSON object".into());
        }
        let mut r = Resolver {
            vars: &self.vars,
            answers,
            required: Default::default(),
            remaining: 65536,
            steps: 0,
        };
        fn visit(v: &mut serde_json::Value, r: &mut Resolver) -> Result<(), String> {
            match v {
                serde_json::Value::Object(o) => {
                    for x in o.values_mut() {
                        visit(x, r)?
                    }
                }
                serde_json::Value::Array(a) => {
                    for x in a {
                        visit(x, r)?
                    }
                }
                serde_json::Value::String(s) => *s = r.expand(s, &mut vec![])?,
                _ => {}
            }
            Ok(())
        }
        visit(&mut value, &mut r)?;
        self.required.extend(r.required);
        Ok(value.to_string())
    }

    pub fn prepare(d: &Draft, p: &Profile, folder: &[usize]) -> Result<Self, String> {
        let fallback = Auth::default();
        let (auth, _) = p.effective(folder, d.auth.as_deref().unwrap_or(&fallback));
        if !auth.supported() {
            return Err(
                "Unsupported authentication. Select a supported override before sending.".into(),
            );
        }
        if p.incompatible {
            return Err(
                "Review the unsupported collection variable extension before sending".into(),
            );
        }
        let mut op = Self {
            tls: crate::tls::Policy::effective(p.tls.as_deref(), d.tls.as_deref()),
            draft: d.clone(),
            auth: auth.clone(),
            vars: p.variables.clone(),
            required: Default::default(),
            origin: String::new(),
        };
        if let Some(b) = &op.draft.body
            && b.lazy.is_some()
        {
            op.draft.body = Some(std::sync::Arc::new(b.open()?));
        }
        let (draft, _, required) = op.resolve(None)?;
        op.origin = destination(&draft.url)?;
        op.tls.validate()?;
        if op.tls.requires_https() && !op.origin.starts_with("https://") {
            return Err("Use HTTPS for this TLS configuration".into());
        }
        op.required = required;
        Ok(op)
    }
    fn resolve(
        &self,
        answers: Option<&Answers>,
    ) -> Result<(Draft, Auth, BTreeSet<String>), String> {
        let mut r = Resolver {
            vars: &self.vars,
            answers,
            required: Default::default(),
            remaining: 1 << 20,
            steps: 0,
        };
        let mut draft = self.draft.clone();
        draft.auth = None;
        draft.tls = None;
        let mut auth = self.auth.clone();
        let mut expand_url = |mut t: &str| -> Result<String, String> {
            if draft.encoded_params.is_empty() {
                return r.expand(t, &mut vec![]);
            }
            let mut out = String::new();
            while let Some((before, tail)) = t.split_once("{{") {
                let (name, rest) = tail.split_once("}}").ok_or("Unclosed URL variable")?;
                out.push_str(before);
                let expanded = r.expand(&format!("{{{{{name}}}}}"), &mut vec![])?;
                if draft.encoded_params.iter().any(|v| v == name) {
                    for b in expanded.bytes() {
                        if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
                            out.push(b as char)
                        } else {
                            use std::fmt::Write;
                            let _ = write!(out, "%{b:02X}");
                        }
                    }
                } else {
                    out.push_str(&expanded)
                }
                t = rest;
            }
            out.push_str(t);
            Ok(out)
        };
        // Keep authored separators and escapes. Replacements in one query
        // field must not inject another field or turn data into a fragment.
        if draft.url.contains('#') {
            return Err("Remove URL fragments before sending".into());
        }
        if let Some((base, query)) = draft.url.split_once('?') {
            let mut url = expand_url(base)?;
            let mut separator = '?';
            for field in query.split('&') {
                url.push(separator);
                separator = '&';
                let (key, value) = field
                    .split_once('=')
                    .map_or((field, None), |(k, v)| (k, Some(v)));
                url.push_str(
                    &expand_url(key)?
                        .replace('&', "%26")
                        .replace('=', "%3D")
                        .replace('#', "%23"),
                );
                if let Some(v) = value {
                    url.push('=');
                    url.push_str(&expand_url(v)?.replace('&', "%26").replace('#', "%23"));
                }
            }
            draft.url = url;
        } else {
            draft.url = expand_url(&draft.url)?;
        }
        for h in draft
            .headers
            .iter_mut()
            .filter(|h| !h.disabled && h.key.eq_ignore_ascii_case("cookie"))
        {
            h.value = expand_url(&h.value)?;
        }
        let mut expand = |t: &str| r.expand(t, &mut vec![]);
        for h in draft
            .headers
            .iter_mut()
            .filter(|h| !h.disabled && !h.key.eq_ignore_ascii_case("cookie"))
        {
            h.key = expand(&h.key)?;
            h.value = expand(&h.value)?;
        }
        if auth.kind != "noauth" {
            if auth.kind != "bearer" {
                auth.user = expand(&auth.user)?
            }
            auth.secret = expand(&auth.secret)?;
        }
        if let Some(body) = &mut draft.body
            && body.needs_resolution()
        {
            std::sync::Arc::make_mut(body).resolve(expand)?;
        }
        Ok((draft, auth, r.required))
    }
    pub fn upload_tokens(&self) -> Vec<String> {
        self.draft
            .body
            .iter()
            .filter(|b| b.is_active())
            .flat_map(|b| b.rows.iter())
            .filter(|r| r.file && !r.disabled)
            .map(|r| r.token.clone())
            .collect()
    }
    pub fn finish(self, answers: &Answers, jar: Option<SharedJar>) -> Result<Plan, String> {
        let (mut d, a, _) = self.resolve(Some(answers))?;
        if destination(&d.url)? != self.origin {
            return Err("Protected values cannot change the destination".into());
        }
        let mut opts = Options {
            body: d.body.take().filter(|b| b.is_active()),
            jar: if d.bypass { None } else { jar },
            redirects: d.redirects,
            protected: !self.required.is_empty() || a.kind != "noauth",
            ..Default::default()
        };
        let manual = |name: &str| {
            d.headers
                .iter()
                .any(|h| !h.disabled && h.key.eq_ignore_ascii_case(name))
        };
        if a.kind != "noauth" && manual("authorization") {
            return Err("Manual Authorization conflicts with generated authentication".into());
        }
        let generated = match a.kind.as_str() {
            "noauth" => None,
            "basic" => {
                if a.user.contains(':') {
                    return Err("Basic username cannot contain a colon".into());
                }
                Some((
                    "Authorization".into(),
                    format!(
                        "Basic {}",
                        STANDARD.encode(format!("{}:{}", a.user, a.secret))
                    ),
                ))
            }
            "bearer" => {
                if a.secret.trim().is_empty() {
                    return Err("Bearer token required".into());
                }
                Some(("Authorization".into(), format!("Bearer {}", a.secret)))
            }
            "digest" => {
                if a.user.contains(['"', '\\', '\r', '\n']) {
                    return Err("Unsupported Digest username".into());
                }
                opts.digest = Some((a.user, a.secret));
                None
            }
            "apikey" => {
                if a.user.trim().is_empty() || a.secret.is_empty() {
                    return Err("API key name and value required".into());
                }
                if a.query {
                    opts.query = Some((a.user, a.secret));
                    None
                } else {
                    if manual(&a.user) {
                        return Err("Manual header conflicts with API key".into());
                    }
                    Some((a.user, a.secret))
                }
            }
            _ => return Err("Unsupported authentication".into()),
        };
        if let Some((key, value)) = generated {
            d.headers.push(Header {
                key,
                value,
                disabled: false,
            })
        }
        let mut plan = d.plan().map_err(|e| {
            if opts.protected {
                "Check protected URL, method and headers".to_owned()
            } else {
                e
            }
        })?;
        opts.protected |= plan.0.headers().keys().any(|k| {
            matches!(
                k.as_str(),
                "authorization" | "proxy-authorization" | "cookie" | "x-api-key"
            )
        });
        opts.tls.policy = self.tls;
        plan.1 = opts;
        Ok(plan)
    }
}
fn destination(text: &str) -> Result<String, String> {
    let url = Url::parse(text).map_err(|_| "Enter an absolute HTTP or HTTPS URL")?;
    let authority = text
        .split_once("://")
        .and_then(|(_, part)| part.split(['/', '?', '#']).next())
        .and_then(|s| s.parse::<hyper::http::uri::Authority>().ok())
        .ok_or("Invalid HTTP authority")?;
    if !authority
        .host()
        .eq_ignore_ascii_case(url.host_str().unwrap_or_default())
        || !matches!(url.scheme(), "http" | "https")
        || !url.username().is_empty()
        || url.password().is_some()
        || text.contains('\\')
    {
        return Err("Invalid HTTP destination".into());
    }
    Ok(url.origin().ascii_serialization())
}
