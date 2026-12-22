//! Small diagnostic input grammar. minicbor owns all binary encoding.
//! Examples: {1: h'00 ff', "items": [true, null]}, 42("sensor").
use super::data::hex;
use minicbor::{Encoder, data::Tag};

pub fn encode(s: &str) -> Result<Vec<u8>, String> {
    if s.len() > 65536 {
        return Err("Diagnostic input limited to 64 KiB".into());
    }
    let mut p = Parser {
        rest: s.trim(),
        output: Encoder::new(vec![]),
    };
    p.item(0)?;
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
        if self.rest.starts_with(['[', '{']) {
            let map = self.eat('{');
            let close = if map {
                self.output.begin_map().map_err(err)?;
                '}'
            } else {
                self.require('[')?;
                self.output.begin_array().map_err(err)?;
                ']'
            };
            if !self.eat(close) {
                loop {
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
            self.output.end().map_err(err)?;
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
            self.output.bytes(&hex(content)?).map_err(err)?;
            self.rest = rest;
        } else {
            let n = self
                .rest
                .find(|c: char| c.is_whitespace() || "{}()[],:".contains(c))
                .unwrap_or(self.rest.len());
            let word = &self.rest[..n];
            self.rest = &self.rest[n..];
            if self.eat('(') {
                self.output
                    .tag(Tag::new(word.parse().map_err(|_| "Expected numeric tag")?))
                    .map_err(err)?;
                self.item(depth + 1)?;
                self.require(')')?
            } else {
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
    fn diagnostic() {
        let bytes = super::encode(
            r#"{1: h'00ff', "items": [42(true), -2, null, undefined, -0.0, Infinity]}"#,
        )
        .unwrap();
        let s = crate::body::data::cbor(&bytes, false, &Default::default()).unwrap();
        assert!(s.contains("42") && s.contains("undefined"));
        for s in ["1 2", "[1", "{1}", "h'0'"] {
            assert!(super::encode(s).is_err())
        }
    }
}
