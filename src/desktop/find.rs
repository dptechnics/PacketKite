//! Search unopened collections one at a time. Return only bounded matching links.
use super::*;

#[derive(Default)]
pub(super) struct Search {
    query: String,
    local: bool,
    pending: Option<Job<Vec<session::Link>>>,
    hits: Vec<session::Link>,
}
impl Search {
    pub(super) fn show(
        &mut self,
        ui: &mut Ui,
        query: &str,
        local: bool,
        entries: &[Reference],
        s: &Store,
    ) -> Option<session::Link> {
        let query = query.trim().to_lowercase();
        if self.query != query || self.local != local {
            self.pending = None;
            self.query = query.clone();
            self.local = local;
            self.hits.clear();
            let paths: Vec<_> = entries
                .iter()
                .filter(|e| !e.missing && !s.docs.contains_key(&e.path))
                .map(|e| e.path.clone())
                .collect();
            if !query.is_empty() && !paths.is_empty() {
                self.pending = Some(Job::spawn(ui.ctx(), async move {
                    tokio::time::sleep(std::time::Duration::from_millis(120)).await;
                    let mut hits = vec![];
                    for path in paths {
                        let needle = query.clone();
                        let room = 200 - hits.len();
                        let result = tokio::task::spawn_blocking(move || {
                            let Ok(doc) = Document::open(&path) else {
                                return vec![];
                            };
                            let name = doc.name.to_lowercase().contains(&needle);
                            let mut folder = None;
                            let mut out = vec![];
                            for row in sidebar::rows(&doc.tree) {
                                if folder.is_some_and(|depth| row.at.len() <= depth) {
                                    folder = None
                                }
                                let Some(index) = row.request() else {
                                    if folder.is_none()
                                        && row.label().to_lowercase().contains(&needle)
                                    {
                                        folder = Some(row.at.len())
                                    }
                                    continue;
                                };
                                let e = &doc.entries[index];
                                if name
                                    || folder.is_some()
                                    || e.documentation
                                        .as_ref()
                                        .is_some_and(|doc| doc.to_lowercase().contains(&needle))
                                    || [&e.name, &e.draft.url, &e.draft.method]
                                        .iter()
                                        .any(|v| v.to_lowercase().contains(&needle))
                                {
                                    out.push(session::Link {
                                        path: path.clone(),
                                        ambiguous: false,
                                        fingerprint: e.fingerprint,
                                        name: e.name.clone(),
                                        method: e.draft.method.clone(),
                                    });
                                    if out.len() == room {
                                        break;
                                    }
                                }
                            }
                            out
                        })
                        .await;
                        if let Ok(rows) = result {
                            hits.extend(rows)
                        }
                        if hits.len() == 200 {
                            break;
                        }
                    }
                    hits
                }));
            }
        }
        if let Some(hits) = done(&mut self.pending) {
            self.hits = hits
        }
        if self.pending.is_some() {
            ui.weak("Searching files…");
        }
        let mut selected = None;
        if !self.hits.is_empty() {
            ui.weak("In unopened collections");
            ScrollArea::vertical()
                .id_salt("results")
                .max_height(190.)
                .show_rows(ui, 22., self.hits.len(), |ui, range| {
                    for i in range {
                        let hit = &self.hits[i];
                        let label = format!("{}   {}", hit.method, hit.name);
                        if ui
                            .add(Button::new(label).frame(false).truncate())
                            .on_hover_text(hit.path.display().to_string())
                            .clicked()
                        {
                            selected = Some(hit.clone())
                        }
                    }
                });
            if self.hits.len() == 200 {
                ui.weak("First 200 matches. Refine the search.");
            }
        }
        selected
    }
}
