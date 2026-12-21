//! Collection metadata shares the same document and rename flow as the tree.
use super::*;

pub(super) fn show(
    ui: &mut Ui,
    path: &Path,
    file: &Collection,
    global: &[Reference],
    local: &[Reference],
) -> bool {
    ui.colored_label(colors(ui).accent, heading("Collection settings"));
    ui.add_space(12.);
    ui.heading(&file.doc.name);
    let list = [global, local]
        .into_iter()
        .find(|list| list.iter().any(|e| e.path == path));
    if let Some(entries) = list
        && let Some(entry) = entries.iter().find(|e| e.path == path)
    {
        ui.weak(organize::hint(entries, entry));
    }
    ui.add_space(8.);
    ui.separator();
    ui.add_space(14.);
    Grid::new("collection details")
        .spacing(vec2(32., 16.))
        .show(ui, |ui| {
            ui.weak("Format");
            ui.label("Postman Collection v2.1");
            ui.end_row();
            ui.weak("Source");
            ui.monospace(path.file_name().unwrap_or_default().to_string_lossy())
                .on_hover_text(path.display().to_string());
            ui.end_row();
            ui.weak("Requests");
            ui.label(file.doc.entries.len().to_string());
            ui.end_row();
            ui.weak("Folders");
            ui.label((file.rows.len() - file.doc.entries.len()).to_string());
            ui.end_row();
        });
    ui.add_space(22.);
    list.is_some() && ui.button("Rename collection").clicked()
}
