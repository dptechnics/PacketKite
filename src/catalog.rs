//! Metadata-only discovery and the ordered, path-only Global index.
//! All functions that touch disk must run outside the GUI event loop.
use serde::{Deserialize, Serialize, de::IgnoredAny};
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
};

/// A reference to an original file. Missing entries retain their last known metadata.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Reference {
    pub path: PathBuf,
    pub name: String,
    pub openapi: bool,
    #[serde(skip)]
    pub missing: bool,
}

#[derive(Deserialize)]
struct Header {
    info: Info,
    openapi: Option<String>,
    item: Option<Items>,
}
struct Items;
impl<'de> Deserialize<'de> for Items {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct Array;
        impl<'de> serde::de::Visitor<'de> for Array {
            type Value = Items;
            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("a Postman item array")
            }
            fn visit_seq<A: serde::de::SeqAccess<'de>>(
                self,
                mut items: A,
            ) -> Result<Items, A::Error> {
                while items.next_element::<IgnoredAny>()?.is_some() {}
                Ok(Items)
            }
        }
        d.deserialize_seq(Array)
    }
}
#[derive(Deserialize)]
struct Info {
    title: Option<String>,
    name: Option<String>,
    schema: Option<String>,
    version: Option<IgnoredAny>,
}

fn read(path: &Path, limit: u64) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    if !path.is_file() {
        return Err(format!("Missing file: {}", path.display()));
    }
    fs::File::open(path)
        .and_then(|f| f.take(limit + 1).read_to_end(&mut bytes))
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 > limit {
        return Err("File exceeds size limit".into());
    }
    Ok(bytes)
}
/// Read just the identifying fields. Unknown subtrees (including bodies and scripts) are skipped.
pub fn inspect(path: &Path) -> Result<Reference, String> {
    let path = path
        .canonicalize()
        .map_err(|e| format!("{}: {e}", path.display()))?;
    let bytes = read(&path, 32 << 20)?;
    let bytes = bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(&bytes);
    let json = bytes.iter().find(|b| !b.is_ascii_whitespace()) == Some(&b'{');
    let header: Header = if json {
        serde_json::from_slice(bytes).map_err(|e| e.to_string())?
    } else {
        serde_yaml_ng::from_slice(bytes).map_err(|e| e.to_string())?
    };
    let openapi = header.openapi.is_some();
    let name = if let Some(v) = header.openapi {
        let version = v.split('.').collect::<Vec<_>>();
        if !matches!(version.as_slice(),["3","0"|"1"|"2",patch] if patch.parse::<u32>().is_ok())
            || header.info.version.is_none()
        {
            return Err("Expected OpenAPI 3.0, 3.1 or 3.2".into());
        }
        header.info.title.ok_or("Missing OpenAPI title")?
    } else {
        if !json
            || header.item.is_none()
            || !header.info.schema.is_some_and(|s| {
                s.ends_with("/collection/v2.1.0/collection.json")
                    || s.ends_with("/collection/json/v2.1.0/draft-07/collection.json")
            })
        {
            return Err("Expected Postman v2.1 or OpenAPI 3.x".into());
        }
        header.info.name.unwrap_or_else(|| {
            path.file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned()
        })
    };
    Ok(Reference {
        path,
        name,
        openapi,
        missing: false,
    })
}
/// Discover top-level files in filesystem order, without following directory links.
pub fn scan(dir: &Path) -> Result<Vec<Reference>, String> {
    let mut list = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for entry in fs::read_dir(dir).map_err(|e| e.to_string())?.flatten() {
        let path = entry.path();
        if path
            .extension()
            .and_then(|s| s.to_str())
            .is_some_and(|s| matches!(s.to_ascii_lowercase().as_str(), "json" | "yml" | "yaml"))
            && entry
                .file_type()
                .is_ok_and(|t| t.is_file() || t.is_symlink())
            && let Ok(item) = inspect(&path)
            && seen.insert(item.path.clone())
        {
            list.push(item)
        }
    }
    Ok(list)
}
/// Restore the saved order and retain moved or unreadable files in place.
pub fn restore(index: &Path) -> Result<Vec<Reference>, String> {
    if !index.try_exists().map_err(|e| e.to_string())? {
        return Ok(Vec::new());
    }
    let mut files: Vec<Reference> =
        serde_json::from_slice(&read(index, 4 << 20)?).map_err(|e| e.to_string())?;
    let mut seen = std::collections::HashSet::new();
    files.retain_mut(|f| {
        if let Ok(path) = f.path.canonicalize()
            && path.is_file()
        {
            f.path = path
        } else {
            f.missing = true
        }
        seen.insert(f.path.clone())
    });
    Ok(files)
}
/// Replace only the Global index, never a referenced document.
pub fn persist(index: &Path, files: &[Reference]) -> Result<(), String> {
    let bytes = serde_json::to_vec(files).map_err(|e| e.to_string())?;
    if bytes.len() > 4 << 20 {
        return Err("Global index exceeds 4 MiB".into());
    }
    write_settings(index, &bytes).map_err(|e| e.to_string())
}

/// Atomically replace an application preference or index on a worker thread.
/// A Windows reader can briefly block replacement. Never use for source documents.
pub fn write_settings(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let dir = path
        .parent()
        .ok_or_else(|| std::io::Error::other("Missing settings directory"))?;
    fs::create_dir_all(dir)?;
    let mut file = tempfile::NamedTempFile::new_in(dir)?;
    file.write_all(bytes)?;
    file.as_file().sync_all()?;
    for delay in [5, 15, 40, 100] {
        match file.persist(path) {
            Ok(_) => return Ok(()),
            Err(e) if cfg!(windows) && matches!(e.error.raw_os_error(), Some(5 | 32)) => {
                file = e.file;
                std::thread::sleep(std::time::Duration::from_millis(delay));
            }
            Err(e) => return Err(e.error),
        }
    }
    file.persist(path)?;
    Ok(())
}
