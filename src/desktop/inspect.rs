//! Shared structured inspector. The byte grid borrows the same allocation as the index.
use super::bytes_ui::GridState;
use egui::*;
use packetkite::body::index::{self, Item};
pub(super) struct Inspector {
    bytes: Vec<u8>,
    rows: Vec<Item>,
    xml: bool,
    selected: Option<usize>,
    grid: GridState,
    split: bool,
    filter: String,
    scroll: bool,
    message: String,
}
impl Inspector {
    pub fn new(bytes: Vec<u8>, rows: Vec<Item>, xml: bool) -> Self {
        Self {
            bytes,
            rows,
            xml,
            selected: None,
            grid: Default::default(),
            split: false,
            filter: String::new(),
            scroll: false,
            message: String::new(),
        }
    }
    fn select(&mut self, i: usize) {
        self.selected = Some(i);
        index::reveal(&mut self.rows, i);
        let r = &self.rows[i].span;
        self.grid.mark(r.start, r.len());
        self.scroll = true;
        self.message.clear();
    }
    fn tree(&mut self, ui: &mut Ui) {
        let ids = index::visible(&self.rows);
        let mut area = ScrollArea::both().id_salt("structured");
        if std::mem::take(&mut self.scroll)
            && let Some(i) = self.selected
            && let Ok(pos) = ids.binary_search(&i)
        {
            area = area.vertical_scroll_offset(
                pos.saturating_sub(2) as f32 * (19. + ui.spacing().item_spacing.y),
            )
        }
        area.show_rows(ui, 19., ids.len(), |ui, range| {
            for &id in &ids[range] {
                ui.horizontal(|ui| {
                    let row = &mut self.rows[id];
                    ui.add_space(row.depth as f32 * 14.);
                    if row.next > id + 1 {
                        if ui.small_button(if row.open { "−" } else { "+" }).clicked() {
                            row.open = !row.open
                        }
                    } else {
                        ui.add_space(19.)
                    }
                    let resp = ui.selectable_label(
                        self.selected == Some(id),
                        RichText::new(format!("{:06X}  {}", row.span.start, row.label)).monospace(),
                    );
                    resp.context_menu(|ui| {
                        if ui.button("Expand immediate children").clicked() {
                            self.rows[id].open = true;
                            let mut child = id + 1;
                            while child < self.rows[id].next {
                                self.rows[child].open = true;
                                child = self.rows[child].next
                            }
                            ui.close();
                        }
                        let bytes = &self.bytes[self.rows[id].span.clone()];
                        if bytes.len() <= 262144 {
                            if ui.button("Copy hex").clicked() {
                                ui.ctx()
                                    .copy_text(bytes.iter().map(|b| format!("{b:02X} ")).collect());
                                ui.close()
                            }
                            if self.xml {
                                if let Ok(s) = std::str::from_utf8(bytes) {
                                    if ui.button("Copy original fragment").clicked() {
                                        ui.ctx().copy_text(s.to_owned());
                                        ui.close()
                                    }
                                    if ui.button("Copy name").clicked() {
                                        ui.ctx().copy_text(
                                            s.trim_start_matches('<')
                                                .split([' ', '>', '/', '=', '\n', '\t'])
                                                .next()
                                                .unwrap_or("")
                                                .into(),
                                        );
                                        ui.close()
                                    }
                                    if let Some((_, v)) = s.split_once('=')
                                        && !s.starts_with('<')
                                        && ui.button("Copy attribute value").clicked()
                                    {
                                        ui.ctx()
                                            .copy_text(v.trim().trim_matches(['\'', '"']).into());
                                        ui.close()
                                    }
                                    if ui.button("Copy text").clicked() {
                                        let mut value = String::new();
                                        for r in &self.rows[id..self.rows[id].next] {
                                            if r.label.starts_with("Text")
                                                || r.label.starts_with("CDATA")
                                            {
                                                value.push_str(
                                                    String::from_utf8_lossy(
                                                        &self.bytes[r.span.clone()],
                                                    )
                                                    .trim_start_matches("<![CDATA[")
                                                    .trim_end_matches("]]>"),
                                                )
                                            }
                                        }
                                        ui.ctx().copy_text(value);
                                        ui.close()
                                    }
                                }
                            } else if ui.button("Copy diagnostic").clicked() {
                                ui.ctx().copy_text(minicbor::display(bytes).to_string());
                                ui.close()
                            }
                        } else {
                            ui.weak("Large selection · use Save selected");
                        }
                    });
                    if resp.clicked() {
                        self.select(id)
                    }
                });
            }
        });
    }
    pub fn borrow_view(
        &mut self,
        ui: &mut Ui,
        bytes: &mut Vec<u8>,
    ) -> Option<std::ops::Range<usize>> {
        std::mem::swap(&mut self.bytes, bytes);
        let result = self.show(ui);
        std::mem::swap(&mut self.bytes, bytes);
        result
    }
    pub fn show(&mut self, ui: &mut Ui) -> Option<std::ops::Range<usize>> {
        let mut save = None;
        ui.horizontal_wrapped(|ui| {
            ui.toggle_value(&mut self.split, "Split Hex");
            if ui.small_button("Collapse all").clicked() {
                for r in &mut self.rows {
                    r.open = false
                }
            }
            if self.rows.len() <= 4096 && ui.small_button("Expand all").clicked() {
                for r in &mut self.rows {
                    r.open = true
                }
            }
            ui.add(
                TextEdit::singleline(&mut self.filter)
                    .hint_text("Node name or value")
                    .desired_width(125.),
            );
            if ui.small_button("Next node").clicked() {
                let n = self.rows.len();
                let start = self.selected.map_or(0, |v| v + 1);
                let key = self.filter.to_lowercase();
                let binary = packetkite::body::data::hex(&self.filter)
                    .ok()
                    .filter(|v| !v.is_empty());
                if let Some(i) = (0..n).map(|i| (start + i) % n).find(|&i| {
                    let row = &self.rows[i];
                    if row.label.to_lowercase().contains(&key) {
                        return true;
                    }
                    if row.next != i + 1 {
                        return false;
                    }
                    let span = if self.xml {
                        row.span.clone()
                    } else {
                        row.header..row.span.end
                    };
                    let b = &self.bytes[span];
                    if !self.xml && row.label.contains("Bytes") {
                        return binary
                            .as_ref()
                            .is_some_and(|k| memchr::memmem::find(b, k).is_some());
                    }
                    std::str::from_utf8(b).is_ok_and(|s| s.to_lowercase().contains(&key))
                }) {
                    self.select(i)
                } else {
                    self.message = "No matching node".into()
                }
            }
            if let Some(i) = self.selected {
                let r = &self.rows[i];
                ui.monospace(format!("@{} · {} B", r.span.start, r.span.len()));
                if ui.small_button("Save selected…").clicked() {
                    save = Some(r.span.clone())
                }
                if r.header < r.span.end && !self.xml {
                    if ui.small_button("Header").clicked() {
                        self.grid.mark(r.span.start, r.header - r.span.start);
                        self.split = true
                    }
                    if r.next == i + 1 && ui.small_button("Payload").clicked() {
                        self.grid.mark(r.header, r.span.end - r.header);
                        self.split = true
                    }
                }
            }
            if !self.message.is_empty() {
                ui.weak(&self.message);
            }
        });
        if self.split {
            Panel::left(ui.scope_id().with("node-side"))
                .resizable(true)
                .default_size(ui.available_width() * 0.43)
                .size_range(130. ..=ui.available_width().max(260.) * 0.75)
                .show(ui, |ui| self.tree(ui));
            let old = (self.grid.cursor, self.grid.anchor);
            self.grid.view(ui, &self.bytes, 0);
            if old != (self.grid.cursor, self.grid.anchor) {
                let range = self.grid.range(self.bytes.len());
                self.selected = index::locate(&self.rows, range.clone());
                self.message.clear();
                if let Some(i) = self.selected {
                    index::reveal(&mut self.rows, i);
                    self.scroll = true;
                    if range.len() > 1 && range != self.rows[i].span {
                        self.message = "Containing item".into()
                    }
                } else {
                    self.message = "Multiple items or end".into()
                }
            }
        } else {
            self.tree(ui)
        }
        save
    }
    #[cfg(feature = "review")]
    pub fn seed(&mut self, scene: &str) {
        for r in &mut self.rows {
            r.open = true
        }
        self.split = scene != "xml-tree" && scene != "expanded";
        if let Some(i) = self.rows.iter().position(|r| {
            r.label.contains(if scene == "byte-string" {
                "Bytes"
            } else {
                "F16"
            })
        }) {
            self.select(i)
        }
    }
}
