//! Declarative record layout. A length field always describes its next field.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Field {
    pub name: String,
    pub kind: String,
    pub labels: String,
    pub constant: String,
}
pub type Values = BTreeMap<String, String>;
pub fn gateway() -> Vec<Field> {
    [
        ("Method", "u8", "1=Create,2=Read,3=Update,4=Delete", ""),
        ("Status", "u8", "255=Request,0=OK,1=Fail", ""),
        ("Topic length", "length BE", "", ""),
        ("Topic", "latin1", "", ""),
        ("Auth length", "length BE", "", ""),
        ("Auth", "latin1", "", ""),
        ("Separator", "constant", "", "00"),
        ("Payload", "json", "", ""),
    ]
    .into_iter()
    .map(|(name, kind, labels, constant)| Field {
        name: name.into(),
        kind: kind.into(),
        labels: labels.into(),
        constant: constant.into(),
    })
    .collect()
}
fn labels(s: &str) -> impl Iterator<Item = (u8, &str)> {
    s.split(',').filter_map(|v| {
        let (n, l) = v.trim().split_once('=')?;
        Some((n.parse().ok()?, l))
    })
}
fn validate(fields: &[Field]) -> Result<(), String> {
    let mut names = std::collections::HashSet::new();
    if fields.is_empty() || fields.len() > 128 {
        return Err("Choose 1–128 fields".into());
    }
    for (i, f) in fields.iter().enumerate() {
        if f.name.trim().is_empty() || !names.insert(&f.name) {
            return Err(format!("Missing or repeated field {}", f.name));
        }
        if f.kind.starts_with("length")
            && !fields
                .get(i + 1)
                .is_some_and(|n| matches!(n.kind.as_str(), "utf8" | "latin1" | "json" | "hex"))
        {
            return Err(format!("{} needs a following payload", f.name));
        }
        if matches!(f.kind.as_str(), "utf8" | "latin1" | "json" | "hex")
            && i + 1 != fields.len()
            && (i == 0 || !fields[i - 1].kind.starts_with("length"))
        {
            return Err(format!("{} needs a preceding length", f.name));
        }
    }
    Ok(())
}
pub fn encode(fields: &[Field], values: &Values) -> Result<Vec<u8>, String> {
    validate(fields)?;
    let mut out = vec![];
    let mut len = None;
    for f in fields {
        let v = values.get(&f.name).map_or("", String::as_str);
        let fail = |e: &str| format!("{} · {e}", f.name);
        let bytes = match f.kind.as_str() {
            "length BE" | "length LE" => {
                len = Some(f.kind == "length LE");
                continue;
            }
            "u8" => vec![
                labels(&f.labels)
                    .find(|(_, l)| *l == v)
                    .map(|p| p.0)
                    .or_else(|| v.parse().ok())
                    .ok_or_else(|| fail("Choose an enum label or byte"))?,
            ],
            "constant" => crate::body::data::hex(&f.constant).map_err(|e| fail(&e))?,
            "latin1" => v
                .encode_utf16()
                .map(|u| u8::try_from(u).map_err(|_| fail("Lossy single-byte character")))
                .collect::<Result<Vec<_>, _>>()?,
            "utf8" => v.as_bytes().to_vec(),
            "json" => serde_json::from_str::<serde_json::Value>(v)
                .map_err(|_| fail("Invalid JSON"))?
                .to_string()
                .into_bytes(),
            "hex" => crate::body::data::hex(v).map_err(|e| fail(&e))?,
            _ => return Err(fail("Unsupported type")),
        };
        if let Some(le) = len.take() {
            let n = u16::try_from(bytes.len()).map_err(|_| fail("Length exceeds 65535"))?;
            out.extend(if le { n.to_le_bytes() } else { n.to_be_bytes() })
        }
        if out.len() + bytes.len() > super::LIMIT {
            return Err(fail("Record exceeds 4 MiB"));
        }
        out.extend(bytes);
    }
    Ok(out)
}
pub fn decode(fields: &[Field], mut bytes: &[u8]) -> Result<Values, String> {
    validate(fields)?;
    let mut out = Values::new();
    let mut len = None;
    for f in fields {
        let fail = || format!("{} · truncated or invalid", f.name);
        let n = len.take().unwrap_or(bytes.len());
        let mut take = |size| {
            let (chunk, rest) = bytes.split_at_checked(size).ok_or_else(fail)?;
            bytes = rest;
            Ok::<_, String>(chunk)
        };
        let v = match f.kind.as_str() {
            "length BE" | "length LE" => {
                let b = take(2)?.try_into().map_err(|_| fail())?;
                let n = if f.kind == "length BE" {
                    u16::from_be_bytes(b)
                } else {
                    u16::from_le_bytes(b)
                };
                len = Some(n as usize);
                n.to_string()
            }
            "u8" => {
                let b = take(1)?[0];
                labels(&f.labels)
                    .find(|p| p.0 == b)
                    .map_or_else(|| b.to_string(), |p| p.1.into())
            }
            "constant" => {
                let expected = crate::body::data::hex(&f.constant).map_err(|_| fail())?;
                if take(expected.len())? != expected {
                    return Err(fail());
                }
                f.constant.clone()
            }
            "latin1" => take(n)?.iter().map(|&b| char::from(b)).collect(),
            "utf8" => std::str::from_utf8(take(n)?).map_err(|_| fail())?.into(),
            "json" => String::from_utf8_lossy(take(n)?).into_owned(),
            "hex" => super::hex(take(n)?),
            _ => return Err(fail()),
        };
        out.insert(f.name.clone(), v);
    }
    if !bytes.is_empty() {
        return Err("Trailing bytes".into());
    }
    Ok(out)
}
#[test]
fn gateway_exact_and_malformed() {
    let b = include_bytes!("../../fixtures/binary/read-devices.bin");
    let fields = gateway();
    let mut v = decode(&fields, b).unwrap();
    assert_eq!(v["Auth"], "jwt");
    assert_eq!(v["Method"], "Read");
    assert_eq!(v["Payload"], "{}");
    assert_eq!(encode(&fields, &v).unwrap(), b);
    for i in 0..17 {
        assert!(decode(&fields, &b[..i]).is_err())
    }
    let mut bad = *b;
    bad[16] = 1;
    assert!(decode(&fields, &bad).is_err());
    v.insert("Auth".into(), "".into());
    v.insert("Topic".into(), "é".into());
    v.insert("Method".into(), "97".into());
    let r = encode(&fields, &v).unwrap();
    assert_eq!(r[3], 1);
    assert_eq!(decode(&fields, &r).unwrap()["Method"], "97");
    v.insert("Topic".into(), "X".repeat(65536));
    assert!(encode(&fields, &v).is_err());
}
