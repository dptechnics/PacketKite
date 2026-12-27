//! Streaming literal search. Returned spans always index the original bytes.
use std::ops::Range;
fn word(c: char) -> bool {
    c.is_alphanumeric()
        || c == '_'
        || matches!(c,'\u{300}'..='\u{36f}'|'\u{1ab0}'..='\u{1aff}'|'\u{1dc0}'..='\u{1dff}')
}
fn fold(s: &str) -> String {
    s.chars().flat_map(char::to_lowercase).collect()
}
/// Visit non-overlapping hits in bounded blocks, preserving source offsets.
/// The reader may return arbitrary binary data for exact byte search.
pub fn scan(
    len: usize,
    key: &[u8],
    exact: bool,
    whole: bool,
    mut read: impl FnMut(Range<usize>) -> Result<Vec<u8>, String>,
    mut visit: impl FnMut(Range<usize>),
) -> Result<(), String> {
    if key.is_empty() || key.len() > 8192 {
        return Err("Enter 1 to 8192 search bytes".into());
    }
    let needle = if exact {
        key.to_vec()
    } else {
        fold(std::str::from_utf8(key).map_err(|_| "Invalid UTF-8 search")?).into_bytes()
    };
    let finder = memchr::memmem::Finder::new(&needle);
    let mut resume = 0;
    for start in (0..len).step_by(65536) {
        let base = start.saturating_sub(4);
        let bytes = read(base..len.min(start + 65536 + 4 * needle.len() + 4))?;
        let mut map = Vec::new();
        let mut normalized = Vec::new();
        let hay = if exact {
            &bytes
        } else if bytes.is_ascii() {
            normalized.extend_from_slice(&bytes);
            normalized.make_ascii_lowercase();
            &normalized
        } else {
            let mut at = 0;
            while at < bytes.len() {
                let (s, skip) = match std::str::from_utf8(&bytes[at..]) {
                    Ok(s) => (s, 0),
                    Err(e) => (
                        std::str::from_utf8(&bytes[at..at + e.valid_up_to()]).unwrap_or_default(),
                        e.error_len().unwrap_or(1),
                    ),
                };
                for c in s.chars() {
                    let old = normalized.len();
                    for v in c.to_lowercase() {
                        normalized.extend_from_slice(v.encode_utf8(&mut [0; 4]).as_bytes())
                    }
                    map.resize(normalized.len(), usize::MAX);
                    map[old] = at;
                    at += c.len_utf8();
                }
                if skip > 0 {
                    map.push(at);
                    normalized.push(255);
                    at += skip
                }
            }
            map.push(bytes.len());
            &normalized
        };
        let original = |n: usize| map.get(n).copied().unwrap_or(n);
        let mut from = 0;
        while let Some(i) = finder.find(&hay[from..]) {
            let i = i + from;
            let (a, b) = (original(i), original(i + needle.len()));
            from = i + 1;
            if a == usize::MAX || b == usize::MAX {
                continue;
            }
            if base + a >= start + 65536 {
                break;
            }
            if base + a < resume.max(start) {
                continue;
            }
            if whole {
                let left = &bytes[a.saturating_sub(4)..a];
                let right = &bytes[b..bytes.len().min(b + 4)];
                if (0..left.len())
                    .find_map(|k| std::str::from_utf8(&left[k..]).ok()?.chars().next_back())
                    .is_some_and(word)
                    || (1..=right.len())
                        .find_map(|k| std::str::from_utf8(&right[..k]).ok()?.chars().next())
                        .is_some_and(word)
                {
                    continue;
                }
            }
            resume = base + b;
            visit(base + a..resume);
            from = i + needle.len();
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn original_offsets() {
        for (input, key) in [
            ("Élève", "élève"),
            ("ÜBER", "über"),
            ("ÉÉN", "één"),
            ("ΑΒΓ", "αβγ"),
            ("ПРИВЕТ", "привет"),
            ("e\u{301}", "E\u{301}"),
            ("İ", "i\u{307}"),
            ("K", "k"),
        ] {
            let text = format!("{}😀{input}😀 {input}z", " ".repeat(65531));
            let mut hits = vec![];
            scan(
                text.len(),
                key.as_bytes(),
                false,
                true,
                |r| Ok(text.as_bytes()[r].to_vec()),
                |r| hits.push(r),
            )
            .unwrap();
            assert_eq!(hits.len(), 1);
            assert_eq!(hits[0], 65535..65535 + input.len());
        }
    }
}
