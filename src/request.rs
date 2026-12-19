//! Editable templates and validation at the dispatch boundary.
use http_body_util::Empty;
use hyper::body::Bytes;
use hyper::{
    Method, Request, Uri,
    header::{HOST, HeaderName, HeaderValue},
};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Header {
    pub key: String,
    pub value: String,
    pub disabled: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Draft {
    pub method: String,
    pub url: String,
    pub headers: Vec<Header>,
}

impl Default for Draft {
    fn default() -> Self {
        Self {
            method: "GET".into(),
            url: String::new(),
            headers: vec![],
        }
    }
}

/// Validated HTTP request, without any references into the editor.
pub struct Plan(pub(crate) Request<Empty<Bytes>>);

impl Draft {
    /// Reject unsupported semantics before scheduling either network or save.
    pub fn plan(&self) -> Result<Plan, String> {
        let method: Method = self.method.parse().map_err(|_| "Invalid HTTP method")?;
        if method == Method::CONNECT {
            return Err("CONNECT tunnels are unsupported".into());
        }
        if self.url.contains("{{") || self.url.contains('#') {
            return Err("Resolve variables and remove URL fragments before sending".into());
        }
        let uri: Uri = self
            .url
            .parse()
            .map_err(|_| "Enter a valid absolute HTTP or HTTPS URL")?;
        if !matches!(uri.scheme_str(), Some("http" | "https")) {
            return Err("Use http:// or https://".into());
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
            .map(Plan)
            .map_err(|e| e.to_string())
    }
}
