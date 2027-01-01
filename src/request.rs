//! Editable templates and validation at the dispatch boundary.
use http_body_util::Empty;
use hyper::body::Bytes;
use hyper::{
    Method, Request, Uri,
    header::{HOST, HeaderName, HeaderValue},
};

#[derive(Clone, serde::Serialize, serde::Deserialize, Debug, Default, PartialEq)]
pub struct Header {
    pub key: String,
    pub value: String,
    pub disabled: bool,
}

#[derive(Clone, serde::Serialize, serde::Deserialize, Debug)]
pub struct Draft {
    /// URL variables generated from individual OpenAPI parameter values.
    #[serde(skip)]
    pub encoded_params: std::sync::Arc<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub socket: Option<Box<crate::ws::Config>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<std::sync::Arc<crate::body::Body>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auth: Option<Box<crate::document::profile::Auth>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tls: Option<Box<crate::tls::Policy>>,
    #[serde(default)]
    pub bypass: bool,
    #[serde(default)]
    pub redirects: bool,
    pub method: String,
    pub url: String,
    pub headers: Vec<Header>,
    #[serde(default)]
    pub params: Vec<Param>,
    #[serde(skip)]
    pub reconcile: bool,
    #[serde(skip)]
    pub header_meta: Vec<Option<String>>,
}

impl Default for Draft {
    fn default() -> Self {
        Self {
            encoded_params: Default::default(),
            socket: None,
            body: None,
            auth: None,
            tls: None,
            bypass: false,
            redirects: false,
            method: "GET".into(),
            url: String::new(),
            headers: vec![],
            params: vec![],
            header_meta: vec![],
            reconcile: false,
        }
    }
}

/// Ordered URL row. None distinguishes a bare key from an empty value.
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Param {
    pub key: String,
    pub value: Option<String>,
    pub disabled: bool,
    pub description: String,
    #[serde(skip)]
    pub original: Option<String>,
}

/// Validated HTTP request, without any references into the editor.
pub struct Plan(
    pub(crate) Request<Empty<Bytes>>,
    pub(crate) crate::access::Options,
);

impl Plan {
    /// One-shot, explicit destination. Publish only a complete download to a new file.
    pub fn save_to(&mut self, path: std::path::PathBuf) {
        self.1.download = Some(path)
    }
    /// Bind explicitly approved local paths in enabled file row order.
    pub fn uploads(
        &mut self,
        paths: Vec<std::path::PathBuf>,
        progress: crate::body::wire::Progress,
    ) {
        self.1.paths = paths;
        self.1.progress = progress;
    }
}
impl Draft {
    /// Whether this draft may send a request body.
    pub fn has_active_body(&self) -> bool {
        self.body.as_ref().is_some_and(|b| b.is_active())
    }

    /// Reject unsupported semantics before scheduling either network or save.
    pub fn plan(&self) -> Result<Plan, String> {
        if self.socket.is_some() {
            return Err("Use Connect for WebSockets".into());
        }
        if self.body.is_some() || self.auth.is_some() || self.tls.is_some() {
            return crate::access::Operation::prepare(self, &Default::default(), &[])?
                .finish(&Default::default(), None);
        }
        let method: Method = self.method.parse().map_err(|_| "Invalid HTTP method")?;
        if method == Method::CONNECT {
            return Err("CONNECT tunnels are unsupported".into());
        }
        if self.url.contains("{{") || self.url.contains('#') {
            return Err("Resolve variables and remove URL fragments before sending".into());
        }
        let mut wire = String::with_capacity(self.url.len());
        for byte in self.url.bytes() {
            if byte >= 128 || byte == b' ' {
                use std::fmt::Write;
                let _ = write!(wire, "%{byte:02X}");
            } else {
                wire.push(char::from(byte))
            }
        }
        let uri: Uri = wire
            .parse()
            .map_err(|_| "Enter a valid absolute HTTP or HTTPS URL")?;
        if !matches!(uri.scheme_str(), Some("http" | "https")) {
            return Err("Use http:// or https://".into());
        }
        if uri
            .path()
            .split('/')
            .any(|part| part.starts_with(':') && part.len() > 1)
        {
            return Err("Resolve path variables before sending".into());
        }
        let authority = uri.authority().ok_or("Missing host")?;
        if authority.as_str().contains('@')
            || authority.host().is_empty()
            || (authority.as_str() != authority.host() && authority.port_u16().is_none())
        {
            return Err("Invalid host, port or embedded credentials".into());
        }
        let mut builder = Request::builder()
            .method(method)
            .header(HOST, authority.as_str());
        for (i, h) in self.headers.iter().enumerate().filter(|(_, h)| !h.disabled) {
            let name = HeaderName::from_bytes(h.key.as_bytes())
                .map_err(|_| format!("Invalid header name on row {}", i + 1))?;
            if matches!(
                name.as_str(),
                "host"
                    | "content-length"
                    | "transfer-encoding"
                    | "connection"
                    | "upgrade"
                    | "keep-alive"
                    | "te"
                    | "trailer"
                    | "proxy-connection"
            ) {
                return Err(format!("{name} is managed by the transport"));
            }
            if h.value.contains("{{") || h.value.chars().any(char::is_control) {
                return Err(format!(
                    "Unresolved variable or control character in {}",
                    name
                ));
            }
            let value =
                HeaderValue::from_str(&h.value).map_err(|_| format!("Invalid value for {name}"))?;
            builder = builder.header(name, value);
        }
        builder
            .uri(uri)
            .body(Empty::new())
            .map(|req| {
                Plan(
                    req,
                    crate::access::Options {
                        redirects: self.redirects,
                        ..Default::default()
                    },
                )
            })
            .map_err(|e| e.to_string())
    }
}

impl Param {
    fn parse(pair: &str) -> Self {
        let (key, value) = match pair.split_once('=') {
            Some((k, v)) => (k, Some(v.to_owned())),
            None => (pair, None),
        };
        Self {
            key: key.into(),
            value,
            ..Default::default()
        }
    }
    fn render(&self) -> String {
        let mut key = self
            .key
            .replace('&', "%26")
            .replace('=', "%3D")
            .replace('#', "%23");
        if let Some(value) = &self.value {
            key.push('=');
            key.push_str(&value.replace('&', "%26").replace('#', "%23"))
        }
        key
    }
}
impl Draft {
    /// Reconcile raw edits with disabled rows and metadata on surviving occurrences.
    pub fn parse_url(&mut self) {
        let query = self
            .url
            .split('#')
            .next()
            .unwrap_or("")
            .split_once('?')
            .map(|(_, q)| q);
        let mut fresh: Vec<_> = query
            .into_iter()
            .flat_map(|q| q.split('&'))
            .map(Param::parse)
            .collect();
        if self
            .params
            .iter()
            .all(|p| !p.disabled && p.original.is_none() && p.description.is_empty())
        {
            self.params = fresh;
            return;
        }
        // Claim surviving pairs before matching edited values. This keeps descriptions
        // attached to the right occurrence when an earlier key disappears.
        use std::collections::{HashMap, VecDeque};
        let old = std::mem::take(&mut self.params);
        let mut exact = HashMap::<_, VecDeque<usize>>::new();
        let mut claimed = vec![false; old.len()];
        for (i, p) in old.iter().enumerate().filter(|(_, p)| !p.disabled) {
            exact.entry(p.render()).or_default().push_back(i);
        }
        let mut sources: Vec<_> = fresh
            .iter()
            .map(|p| {
                let i = exact.get_mut(&p.render())?.pop_front()?;
                claimed[i] = true;
                Some(i)
            })
            .collect();
        let mut keys = HashMap::<_, VecDeque<usize>>::new();
        for (i, p) in old
            .iter()
            .enumerate()
            .filter(|(i, p)| !p.disabled && !claimed[*i])
        {
            keys.entry(p.key.as_str()).or_default().push_back(i);
        }
        for (p, source) in fresh.iter().zip(&mut sources) {
            if source.is_none()
                && let Some(i) = keys.get_mut(p.key.as_str()).and_then(VecDeque::pop_front)
            {
                *source = Some(i);
                claimed[i] = true;
            }
        }
        let enabled: Vec<_> = old
            .iter()
            .enumerate()
            .filter_map(|(i, p)| (!p.disabled).then_some(i))
            .collect();
        let fresh_len = fresh.len();
        for (j, (p, source)) in fresh.iter_mut().zip(sources).enumerate() {
            let renamed =
                || (fresh_len == enabled.len() && !claimed[enabled[j]]).then(|| enabled[j]);
            if let Some(i) = source.or_else(renamed) {
                p.original.clone_from(&old[i].original);
                p.description.clone_from(&old[i].description);
            }
        }
        let mut fresh = fresh.into_iter();
        let mut next = Vec::new();
        for row in old {
            if row.disabled {
                next.push(row)
            } else if let Some(item) = fresh.next() {
                next.push(item)
            }
        }
        next.extend(fresh);
        self.params = next;
    }
    /// Only escape query delimiters introduced by a table edit. Keep existing escapes intact.
    pub fn rebuild_url(&mut self) {
        let (base, frag) = self
            .url
            .split_once('#')
            .map_or((self.url.as_str(), None), |(a, b)| (a, Some(b)));
        let mut text = base.split('?').next().unwrap_or("").to_owned();
        let mut sep = '?';
        for row in self.params.iter().filter(|r| !r.disabled) {
            text.push(sep);
            sep = '&';
            text.push_str(&row.render())
        }
        if let Some(frag) = frag {
            text.push('#');
            text.push_str(frag)
        }
        self.url = text;
    }
}

impl PartialEq for Param {
    fn eq(&self, b: &Self) -> bool {
        self.key == b.key
            && self.value == b.value
            && self.disabled == b.disabled
            && self.description == b.description
    }
}
impl PartialEq for Draft {
    fn eq(&self, b: &Self) -> bool {
        self.socket == b.socket
            && self.body == b.body
            && self.tls == b.tls
            && self.auth == b.auth
            && self.bypass == b.bypass
            && self.redirects == b.redirects
            && self.method == b.method
            && self.url == b.url
            && self.headers == b.headers
            && self.params == b.params
            && self.reconcile == b.reconcile
    }
}
