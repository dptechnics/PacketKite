//! Development-only release measurements. Touch only disposable generated files.
use packetkite::{
    document::{Document, structure::*},
    request::Draft,
};
use std::{fs, io::Write, path::Path, sync::Arc, time::Instant};
fn fixture(path: &Path) -> std::io::Result<()> {
    let mut doc: serde_json::Value =
        serde_json::from_str(include_str!("../fixtures/postman/roundtrip.json"))?;
    let folders=(0..50).map(|g|{
        let items=(g*20..g*20+20).map(|i|serde_json::json!({"name":format!("Request {i}"),"request":{"method":"GET","url":format!("http://127.0.0.1:18080/{i}"),"description":"x".repeat(1900)}})).collect::<Vec<_>>();
        serde_json::json!({"name":format!("Folder {g}"),"item":items})
    }).collect::<Vec<_>>();
    doc["item"] = folders.into();
    doc["info"]["description"] = "".into();
    doc["info"]["description"] = "x".repeat(2097152 - serde_json::to_vec(&doc)?.len()).into();
    fs::write(path, serde_json::to_vec(&doc)?)
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let out = Path::new(".local/m2a");
    fs::create_dir_all(out)?;
    let dir = tempfile::tempdir_in(out)?;
    let p = dir.path().join("first.json");
    let q = dir.path().join("second.json");
    fixture(&p)?;
    fixture(&q)?;
    let mut csv = fs::File::create(out.join("operations.csv"))?;
    writeln!(csv, "cycle,open_us,search_us,rename_us,transfer_us")?;
    let mut other = Snapshot(Arc::new(Document::open(&q)?), Default::default());
    for i in 1..=100 {
        let now = Instant::now();
        let doc = Document::open(&p)?;
        let open = now.elapsed().as_micros();
        let start = Instant::now();
        let found = doc
            .entries
            .iter()
            .filter(|e| e.name.to_lowercase().contains("request 999"))
            .count();
        let search = start.elapsed().as_micros();
        assert_eq!(found, 1);
        let mut current = Snapshot(Arc::new(doc), Default::default());
        let (rename, transfer) = if i <= 20 {
            let now = Instant::now();
            let renamed =
                commit(&current, None, &Change::Rename(vec![0], format!("Lab {i}")))?.remove(0);
            let rename = now.elapsed().as_micros();
            current.0 = Arc::new(renamed.doc);
            let now = Instant::now();
            let (src, dst) = if i % 2 == 1 {
                (&current, &other)
            } else {
                (&other, &current)
            };
            let mut out = commit(
                src,
                Some(dst),
                &Change::Transfer {
                    from: vec![0],
                    parent: vec![],
                    at: 0,
                    copy: false,
                },
            )?;
            other.0 = Arc::new(out.remove(if i % 2 == 1 { 0 } else { 1 }).doc);
            (rename, now.elapsed().as_micros().to_string())
        } else {
            (0, String::new())
        };
        writeln!(csv, "{i},{open},{search},{rename},{transfer}")?;
    }
    assert_eq!(Document::open(&p)?.entries.len(), 1000);
    let sample = dir.path().join("walter.v2.json");
    let draft = Draft {
        url: "http://127.0.0.1:18080/status".into(),
        ..Default::default()
    };
    let new = create(&sample, Some(("Status", &draft)), None)?;
    fs::copy(&sample, out.join("new.json"))?;
    commit(
        &Snapshot(Arc::new(new), Default::default()),
        None,
        &Change::Insert(vec![], "Devices".into(), None),
    )?;
    fs::copy(&sample, out.join("modified.json"))?;
    Ok(())
}
