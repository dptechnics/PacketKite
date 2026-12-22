//! Single-use streaming files. Memory-only entities can be replayed for Digest.
use super::{Body, Mode};
use http_body_util::{BodyExt, Full, StreamBody, combinators::UnsyncBoxBody};
use hyper::{
    HeaderMap,
    body::{Bytes, Frame},
    header::{CONTENT_LENGTH, CONTENT_TYPE},
};
use std::{
    io,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};
use tokio::io::AsyncReadExt;
pub type Upload = UnsyncBoxBody<Bytes, io::Error>;
#[derive(Default, Clone)]
pub struct Progress(
    pub Arc<AtomicU64>,
    pub Arc<AtomicU64>,
    pub Arc<AtomicU64>,
    pub Arc<std::sync::OnceLock<Vec<u8>>>,
);
struct Shared(Arc<Body>);
impl AsRef<[u8]> for Shared {
    fn as_ref(&self) -> &[u8] {
        if matches!(self.0.mode, Mode::Cbor | Mode::Hex) {
            &self.0.bytes
        } else {
            self.0.text.as_bytes()
        }
    }
}
enum Part {
    Data(Bytes),
    File(tokio::fs::File, u64),
}
struct Parts(Vec<Part>, u64);
impl Parts {
    fn add(&mut self, bytes: impl Into<Bytes>) {
        let b = bytes.into();
        self.1 += b.len() as u64;
        self.0.push(Part::Data(b))
    }
    async fn file(&mut self, path: &PathBuf) -> Result<(), String> {
        if !tokio::fs::metadata(path).await.is_ok_and(|m| m.is_file()) {
            return Err("Cannot open upload. Choose a regular file.".into());
        }
        let f = tokio::fs::File::open(path)
            .await
            .map_err(|_| "Cannot open upload. Select the local file again.")?;
        let meta = f
            .metadata()
            .await
            .map_err(|_| "Cannot inspect selected file")?;
        if !meta.is_file() || meta.len() > 1 << 44 {
            return Err("Select a regular file up to 16 TiB".into());
        }
        self.1 = self.1.checked_add(meta.len()).ok_or("Upload too large")?;
        self.0.push(Part::File(f, meta.len()));
        Ok(())
    }
}
fn quoted(s: &str) -> Result<String, String> {
    if s.chars().any(char::is_control) {
        return Err("Control character in multipart field".into());
    }
    Ok(s.replace('\\', "\\\\").replace('"', "%22"))
}
fn full(b: Bytes) -> Upload {
    Full::new(b).map_err(|e| match e {}).boxed_unsync()
}
pub(crate) struct Entity {
    pub replay: Option<Bytes>,
    stream: Option<Upload>,
}
impl Entity {
    pub fn take(&mut self) -> Result<Upload, String> {
        self.stream
            .take()
            .or_else(|| self.replay.clone().map(full))
            .ok_or_else(|| "File upload requires a new Send. Automatic replay blocked.".into())
    }
    pub async fn prepare(
        body: Option<&Arc<Body>>,
        headers: &mut HeaderMap,
        paths: &[PathBuf],
        progress: Progress,
    ) -> Result<Self, String> {
        if headers.get_all(CONTENT_TYPE).iter().count() > 1 {
            return Err("Keep one enabled Content-Type".into());
        }
        let memory = |b: Bytes| Self {
            replay: Some(b),
            stream: None,
        };
        let Some(body) = body.filter(|b| !b.disabled && b.mode != Mode::None) else {
            return Ok(memory(Bytes::new()));
        };
        let mut mime = body.mode.mime().to_owned();
        let mut p = Parts(vec![], 0);
        if paths.len() > 64 {
            return Err("Select at most 64 files per send".into());
        }
        let mut files = paths.iter();
        match body.mode {
            Mode::Json | Mode::Text | Mode::Xml | Mode::Hex | Mode::Cbor => {
                p.add(Bytes::from_owner(Shared(body.clone())))
            }
            Mode::Graphql => {
                let mut text = format!(
                    "{{\"query\":{}",
                    serde_json::Value::String(body.text.clone())
                );
                if !body.variables.trim().is_empty() {
                    let raw = body.variables.trim();
                    if !raw.starts_with('{')
                        || serde_json::from_str::<&serde_json::value::RawValue>(raw).is_err()
                    {
                        return Err("GraphQL variables must resolve to a JSON object".into());
                    }
                    text.push_str(",\"variables\":");
                    text.push_str(raw)
                }
                if !body.operation.is_empty() {
                    text.push_str(",\"operationName\":");
                    text.push_str(&serde_json::Value::String(body.operation.clone()).to_string())
                }
                text.push('}');
                p.add(text)
            }
            Mode::Form => {
                let mut s = url::form_urlencoded::Serializer::new(String::new());
                for r in body.rows.iter().filter(|r| !r.disabled) {
                    s.append_pair(&r.key, &r.value);
                }
                p.add(s.finish())
            }
            Mode::File => {
                p.file(files.next().ok_or("Select and approve a local upload")?)
                    .await?
            }
            Mode::Multipart => {
                if headers.contains_key(CONTENT_TYPE) {
                    return Err(
                        "Disable manual Content-Type to generate the multipart boundary".into(),
                    );
                }
                let mut rnd = [0u8; 20];
                aws_lc_rs::rand::fill(&mut rnd).map_err(|_| "Cannot create multipart boundary")?;
                let boundary = rnd.iter().map(|b| format!("{b:02x}")).collect::<String>();
                mime.push_str(&format!("; boundary={boundary}"));
                for r in body.rows.iter().filter(|r| !r.disabled) {
                    let mut head = format!(
                        "--{boundary}\r\nContent-Disposition: form-data; name=\"{}\"",
                        quoted(&r.key)?
                    );
                    let path = if r.file {
                        let path = files
                            .next()
                            .ok_or("Select and approve each multipart file")?;
                        let name = if r.filename.is_empty() {
                            path.file_name()
                                .and_then(|s| s.to_str())
                                .ok_or("Specify a filename")?
                        } else {
                            &r.filename
                        };
                        if name.contains(['/', '\\']) {
                            return Err("Use a filename without a directory".into());
                        }
                        head.push_str(&format!("; filename=\"{}\"", quoted(name)?));
                        Some(path)
                    } else {
                        None
                    };
                    if !r.mime.is_empty() {
                        if !r.mime.is_ascii() || r.mime.chars().any(char::is_control) {
                            return Err("Invalid part Content-Type".into());
                        }
                        head.push_str(&format!("\r\nContent-Type: {}", r.mime))
                    }
                    head.push_str("\r\n\r\n");
                    p.add(head);
                    if let Some(path) = path {
                        p.file(path).await?
                    } else {
                        p.add(r.value.clone())
                    }
                    p.add("\r\n")
                }
                p.add(format!("--{boundary}--\r\n"))
            }
            _ => return Err("Invalid body mode".into()),
        }
        if files.next().is_some() {
            return Err("Upload authorization changed".into());
        }
        if !headers.contains_key(CONTENT_TYPE) {
            headers.insert(CONTENT_TYPE, mime.parse().map_err(|_| "Invalid body type")?);
        }
        headers.insert(CONTENT_LENGTH, p.1.into());
        if paths.is_empty() {
            let mut data = Vec::new();
            for part in p.0 {
                if let Part::Data(b) = part {
                    if b.len() as u64 == p.1 {
                        return Ok(memory(b));
                    }
                    data.extend_from_slice(&b)
                }
            }
            return Ok(memory(data.into()));
        }
        progress.1.store(p.1, Ordering::Relaxed);
        let stream = async_stream::try_stream! {
        for part in p.0{match part{
        Part::Data(data)=>{progress.0.fetch_add(data.len() as u64,Ordering::Relaxed);yield Frame::data(data)},
        Part::File(mut f,mut remaining)=>{while remaining>0{
        let mut buf=vec![0;remaining.min(65536) as usize];f.read_exact(&mut buf).await?;remaining-=buf.len() as u64;
        progress.0.fetch_add(buf.len() as u64,Ordering::Relaxed);yield Frame::data(Bytes::from(buf));
        }}
        }}
        };
        Ok(Self {
            stream: Some(StreamBody::new(stream).boxed_unsync()),
            replay: None,
        })
    }
}
