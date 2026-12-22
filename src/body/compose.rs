//! Small diagnostic input grammar. minicbor owns all binary encoding.
//! Examples: {1: h'00 ff', "items": [true, null]}, 42("sensor").
use super::data::hex;
use minicbor::{Encoder, data::Tag};

pub fn encode(s: &str) -> Result<Vec<u8>, String> {
    if s.len() > 65536 {
        return Err("Diagnostic input limited to 64 KiB".into());
    }
    let mut p = Parser {
        rest: s,
        output: Encoder::new(vec![]),
    };
    loop {
        p.item(0)
            .map_err(|e| format!("{e} at byte {}", s.len() - p.rest.len()))?;
        if !p.eat(',') {
            break;
        }
    }
    if !p.rest.trim().is_empty() {
        return Err(format!(
            "Unexpected data at byte {}",
            s.len() - p.rest.len()
        ));
    }
    Ok(p.output.into_writer())
}
struct Parser<'a> {
    rest: &'a str,
    output: Encoder<Vec<u8>>,
}
impl Parser<'_> {
    fn eat(&mut self, c: char) -> bool {
        if let Some(after) = self.rest.trim_start().strip_prefix(c) {
            self.rest = after;
            true
        } else {
            false
        }
    }
    fn require(&mut self, c: char) -> Result<(), String> {
        if self.eat(c) {
            Ok(())
        } else {
            Err(format!("Expected {c}"))
        }
    }
    fn item(&mut self, depth: usize) -> Result<(), String> {
        if depth > 64 {
            return Err("Diagnostic depth exceeds 64".into());
        }
        self.rest = self.rest.trim_start();
        let err = |_| "Cannot encode CBOR";
        if self.eat('(') {
            self.require('_')?;
            let bytes = self.rest.trim_start().starts_with("h'");
            if bytes {
                self.output.begin_bytes().map_err(err)?;
            } else {
                self.output.begin_str().map_err(err)?;
            }
            loop {
                let prefix = self.rest.trim_start();
                if !(if bytes {
                    prefix.starts_with("h'")
                } else {
                    prefix.starts_with('"')
                }) {
                    return Err("Expected same-kind string chunk".into());
                }
                self.item(depth + 1)?;
                if self.eat(')') {
                    break;
                }
                self.require(',')?;
            }
            self.output.end().map_err(err)?;
        } else if self.rest.starts_with(['[', '{']) {
            let map = self.eat('{');
            let close = if map {
                '}'
            } else {
                self.require('[')?;
                ']'
            };
            let indefinite = self.eat('_');
            let mut count = 0u64;
            let outer = std::mem::replace(&mut self.output, Encoder::new(vec![]));
            if !self.eat(close) {
                loop {
                    count += 1;
                    self.item(depth + 1)?;
                    if map {
                        self.require(':')?;
                        self.item(depth + 1)?
                    }
                    if self.eat(close) {
                        break;
                    }
                    self.require(',')?;
                }
            }
            let inner = std::mem::replace(&mut self.output, outer).into_writer();
            match (map, indefinite) {
                (true, true) => self.output.begin_map(),
                (false, true) => self.output.begin_array(),
                (true, false) => self.output.map(count),
                (false, false) => self.output.array(count),
            }
            .map_err(err)?;
            self.output.writer_mut().extend(inner);
            if indefinite {
                self.output.end().map_err(err)?;
            }
        } else if self.rest.starts_with('"') {
            let mut stream = serde_json::Deserializer::from_str(self.rest).into_iter::<String>();
            let value = stream
                .next()
                .ok_or("Missing string")?
                .map_err(|e| e.to_string())?;
            self.rest = &self.rest[stream.byte_offset()..];
            self.output.str(&value).map_err(err)?;
        } else if let Some(after) = self.rest.strip_prefix("h'") {
            let (content, rest) = after.split_once('\'').ok_or("Missing closing apostrophe")?;
            if !content
                .chars()
                .all(|c| c.is_ascii_hexdigit() || c.is_ascii_whitespace())
            {
                return Err("Expected hexadecimal digits".into());
            }
            let digits = content
                .split_ascii_whitespace()
                .collect::<Vec<_>>()
                .concat();
            self.output.bytes(&hex(&digits)?).map_err(err)?;
            self.rest = rest;
        } else {
            let n = self
                .rest
                .find(|c: char| c.is_whitespace() || "{}()[],:".contains(c))
                .unwrap_or(self.rest.len());
            let word = &self.rest[..n];
            self.rest = &self.rest[n..];
            if word == "simple" && self.eat('(') {
                let (code, tail) = self.rest.split_once(')').ok_or("Missing )")?;
                let code = code
                    .trim()
                    .parse::<u8>()
                    .map_err(|_| "Invalid simple value")?;
                if (20..32).contains(&code) {
                    return Err("Reserved or named simple value".into());
                }
                self.rest = tail;
                self.output.simple(code).map_err(err)?;
            } else if self.eat('(') {
                if !word.bytes().all(|v| v.is_ascii_digit()) {
                    return Err("Expected unsigned tag".into());
                }
                self.output
                    .tag(Tag::new(word.parse().map_err(|_| "Expected numeric tag")?))
                    .map_err(err)?;
                self.item(depth + 1)?;
                self.require(')')?
            } else {
                if !matches!(
                    word,
                    "Infinity" | "-Infinity" | "NaN" | "null" | "true" | "false" | "undefined"
                ) {
                    serde_json::from_str::<&serde_json::value::RawValue>(word)
                        .map_err(|_| "Invalid numeric syntax")?;
                    if word.contains(['.', 'e', 'E'])
                        && !word.parse::<f64>().is_ok_and(f64::is_finite)
                    {
                        return Err("Number outside float range".into());
                    }
                }
                match word {
                    "true" => self.output.bool(true),
                    "false" => self.output.bool(false),
                    "null" => self.output.null(),
                    "undefined" => self.output.undefined(),
                    "Infinity" | "-Infinity" | "NaN" => self.output.f64(match word {
                        "Infinity" => f64::INFINITY,
                        "-Infinity" => f64::NEG_INFINITY,
                        _ => f64::NAN,
                    }),
                    _ if word.contains(['.', 'e', 'E']) => self
                        .output
                        .f64(word.parse().map_err(|_| "Expected a number")?),
                    _ => self.output.int(
                        word.parse::<i128>()
                            .map_err(|_| "Expected CBOR diagnostic value")?
                            .try_into()
                            .map_err(|_| "Integer outside CBOR range")?,
                    ),
                }
                .map_err(err)?;
            }
        }
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    #[test]
    fn chunks() {
        assert_eq!(
            super::encode("(_ h'00',h'ff')").unwrap(),
            [95, 65, 0, 65, 255, 255]
        );
        assert!(super::encode(r#"(_ h'00',"x")"#).is_err());
        assert_eq!(
            super::encode(r#"(_ "a","b")"#).unwrap(),
            [127, 97, 97, 97, 98, 255]
        )
    }
    #[test]
    fn diagnostic() {
        let bytes = super::encode(
            r#"{1: h'00ff', "items": [42(true), -2, null, undefined, -0.0, Infinity]}"#,
        )
        .unwrap();
        let s = crate::body::data::cbor(&bytes, false, &Default::default()).unwrap();
        assert!(s.contains("42") && s.contains("undefined"));
        assert_eq!(
            super::encode("[1], {_ 1: simple(32)}, [_ -Infinity]").unwrap()[..8],
            [129, 1, 191, 1, 248, 32, 255, 159]
        );
        for s in ["01", "1e999", "simple(24)", "1 2", "[1", "{1}", "h'0'"] {
            assert!(super::encode(s).is_err())
        }
    }
}
