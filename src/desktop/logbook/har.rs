//! Serialize one completed logical exchange at a time. Never reopen the
//! original download or read a file path supplied by a collection.
use super::{Arc, Slot};
use base64::{Engine, engine::general_purpose::STANDARD};
use packetkite::transport::capture::Headers;
use serde_json::{Value, json};
use std::{io::Write, path::Path};

fn fields(h: &Headers) -> Vec<Value> {
    h.iter()
        .map(|(name, value)| json!({"name":name,"value":value}))
        .collect()
}
pub(super) const PAGE: u64 = 8192;
fn entry(slot: &Slot, page: Option<u64>) -> Result<Value, String> {
    let e = slot.entry.get().ok_or("Request not dispatched")?;
    let t = e.at;
    let date = format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{:03}Z",
        t.year(),
        t.month() as u8,
        t.day(),
        t.hour(),
        t.minute(),
        t.second(),
        t.millisecond()
    );
    let q = &e.request;
    let mut request = json!({"method":q.method,"url":q.url,"httpVersion":"","cookies":[],"headers":fields(&q.headers),"queryString":fields(&q.query),"headersSize":-1,"bodySize":-1,"comment":"Logical request. Query values, credentials and generated fields withheld. Up to 32 headers and query pairs."});
    if let Some(text) = &q.text {
        request["postData"] = json!({"mimeType":q.mime,"text":text});
        request["bodySize"] = json!(text.len());
    } else if q.omitted {
        if let Some(size) = q.size {
            request["bodySize"] = json!(size);
        }
        request["comment"] = json!(format!(
            "Request body omitted for privacy, format or size ({}). Credentials withheld.",
            if q.mime.is_empty() {
                "protected"
            } else {
                &q.mime
            }
        ));
    } else {
        request["bodySize"] = json!(0)
    }
    let mut response = json!({"status":0,"statusText":"","httpVersion":"","headers":[],"cookies":[],"content":{"size":0,"mimeType":"application/octet-stream"},"redirectURL":"","headersSize":-1,"bodySize":-1});
    let result = e.result.get();
    match result.map(|r| &r.reply) {
        Some(Ok(r)) => {
            let mime = r
                .headers
                .iter()
                .find(|(k, v)| k == "content-type" && v != "[redacted]")
                .map_or("application/octet-stream", |(_, v)| v.as_str());
            let mut content = json!({"size":r.bytes,"mimeType":mime,"comment":r.note});
            if let Some(reason) = r.interrupted {
                response["comment"] = json!(reason);
            }
            if r.redirects > 0 || r.headers.iter().any(|(k, _)| k == "location") {
                response["_redirectsFollowed"] = json!(r.redirects);
                response["redirectURL"] = json!("https://redacted.invalid/");
            }
            if let Some(body) = &r.body {
                let start = page.unwrap_or_default();
                if body.size() < r.bytes {
                    content["comment"] = json!("Truncated retained body");
                }
                if page.is_some() || body.size() <= PAGE {
                    let bytes = body.window(start, PAGE as usize)?;
                    match std::str::from_utf8(&bytes) {
                        Ok(s) if !bytes.contains(&0) => content["text"] = json!(s),
                        _ if page.is_some() => {
                            use std::fmt::Write;
                            let mut text = String::new();
                            for (i, line) in bytes.chunks(16).enumerate() {
                                let _ = write!(text, "{:08X}  ", start + i as u64 * 16);
                                for byte in line {
                                    let _ = write!(text, "{byte:02X} ");
                                }
                                text.push('\n');
                            }
                            content["text"] = json!(text);
                            content["encoding"] = json!("Hex");
                        }
                        _ => {
                            content["text"] = json!(STANDARD.encode(bytes));
                            content["encoding"] = json!("base64");
                        }
                    }
                }
            } else if r.bytes == 0 && r.note.is_empty() {
                content["text"] = json!("");
            }
            response["status"] = json!(r.status);
            response["statusText"] = json!(
                hyper::StatusCode::from_u16(r.status)
                    .ok()
                    .and_then(|s| s.canonical_reason())
                    .unwrap_or("")
            );
            response["httpVersion"] = json!(r.version);
            if r.redirects == 0 {
                request["httpVersion"] = json!(if r.version.starts_with("HTTP/2") {
                    "HTTP/2.0"
                } else {
                    "HTTP/1.1"
                });
            }
            response["headers"] = json!(fields(&r.headers));
            response["content"] = content;
            response["bodySize"] = json!(r.bytes);
        }
        Some(Err(message)) => response["comment"] = json!(message),
        None => response["comment"] = json!("Pending"),
    }
    let ms = result.map_or(0, |r| r.ms);
    Ok(
        json!({"startedDateTime":date,"time":ms,"request":request,"response":response,"cache":{},"timings":{"send":0,"wait":ms,"receive":0},"comment":"Aggregate time including redirects. Final HTTP version shown. Phase breakdown unavailable."}),
    )
}
pub(super) fn inspect(slot: &Slot, offset: u64) -> Result<String, String> {
    let data = entry(slot, Some(offset))?;
    let q = &data["request"];
    let r = &data["response"];
    let mut text = format!(
        "{} {}\n",
        q["method"].as_str().unwrap_or_default(),
        q["url"].as_str().unwrap_or_default()
    );
    for (part, body) in [(q, "postData"), (r, "content")] {
        if body == "content" {
            text.push_str(&format!(
                "\n\n{} {}  ·  {} ms  ·  {} B  {}\n",
                part["status"],
                part["statusText"].as_str().unwrap_or_default(),
                data["time"],
                part["content"]["size"],
                part["httpVersion"].as_str().unwrap_or_default()
            ));
        }
        if let Some(fields) = part["headers"].as_array() {
            for field in fields {
                text.push_str(&format!(
                    "{}: {}\n",
                    field["name"].as_str().unwrap_or_default(),
                    field["value"].as_str().unwrap_or_default()
                ));
            }
        }
        if let Some(note) = part["comment"]
            .as_str()
            .filter(|_| body == "content" || slot.entry.get().is_some_and(|e| e.request.omitted))
        {
            text.push_str(note)
        }
        let content = &part[body];
        if part["redirectURL"].as_str().is_some_and(|s| !s.is_empty()) {
            text.push_str("\nRedirect destination withheld");
        }
        for field in ["mimeType", "comment", "encoding", "text"] {
            if let Some(value) = content[field].as_str().filter(|s| !s.is_empty()) {
                text.push('\n');
                text.push_str(value);
            }
        }
    }
    Ok(text)
}
#[cfg(test)]
pub(super) fn test_stream(out: &mut impl Write, slot: &Slot) -> std::io::Result<()> {
    stream(out, slot)
}

// Open an object and leave its last member for a streaming writer.
fn open(out: &mut impl Write, object: &Value, last: &str) -> std::io::Result<()> {
    out.write_all(b"{")?;
    for (name, value) in object.as_object().ok_or(std::io::ErrorKind::InvalidData)? {
        if name != last {
            serde_json::to_writer(&mut *out, name)?;
            out.write_all(b":")?;
            serde_json::to_writer(&mut *out, value)?;
            out.write_all(b",")?;
        }
    }
    serde_json::to_writer(&mut *out, last)?;
    out.write_all(b":")
}
fn stream(out: &mut impl Write, slot: &Slot) -> std::io::Result<()> {
    let mut data = entry(slot, None).map_err(std::io::Error::other)?;
    let Some(body) = slot
        .entry
        .get()
        .and_then(|e| e.result.get())
        .and_then(|r| r.reply.as_ref().ok())
        .and_then(|r| r.body.as_ref())
        .filter(|b| b.size() > PAGE)
    else {
        return Ok(serde_json::to_writer(out, &data)?);
    };
    data["response"]["content"]["encoding"] = json!("base64");
    open(out, &data, "response")?;
    open(out, &data["response"], "content")?;
    open(out, &data["response"]["content"], "text")?;
    out.write_all(b"\"")?;
    let mut encoder = base64::write::EncoderWriter::new(&mut *out, &STANDARD);
    let mut pos = 0;
    while pos < body.size() {
        let bytes = body.window(pos, 65536).map_err(std::io::Error::other)?;
        encoder.write_all(&bytes)?;
        pos += bytes.len() as u64;
    }
    encoder.finish()?;
    drop(encoder);
    out.write_all(b"\"}}}")
}

pub(super) fn write(path: &Path, rows: &[Arc<Slot>]) -> Result<(), String> {
    let mut file = tempfile::NamedTempFile::new_in(path.parent().ok_or("Invalid HAR destination")?)
        .map_err(|e| e.to_string())?;
    {
        let mut out = std::io::BufWriter::new(file.as_file_mut());
        out.write_all(br#"{"log":{"version":"1.2","creator":{"name":"PacketKite","version":"#)
            .map_err(|e| e.to_string())?;
        serde_json::to_writer(&mut out, env!("CARGO_PKG_VERSION")).map_err(|e| e.to_string())?;
        out.write_all(br#"},"entries":["#)
            .map_err(|e| e.to_string())?;
        for (i, s) in rows.iter().enumerate() {
            if i > 0 {
                out.write_all(b",").map_err(|e| e.to_string())?
            }
            stream(&mut out, s).map_err(|e| e.to_string())?;
        }
        out.write_all(b"]}}")
            .and_then(|_| out.flush())
            .map_err(|e| e.to_string())?;
    }
    file.as_file().sync_all().map_err(|e| e.to_string())?;
    file.persist_noclobber(path)
        .map_err(|e| format!("Choose a new HAR filename. {}", e.error))?;
    Ok(())
}
const TITLE: &str = "Export redacted log to a new file";

// Isolate the Windows shell's per-dialog allocations. Only the chosen path
// crosses the anonymous stdout pipe, as native UTF-16LE. No log or arguments
// derived from an exchange are shared with the helper.
#[cfg(windows)]
pub(crate) const PICKER: &str = "--internal-har-save-dialog";
#[cfg(windows)]
pub(crate) fn pick_windows() -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    if let Some(path) = rfd::FileDialog::new()
        .set_title(TITLE)
        .add_filter("HTTP Archive", &["har"])
        .set_file_name("PacketKite.har")
        .save_file()
    {
        let data: Vec<_> = path
            .as_os_str()
            .encode_wide()
            .flat_map(u16::to_le_bytes)
            .collect();
        std::io::stdout().write_all(&data)?;
    }
    Ok(())
}
#[cfg(windows)]
fn destination() -> Result<Option<std::path::PathBuf>, String> {
    use std::{ffi::OsString, os::windows::ffi::OsStringExt, process::Command};
    let out = Command::new(std::env::current_exe().map_err(|_| "Cannot locate PacketKite")?)
        .arg(PICKER)
        .output()
        .map_err(|_| "Cannot open HAR dialog")?;
    if !out.status.success() || !out.stdout.len().is_multiple_of(2) || out.stdout.len() > 65536 {
        return Err("HAR dialog failed".into());
    }
    if out.stdout.is_empty() {
        return Ok(None);
    }
    let units: Vec<_> = out
        .stdout
        .as_chunks::<2>()
        .0
        .iter()
        .copied()
        .map(u16::from_le_bytes)
        .collect();
    let path = std::path::PathBuf::from(OsString::from_wide(&units));
    if !path.is_absolute() {
        return Err("Invalid HAR destination".into());
    }
    Ok(Some(path))
}

pub(super) async fn choose(rows: Vec<Arc<Slot>>) -> Result<bool, String> {
    #[cfg(windows)]
    let path = tokio::task::spawn_blocking(destination)
        .await
        .map_err(|_| "Dialog worker failed")??;
    #[cfg(not(windows))]
    let path = rfd::AsyncFileDialog::new()
        .set_title(TITLE)
        .add_filter("HTTP Archive", &["har"])
        .set_file_name("PacketKite.har")
        .save_file()
        .await
        .map(|p| p.path().to_owned());
    let Some(path) = path else {
        return Ok(false);
    };
    tokio::task::spawn_blocking(move || write(&path, &rows))
        .await
        .map_err(|_| "HAR worker failed")??;
    Ok(true)
}
