//! Preorder source spans. Children occupy the following rows up to next.
//! Coordinates always refer to the supplied bytes, never re-encoded data.
use super::data::{LIMIT, check};
use std::{ops::Range, sync::atomic::AtomicBool};
#[derive(Debug)]
pub struct Item {
    pub span: Range<usize>,
    pub header: usize,
    pub parent: Option<usize>,
    pub next: usize,
    pub depth: usize,
    pub label: String,
    pub open: bool,
}
fn push(
    rows: &mut Vec<Item>,
    span: Range<usize>,
    parent: Option<usize>,
    label: String,
) -> Result<usize, String> {
    let n = rows.len();
    if n >= 65536 {
        return Err("Tree exceeds 65536 nodes. Use Raw or Hex.".into());
    }
    let depth = parent.map_or(0, |p| rows[p].depth + 1);
    if depth > 64 {
        return Err("Tree depth exceeds 64".into());
    }
    rows.push(Item {
        header: span.end,
        span,
        parent,
        next: n + 1,
        depth,
        label,
        open: depth == 0,
    });
    Ok(n)
}
/// Return the innermost item containing the entire selection.
pub fn locate(rows: &[Item], range: Range<usize>) -> Option<usize> {
    let mut i = rows
        .partition_point(|r| r.span.start <= range.start)
        .checked_sub(1)?;
    loop {
        if rows[i].span.end >= range.end {
            return Some(i);
        }
        i = rows[i].parent?;
    }
}
pub fn reveal(rows: &mut [Item], mut i: usize) {
    while let Some(p) = rows[i].parent {
        rows[p].open = true;
        i = p
    }
}
pub fn visible(rows: &[Item]) -> Vec<usize> {
    let mut i = 0;
    let mut v = vec![];
    while i < rows.len() {
        v.push(i);
        i = if rows[i].open { i + 1 } else { rows[i].next }
    }
    v
}
pub fn cbor(b: &[u8], sequence: bool, stop: &AtomicBool) -> Result<Vec<Item>, String> {
    if b.len() > LIMIT {
        return Err("CBOR inspection limit 4 MiB".into());
    }
    let mut d = minicbor::Decoder::new(b);
    let mut rows = vec![];
    let mut roots = 0;
    while d.position() < b.len() {
        if roots > 0 && !sequence {
            return Err(format!("Trailing CBOR at byte {}", d.position()));
        }
        parse(&mut d, &mut rows, None, format!("[{roots}]"), stop)?;
        roots += 1;
    }
    if roots == 0 && !sequence {
        return Err("Missing CBOR item at byte 0".into());
    }
    Ok(rows)
}
fn parse(
    d: &mut minicbor::Decoder<'_>,
    rows: &mut Vec<Item>,
    parent: Option<usize>,
    name: std::string::String,
    stop: &AtomicBool,
) -> Result<(), String> {
    use minicbor::data::Token::*;
    check(stop)?;
    let start = d.position();
    let token = d
        .decode::<minicbor::data::Token>()
        .map_err(|e| format!("CBOR byte {start} · {e}"))?;
    let end = d.position();
    let mut payload = 0;
    let mut count = Some(0);
    let desc = match token {
        Break => return Err(format!("Unexpected break at byte {start}")),
        Map(n) => {
            count = Some(n.checked_mul(2).ok_or("CBOR map too long")?);
            format!("Map ({n})")
        }
        Array(n) => {
            count = Some(n);
            format!("Array ({n})")
        }
        Tag(t) => {
            count = Some(1);
            format!("Tag {}", u64::from(t))
        }
        BeginBytes | BeginString | BeginArray | BeginMap => {
            count = None;
            format!("{token:?} · indefinite")
        }
        Bytes(v) => {
            payload = v.len();
            format!("Bytes ({payload}) {:02X?}", &v[..payload.min(16)])
        }
        String(v) => {
            payload = v.len();
            format!("Text {:?}", &v[..v.floor_char_boundary(80.min(payload))])
        }
        _ => format!("{token:?}"),
    };
    let id = push(rows, start..end, parent, format!("{name}  {desc}"))?;
    rows[id].header -= payload;
    let map = matches!(token, Map(_) | BeginMap);
    let mut i = 0;
    while count.is_none_or(|n| i < n) {
        let at = d.position();
        let first = *d
            .input()
            .get(at)
            .ok_or_else(|| format!("Truncated CBOR at byte {at}"))?;
        if first == 255 && count.is_none() {
            if map && i % 2 != 0 {
                return Err(format!("Missing map value at byte {at}"));
            }
            d.set_position(at + 1);
            break;
        }
        if matches!(token, BeginBytes) && !(0x40..=0x5b).contains(&first)
            || matches!(token, BeginString) && !(0x60..=0x7b).contains(&first)
        {
            return Err(format!("Invalid chunk at byte {at}"));
        }
        let key = if map {
            format!("{} {}", if i % 2 == 0 { "Key" } else { "Value" }, i / 2)
        } else {
            format!("[{i}]")
        };
        parse(d, rows, Some(id), key, stop)?;
        i += 1;
    }
    rows[id].next = rows.len();
    rows[id].span.end = d.position();
    Ok(())
}
/// Tokenize already validated XML, retaining lexical fragments including namespaces.
pub fn xml(s: &str, stop: &AtomicBool) -> Result<Vec<Item>, String> {
    super::data::validate_xml(s, stop)?;
    let mut rows = vec![];
    let mut stack = vec![];
    let mut at = 0;
    while at < s.len() {
        check(stop)?;
        let r = &s[at..];
        let mut quoted = None;
        let (kind, n) = if !r.starts_with('<') {
            ("Text", r.find('<').unwrap_or(r.len()))
        } else if r.starts_with("<!--") {
            ("Comment", r.find("-->").ok_or("Unclosed comment")? + 3)
        } else if r.starts_with("<![CDATA[") {
            ("CDATA", r.find("]]>").ok_or("Unclosed CDATA")? + 3)
        } else if r.starts_with("<?") {
            ("PI", r.find("?>").ok_or("Unclosed PI")? + 2)
        } else {
            let end = r
                .bytes()
                .position(|b| {
                    if quoted == Some(b) {
                        quoted = None
                    } else if quoted.is_none() {
                        if b == b'>' {
                            return true;
                        }
                        if b == 34 || b == 39 {
                            quoted = Some(b)
                        }
                    }
                    false
                })
                .ok_or("Unclosed element")?;
            ("Element", end + 1)
        };
        let fragment = &r[..n];
        if r.starts_with("</") {
            let i: usize = stack.pop().ok_or("Unmatched tag")?;
            let next = rows.len();
            let row: &mut Item = &mut rows[i];
            row.next = next;
            row.span.end = at + n;
        } else {
            let short = &fragment[..fragment.floor_char_boundary(96.min(n))];
            let id = push(
                &mut rows,
                at..at + n,
                stack.last().copied(),
                format!("{kind}  {short:?}"),
            )?;
            if kind == "Element" {
                let mut attrs = fragment
                    .trim_end_matches('>')
                    .trim_end_matches('/')
                    .trim_end();
                attrs = &attrs[attrs.find(char::is_whitespace).unwrap_or(attrs.len())..];
                while !attrs.trim().is_empty() {
                    attrs = attrs.trim_start();
                    let val = attrs
                        .split_once('=')
                        .ok_or("Missing attribute")?
                        .1
                        .trim_start();
                    let quote = val.chars().next().ok_or("Missing quote")?;
                    let tail = val
                        .strip_prefix(quote)
                        .ok_or("Attribute")?
                        .split_once(quote)
                        .ok_or("Unclosed attribute")?
                        .1;
                    let start = at + (attrs.as_ptr() as usize - fragment.as_ptr() as usize);
                    let attr = &attrs[..attrs.len() - tail.len()];
                    push(
                        &mut rows,
                        start..start + attr.len(),
                        Some(id),
                        format!("@{}", &attr[..attr.floor_char_boundary(attr.len().min(96))]),
                    )?;
                    attrs = tail;
                }
                rows[id].next = rows.len();
                if !fragment.ends_with("/>") {
                    stack.push(id)
                }
            }
        }
        at += n
    }
    if !stack.is_empty() {
        return Err("Unclosed XML".into());
    }
    Ok(rows)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn original_ranges() {
        let b = [
            0xbf, 1, 0x82, 0xf9, 0x3c, 0, 0x18, 1, 1, 0xd8, 42, 0x5f, 0x41, 0, 0xff, 0xff, 0xf7,
        ];
        let mut r = cbor(&b, true, &Default::default()).unwrap();
        assert_eq!(r[0].span, 0..16);
        assert_eq!(r[3].span, 3..6);
        for (byte, id) in [
            (0, 0),
            (1, 1),
            (4, 3),
            (7, 4),
            (10, 6),
            (13, 8),
            (14, 7),
            (15, 0),
            (16, 9),
        ] {
            assert_eq!(locate(&r, byte..byte + 1), Some(id))
        }
        assert_eq!(locate(&r, 4..8), Some(2));
        assert_eq!(locate(&r, 4..17), None);
        for _ in 0..100 {
            for v in &mut r {
                v.open = false
            }
            reveal(&mut r, 8);
            assert!(visible(&r).contains(&8))
        }
        for bad in [&b[..15], &[0xbf, 1, 255], &[0x5f, 0x60, 255], &[255]] {
            assert!(cbor(bad, true, &Default::default()).is_err())
        }
    }
    #[test]
    fn xml_ranges() {
        let s = r#"<a xmlns:x="urn:t" test='>'>Hi<x:b/><!--x--><![CDATA[<>]]><?ok pi?></a>"#;
        let r = xml(s, &Default::default()).unwrap();
        assert_eq!(&s[r[0].span.clone()], s);
        assert_eq!(&s[r[2].span.clone()], "test='>'");
        assert_eq!(&s[r[4].span.clone()], "<x:b/>");
        assert!(xml("<!DOCTYPE a><a/>", &Default::default()).is_err())
    }
}
