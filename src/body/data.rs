//! Bounded representations for explicit inspection. Never rewrite a source on view changes.
use std::{
    fmt::Write as _,
    io::Read,
    sync::atomic::{AtomicBool, Ordering},
};
pub const LIMIT: usize = 4 << 20;
pub fn check(stop: &AtomicBool) -> Result<(), String> {
    if stop.load(Ordering::Relaxed) {
        Err("Cancelled".into())
    } else {
        Ok(())
    }
}
pub fn hex(s: &str) -> Result<Vec<u8>, String> {
    let mut out = vec![];
    for word in s
        .split(|c: char| c.is_whitespace() || c == ',')
        .filter(|w| !w.is_empty())
    {
        let word = word
            .strip_prefix("0x")
            .or_else(|| word.strip_prefix("0X"))
            .unwrap_or(word);
        if word.is_empty()
            || !word.len().is_multiple_of(2)
            || !word.bytes().all(|b| b.is_ascii_hexdigit())
        {
            return Err(format!("Expected byte pairs at byte {}", out.len()));
        }
        for i in (0..word.len()).step_by(2) {
            out.push(u8::from_str_radix(&word[i..i + 2], 16).map_err(|_| "Invalid hex")?)
        }
    }
    Ok(out)
}
pub fn inspect(b: &[u8], little: bool) -> String {
    let Some(first) = b.first() else {
        return String::new();
    };
    let mut out = format!("u8 {first}   i8 {}   {first:08b}", *first as i8);
    macro_rules! field {
        ($t:ty) => {
            if let Some(mut a) = b.first_chunk::<{ size_of::<$t>() }>().copied() {
                if little {
                    a.reverse()
                }
                let _ = write!(out, "   {} {:?}", stringify!($t), <$t>::from_be_bytes(a));
            }
        };
    }
    field!(u16);
    field!(i16);
    field!(u32);
    field!(i32);
    field!(u64);
    field!(i64);
    field!(f32);
    field!(f64);
    if let Ok(s) = std::str::from_utf8(&b[..b.len().min(8)]) {
        let _ = write!(out, "   {s:?}");
    }
    out
}
pub fn text(bytes: &[u8], charset: &str) -> Result<String, String> {
    if bytes.starts_with(&[255, 254])
        || bytes.starts_with(&[254, 255])
        || charset.starts_with("utf-16")
    {
        let le = bytes.starts_with(&[255, 254])
            || (!bytes.starts_with(&[254, 255]) && charset != "utf-16be");
        if !bytes.len().is_multiple_of(2) {
            return Err("Incomplete UTF-16 unit".into());
        }
        return char::decode_utf16(bytes.as_chunks::<2>().0.iter().map(|p| {
            if le {
                u16::from_le_bytes([p[0], p[1]])
            } else {
                u16::from_be_bytes([p[0], p[1]])
            }
        }))
        .collect::<Result<_, _>>()
        .map_err(|_| "Invalid UTF-16".into());
    }
    std::str::from_utf8(bytes)
        .map(str::to_owned)
        .map_err(|_| "Invalid UTF-8. Use Hex.".into())
}
/// Format lexical tokens after validation, preserving escapes, order and number spelling.
pub fn json(s: &str, pretty: bool, stop: &AtomicBool) -> Result<String, String> {
    check(stop)?;
    if s.len() > 16 << 20 {
        return Err("JSON formatting limit 16 MiB".into());
    }
    let mut level = 0usize;
    let mut quoted = false;
    let mut escape = false;
    let mut last = ' ';
    let mut out = String::with_capacity(s.len());
    for (i, c) in s.char_indices() {
        if out.len() > 24 << 20 {
            return Err("Formatted view exceeds 24 MiB".into());
        }
        if i % 4096 == 0 {
            check(stop)?
        }
        if quoted {
            out.push(c);
            if escape {
                escape = false
            } else if c == '\\' {
                escape = true
            } else if c == '"' {
                quoted = false
            }
            continue;
        }
        if matches!(c, ' ' | '\r' | '\n' | '\t') {
            continue;
        }
        let close = matches!(c, '}' | ']');
        let open = matches!(last, '{' | '[');
        if close {
            level = level.saturating_sub(1)
        }
        if pretty && ((close || open) && !(close && open) || last == ',') {
            out.push('\n');
            out.push_str(&"  ".repeat(level))
        }
        if out.len() > 24 << 20 {
            return Err("Formatted view exceeds 24 MiB".into());
        }
        if matches!(c, '{' | '[') {
            level += 1;
            if level > 96 {
                return Err("JSON depth exceeds 96".into());
            }
        }
        quoted = c == '"';
        out.push(c);
        if c == ':' && pretty {
            out.push(' ')
        }
        last = c;
    }
    serde_json::from_str::<&serde_json::value::RawValue>(s).map_err(|e| format!("JSON · {e}"))?;
    check(stop)?;
    Ok(out)
}
/// Expand only one level. Children borrow the original representation by range.
pub fn children(
    source: &str,
    range: std::ops::Range<usize>,
) -> Result<Vec<(String, std::ops::Range<usize>)>, String> {
    let text = source.get(range.clone()).ok_or("Invalid subtree")?.trim();
    if !text.starts_with(['{', '[']) {
        return Ok(vec![]);
    }
    let mut rest = text[1..].trim_start();
    let mut result = vec![];
    while !rest.starts_with(['}', ']']) {
        if result.len() >= 4096 {
            return Err("Tree level exceeds 4096 children. Use Raw or Search.".into());
        }
        let key = if text.starts_with('{') {
            let mut stream = serde_json::Deserializer::from_str(rest).into_iter::<String>();
            let key = stream
                .next()
                .ok_or("Missing key")?
                .map_err(|_| "Invalid key")?;
            rest = rest[stream.byte_offset()..]
                .trim_start()
                .strip_prefix(':')
                .ok_or("Missing colon")?
                .trim_start();
            key
        } else {
            result.len().to_string()
        };
        let mut stream =
            serde_json::Deserializer::from_str(rest).into_iter::<&serde_json::value::RawValue>();
        stream
            .next()
            .ok_or("Missing value")?
            .map_err(|_| "Invalid JSON value")?;
        let start = rest.as_ptr() as usize - source.as_ptr() as usize;
        let end = stream.byte_offset();
        result.push((key, start..start + end));
        rest = rest[end..].trim_start();
        if let Some(s) = rest.strip_prefix(',') {
            rest = s.trim_start()
        }
    }
    Ok(result)
}
pub fn validate_xml(s: &str, stop: &AtomicBool) -> Result<bool, String> {
    use xml::reader::XmlEvent::*;
    if s.len() > LIMIT || s.contains("<!DOCTYPE") || s.contains("<!ENTITY") {
        return Err("DTD and entity declarations disabled · XML limit 4 MiB".into());
    }
    let mut level = 0usize;
    let mut mixed = false;
    let mut roots = 0;
    let mut has_text = [false; 65];
    let mut has_child = [false; 65];
    for event in xml::reader::ParserConfig::new()
        .ignore_comments(false)
        .create_reader(s.as_bytes())
    {
        check(stop)?;
        match event.map_err(|e| format!("XML · {e}"))? {
            StartElement { attributes, .. } => {
                if level == 0 {
                    roots += 1
                }
                has_child[level] = true;
                level += 1;
                if level > 64 || attributes.len() > 256 {
                    return Err("XML depth or attribute limit".into());
                }
                mixed |= attributes
                    .iter()
                    .any(|a| a.name.local_name == "space" && a.value == "preserve")
            }
            EndElement { .. } => {
                mixed |= has_text[level] && has_child[level];
                has_text[level] = false;
                has_child[level] = false;
                level = level.saturating_sub(1)
            }
            Characters(_) => has_text[level] = true,
            CData(_) => mixed = true,
            Comment(_) | ProcessingInstruction { .. } => has_child[level] = true,
            _ => {}
        }
    }
    if roots != 1 {
        return Err("XML requires one root element".into());
    }
    Ok(mixed)
}
pub fn xml(s: &str, stop: &AtomicBool) -> Result<String, String> {
    let mixed = validate_xml(s, stop)?;
    let mut level = 0usize;
    // Preserve all source whitespace in mixed content, CDATA and xml:space documents.
    if mixed {
        return Ok(s.to_owned());
    }
    let mut rest = s.trim();
    let mut inline = false;
    let mut out = String::new();
    while !rest.is_empty() {
        check(stop)?;
        let end = if rest.starts_with("<!--") {
            rest.find("-->").map(|i| i + 3)
        } else if rest.starts_with("<?") {
            rest.find("?>").map(|i| i + 2)
        } else {
            let mut quote = None;
            rest.char_indices().find_map(|(i, c)| {
                if quote == Some(c) {
                    quote = None
                } else if quote.is_none() {
                    if matches!(c, '\'' | '"') {
                        quote = Some(c)
                    } else if c == '>' {
                        return Some(i + 1);
                    }
                }
                None
            })
        }
        .ok_or("Incomplete XML tag")?;
        let token = &rest[..end];
        if token.starts_with("</") {
            level = level.saturating_sub(1)
        }
        if !inline {
            if !out.is_empty() {
                out.push('\n')
            }
            out.push_str(&"  ".repeat(level));
        }
        inline = false;
        out.push_str(token);
        if !["</", "<?", "<!"].iter().any(|p| token.starts_with(p)) && !token.ends_with("/>") {
            level += 1
        }
        if out.len() > 8 << 20 {
            return Err("XML output exceeds 8 MiB".into());
        }
        let after = &rest[end..];
        let next = after.find('<').unwrap_or(after.len());
        if after[next..].starts_with("</")
            && !token.starts_with("</")
            && !token.ends_with("/>")
            && !token.starts_with("<!")
            && !token.starts_with("<?")
        {
            out.push_str(&after[..next]);
            inline = true;
        } else if !after[..next].trim().is_empty() {
            return Ok(s.to_owned());
        }
        rest = &after[next..];
    }
    Ok(out)
}
/// Typed token display with explicit stack validation, independent of declared lengths.
pub fn cbor(b: &[u8], sequence: bool, stop: &AtomicBool) -> Result<String, String> {
    use minicbor::data::Token::*;
    if b.len() > LIMIT {
        return Err("CBOR inspection limit 4 MiB".into());
    }
    let mut d = minicbor::Decoder::new(b);
    let mut out = std::string::String::new();
    let mut stack: Vec<(Option<u64>, char, u64)> = vec![];
    let mut roots = 0;
    let mut nodes = 0;
    while d.position() < b.len() {
        check(stop)?;
        let pos = d.position();
        nodes += 1;
        if nodes > 65536 || stack.len() > 64 || out.len() > 8 << 20 {
            return Err(format!("CBOR resource limit at byte {pos}"));
        }
        let token = d
            .decode::<minicbor::data::Token>()
            .map_err(|e| format!("CBOR byte {pos} · {e}"))?;
        let bad = || format!("Invalid CBOR container at byte {pos}");
        if matches!(token, Break) {
            let Some((None, kind, n)) = stack.pop() else {
                return Err(bad());
            };
            if kind == 'm' && n % 2 != 0 {
                return Err(bad());
            }
        } else {
            if let Some((left, kind, n)) = stack.last_mut() {
                if *kind == 'b' && !matches!(token, Bytes(_))
                    || *kind == 's' && !matches!(token, String(_))
                {
                    return Err(bad());
                }
                if let Some(left) = left {
                    *left -= 1
                }
                *n += 1
            } else {
                roots += 1;
                if !sequence && roots > 1 {
                    return Err(format!("Trailing CBOR at byte {pos}"));
                }
            }
        }
        let _ = writeln!(out, "{pos:08X}  {}{token}", "  ".repeat(stack.len()));
        match token {
            Array(n) => stack.push((Some(n), 'a', 0)),
            Map(n) => stack.push((Some(n.checked_mul(2).ok_or_else(bad)?), 'm', 0)),
            Tag(_) => stack.push((Some(1), 't', 0)),
            BeginBytes => stack.push((None, 'b', 0)),
            BeginString => stack.push((None, 's', 0)),
            BeginArray => stack.push((None, 'a', 0)),
            BeginMap => stack.push((None, 'm', 0)),
            _ => {}
        }
        while matches!(stack.last(), Some((Some(0), _, _))) {
            stack.pop();
        }
    }
    if !stack.is_empty() || roots == 0 && !sequence {
        return Err(format!("Truncated CBOR at byte {}", b.len()));
    }
    Ok(out)
}
pub fn decompress(reader: impl Read, encoding: &str, stop: &AtomicBool) -> Result<Vec<u8>, String> {
    let mut decoder: Box<dyn Read + '_> = match encoding {
        "gzip" => Box::new(flate2::read::MultiGzDecoder::new(reader)),
        "deflate" => Box::new(flate2::read::ZlibDecoder::new(reader)),
        "br" => Box::new(brotli::Decompressor::new(reader, 16384)),
        _ => return Err("Unsupported content encoding. Original available.".into()),
    };
    let mut out = vec![];
    let mut buf = [0; 16384];
    loop {
        check(stop)?;
        let n = decoder
            .read(&mut buf)
            .map_err(|_| "Invalid compressed payload")?;
        if n == 0 {
            return Ok(out);
        }
        if out.len() + n > LIMIT {
            return Err("Decoded payload exceeds 4 MiB. Save the original.".into());
        }
        out.extend_from_slice(&buf[..n])
    }
}

/// Test JSON template structure without resolving credentials. A placeholder
/// inside quotes stands for string content. Elsewhere it stands for a value.
pub fn check_template(s: &str) -> Result<(), String> {
    let mut out = String::new();
    let mut quoted = false;
    let mut escape = false;
    let mut rest = s;
    while let Some((before, tail)) = rest.split_once("{{") {
        for c in before.chars() {
            if escape {
                escape = false
            } else if c == '\\' && quoted {
                escape = true
            } else if c == '"' {
                quoted = !quoted
            }
        }
        out.push_str(before);
        let (name, after) = tail
            .split_once("}}")
            .ok_or("Unclosed variable placeholder")?;
        if name.trim().is_empty() {
            return Err("Empty variable placeholder".into());
        }
        out.push_str(if quoted { "value" } else { "null" });
        rest = after;
    }
    out.push_str(rest);
    serde_json::from_str::<&serde_json::value::RawValue>(&out)
        .map_err(|e| format!("Template JSON · {e}"))?;
    Ok(())
}
