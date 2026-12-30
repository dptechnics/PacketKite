use super::style::*;
use egui::*;
use packetkite::{
    document::Entry,
    request::{Draft, Header},
};

pub(super) fn editor(
    ui: &mut Ui,
    draft: &mut Draft,
    focus: bool,
    busy: bool,
    entry: Option<&Entry>,
    profile: Option<&packetkite::document::profile::Profile>,
    controls: &mut super::tls_ui::Controls,
) -> (bool, bool, bool) {
    let mut changed = false;
    let c = colors(ui);
    if entry.is_none()
        && draft.body.as_ref().is_some_and(|b| {
            b.text.len() + b.variables.len() + b.bytes.len() >= super::session::MAX_MANIFEST
        })
    {
        ui.colored_label(ui.visuals().warn_fg_color,"Draft exceeds the 16 MiB session limit. Save the request or export its body before closing.");
    }
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), HEIGHT), Sense::hover());
    let save_rect = Rect::from_min_size(row.right_top() - vec2(86., 0.), vec2(86., HEIGHT));
    let send_rect = save_rect
        .translate(vec2(-108., 0.))
        .with_max_x(save_rect.left() - GAP);
    let group = row.with_max_x(send_rect.left() - GAP);
    let method = group.with_max_x(group.left() + 92.);
    let url = group.with_min_x(method.right());
    ui.painter().rect_filled(method, 5., c.chrome);
    let mut chooser = ui.new_child(
        UiBuilder::new()
            .max_rect(method)
            .layout(Layout::centered_and_justified(Direction::TopDown)),
    );
    chooser.spacing_mut().interact_size.y = HEIGHT;
    if entry.is_some_and(|e| !e.editable_method()) {
        chooser.disable();
    }
    egui::ComboBox::from_id_salt("method")
        .width(method.width())
        .truncate()
        .selected_text(heading(&draft.method).color(c.accent))
        .show_ui(&mut chooser, |ui| {
            ui.label("Custom method");
            changed |= ui
                .add(TextEdit::singleline(&mut draft.method).desired_width(128.))
                .changed();
            ui.separator();
            for m in [
                "GET", "POST", "PUT", "PATCH", "DELETE", "HEAD", "OPTIONS", "TRACE",
            ] {
                changed |= ui
                    .selectable_value(&mut draft.method, m.to_owned(), m)
                    .changed();
            }
        });
    let readonly = entry.is_some_and(|e| !e.editable_url());
    let mut reference = draft.url.as_str();
    let edit = if readonly {
        TextEdit::singleline(&mut reference)
    } else {
        TextEdit::singleline(&mut draft.url)
    };
    let response = ui.place(
        url.shrink2(vec2(12., 0.)),
        edit.font(TextStyle::Monospace)
            .align(Align2::LEFT_CENTER)
            .frame(egui::Frame::NONE)
            .clip_text(true)
            .hint_text("Enter an HTTP or HTTPS URL"),
    );
    if response.changed() {
        draft.parse_url();
        changed = true;
    }
    let select_url = !Popup::is_any_open(ui.ctx())
        && !ui.memory(|m| m.top_modal_layer().is_some())
        && ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::L));
    if focus || select_url {
        response.request_focus();
        if select_url && let Some(mut state) = TextEdit::load_state(ui.ctx(), response.id) {
            state.cursor.set_char_range(Some(text::CCursorRange::two(
                text::CCursor::new(0),
                text::CCursor::new(draft.url.chars().count()),
            )));
            state.store(ui.ctx(), response.id);
        }
    }
    ui.painter()
        .rect_stroke(group, 5., Stroke::new(1., c.border), StrokeKind::Inside);
    if response.has_focus() || ui.memory(|m| m.focused() == Some(response.id)) {
        ui.painter().hline(
            group.x_range(),
            group.bottom() - 1.,
            Stroke::new(2., c.accent),
        );
    }
    if readonly {
        response.on_hover_text("Read-only to preserve the structured URL and its query fields. Select and copy the URL to a temporary request to change it.");
    }
    let send = ui.place(
        send_rect,
        Button::new(heading(if busy { "Cancel" } else { "     Send" }).color(Color32::WHITE))
            .fill(if busy {
                Color32::from_rgb(174, 54, 49)
            } else {
                TEAL
            })
            .stroke(Stroke::NONE),
    );
    let mut download = false;
    if !busy {
        send.context_menu(|ui| {
            if ui.button("Send and download response…").clicked() {
                download = true;
                controls.download = true;
                ui.close()
            }
        });
        plane(
            ui.painter(),
            send_rect.left_center() + vec2(27., 0.),
            14.,
            Color32::WHITE,
        );
    }
    if send.has_focus() || send.hovered() {
        ui.painter().rect_stroke(
            send_rect.expand(2.),
            6.,
            Stroke::new(1., c.accent),
            StrokeKind::Outside,
        );
    }
    let save_clicked = {
        let mut save_ui = ui.new_child(
            UiBuilder::new()
                .max_rect(save_rect)
                .layout(Layout::centered_and_justified(Direction::TopDown)),
        );

        let save = save_ui.add(
            Button::new("     Save")
                .fill(c.paper)
                .stroke(Stroke::new(1., c.border)),
        );
        let icon = save_rect.left_center() + vec2(23., 0.);
        let p = save_ui.painter();
        let stroke = Stroke::new(1.1, c.muted);
        p.rect_stroke(
            Rect::from_center_size(icon, vec2(13., 13.)),
            2.,
            stroke,
            StrokeKind::Inside,
        );
        p.rect_stroke(
            Rect::from_center_size(icon + vec2(0., 3.5), vec2(8., 6.)),
            1.,
            stroke,
            StrokeKind::Inside,
        );
        p.rect_stroke(
            Rect::from_center_size(icon - vec2(0., 4.), vec2(7., 4.)),
            1.,
            stroke,
            StrokeKind::Inside,
        );
        if save.has_focus() || save.hovered() {
            ui.painter().rect_stroke(
                save_rect,
                5.,
                Stroke::new(1.5, c.accent),
                StrokeKind::Inside,
            );
        }
        save.on_hover_text(if entry.is_some() {
            "Save all pending changes in this collection, including other requests."
        } else {
            "Choose a collection and name for this request."
        })
        .clicked()
    };
    ui.add_space(8.);
    #[cfg(feature = "review")]
    let initial = matches!(
        std::env::var("KITE_SCENE").as_deref(),
        Ok("query" | "structured")
    );
    #[cfg(not(feature = "review"))]
    let initial = false;
    let mut page = controls.section.unwrap_or(u8::from(initial));
    #[cfg(feature = "review")]
    if matches!(
        std::env::var("KITE_SCENE").as_deref(),
        Ok("override" | "api-key" | "masked" | "authenticated" | "access-dark")
    ) {
        page = 2
    }
    let empty = Default::default();
    let profile = profile.unwrap_or(&empty);
    let at = entry.map_or(&[][..], |e| e.folder.as_slice());
    let mut add = false;
    let (title, _) = ui.allocate_exact_size(vec2(ui.available_width(), 32.), Sense::hover());
    let mut bar = ui.new_child(
        UiBuilder::new()
            .max_rect(title)
            .layout(Layout::left_to_right(Align::Center)),
    );
    let sections = [
        (1, format!("Parameters  {}", draft.params.len())),
        (0, format!("Headers  {}", draft.headers.len())),
        (2, "Authorization".to_owned()),
        (4, "Body".to_owned()),
        (3, "Settings".to_owned()),
    ];
    let compact = bar.available_width() < 570.;
    let current = page;
    let mut sections_ui = |ui: &mut Ui| {
        for (index, title) in &sections {
            let button = ui.selectable_value(&mut page, *index, title.as_str());
            if compact && button.clicked() {
                ui.close()
            }
            if *index == 3 {
                button.on_hover_text("Redirects, cookies and TLS verification");
            }
        }
    };
    if compact {
        let title = sections
            .iter()
            .find(|(i, _)| *i == current)
            .map_or("Request", |(_, s)| s.as_str());
        bar.menu_button(format!("{title}  ▼"), |ui| {
            sections_ui(ui);
            if !busy {
                ui.separator();
                if ui.button("Send and download response…").clicked() {
                    controls.download = true;
                    download = true;
                    ui.close();
                }
            }
        });
    } else {
        sections_ui(&mut bar);
        let reserve = if page < 2 { 115. } else { 0. };
        let hint =
            "Choose a new file, then send. Saves the original bytes, including any sensitive data.";
        if !busy
            && bar.available_width() > reserve + 225.
            && bar
                .small_button("Send and download response…")
                .on_hover_text(hint)
                .clicked()
        {
            download = true;
            controls.download = true;
        }
    }
    #[cfg(feature = "review")]
    if std::env::var("KITE_SCENE").is_ok_and(|s| s.starts_with("body-")) {
        page = 4
    }
    #[cfg(feature = "review")]
    if matches!(
        std::env::var("KITE_SCENE").as_deref(),
        Ok("inherit-tls" | "override-tls" | "warning-tls")
    ) {
        page = 3;
    }
    controls.section = Some(page);
    let params = page == 1;
    let fixed = if params {
        readonly
    } else {
        entry.is_some_and(|e| !e.header_editable)
    };
    if page < 2 {
        bar.with_layout(Layout::right_to_left(Align::Center), |ui| {
            add = ui
                .add_enabled(
                    !fixed,
                    Button::new(
                        RichText::new(if params { "+  Parameter" } else { "+  Header" })
                            .color(c.accent),
                    )
                    .frame(false),
                )
                .clicked();
        });
    }
    rule(ui, title);
    ui.add_space(4.);
    if let Some(w) =
        packetkite::tls::Policy::effective(profile.tls.as_deref(), draft.tls.as_deref()).insecure()
    {
        ui.colored_label(ui.visuals().error_fg_color, w);
    }
    super::auth_ui::hints(ui, draft, profile, at);
    if page == 4 {
        changed |= controls.body.show(ui, draft, &controls.owner);
    } else if page == 3 {
        ScrollArea::vertical()
            .id_salt("request-tls")
            .show(ui, |ui| {
                changed |= super::auth_ui::behavior(ui, draft, entry.is_some(), true);
                ui.separator();
                ui.strong("TLS security");
                changed |= controls.edit(ui, &mut draft.tls, profile.tls.as_deref(), true);
            });
    } else if page == 2 {
        ScrollArea::vertical().id_salt("auth").show(ui, |ui| {
            changed |= super::auth_ui::request(ui, draft, profile, at);
        });
    } else if params {
        ui.add_enabled_ui(!fixed, |ui| {
            if parameters(ui, draft, add) {
                draft.rebuild_url();
                changed = true
            }
        });
    } else {
        draft.header_meta.resize(draft.headers.len(), None);
        if add {
            draft.headers.push(Header::default());
            draft.header_meta.push(None);
            changed = true;
        }
        ScrollArea::vertical()
            .id_salt("headers")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.add_enabled_ui(!fixed, |ui| {
                    changed |= grid(ui, &mut draft.headers, &mut draft.header_meta, fixed, add)
                });
            });
    }
    (
        download
            || send
                .on_hover_text(if busy {
                    "Esc".to_owned()
                } else {
                    format!("{SEND_KEY} · Right-click to download the response")
                })
                .clicked(),
        save_clicked,
        changed,
    )
}

fn grid(
    ui: &mut Ui,
    headers: &mut Vec<Header>,
    meta: &mut Vec<Option<String>>,
    file: bool,
    add: bool,
) -> bool {
    let mut changed = false;
    let c = colors(ui);
    let mut remove = None;
    let width = ui.available_width();
    let height = 32.;
    let rows = headers.len().max(1);
    let (table, _) =
        ui.allocate_exact_size(vec2(width, height * (rows + 1) as f32), Sense::hover());
    let flag = table.left() + 40.;
    let split = flag + (width - 40.) * 0.32;
    let top = table.with_max_y(table.top() + height);
    let stroke = Stroke::new(1., c.line);
    ui.painter().rect_filled(top, 5., c.table);
    for (x, label) in [(flag, "Key"), (split, "Value")] {
        ui.painter().text(
            pos2(x + 12., top.center().y),
            Align2::LEFT_CENTER,
            label,
            FontId::proportional(13.),
            c.muted,
        );
        ui.painter().vline(x, table.y_range(), stroke);
    }
    let count = headers.len();
    let mut blank = Header::default();
    for index in 0..rows {
        let row = top.translate(vec2(0., height * (index + 1) as f32));
        if !(ui.is_rect_visible(row) || add && index + 1 == count) {
            continue;
        }
        ui.painter().hline(row.x_range(), row.top(), stroke);
        if count == 0 && file {
            ui.painter().text(
                pos2(flag + 12., row.center().y),
                Align2::LEFT_CENTER,
                "No headers",
                FontId::proportional(13.),
                c.muted,
            );
            continue;
        }
        let h = headers.get_mut(index).unwrap_or(&mut blank);
        ui.push_id(index, |ui| {
            let check = row.with_max_x(flag).shrink2(vec2(10., 6.));
            let enabled = !h.disabled;
            if file || count == 0 {
                let box_rect = Rect::from_center_size(check.center(), vec2(14., 14.));
                ui.painter().rect(
                    box_rect,
                    3.,
                    if enabled && count > 0 { TEAL } else { c.paper },
                    stroke,
                    StrokeKind::Inside,
                );
                if enabled && count > 0 {
                    let a = check.center();
                    ui.painter().add(Shape::line(
                        vec![a + vec2(-3.5, 0.), a + vec2(-1., 3.), a + vec2(4., -3.)],
                        Stroke::new(1.6, Color32::WHITE),
                    ));
                }
                if file {
                    ui.interact(check, ui.scope_id().with("state"), Sense::hover())
                        .on_hover_text(if enabled {
                            "Enabled · read-only"
                        } else {
                            "Disabled · excluded from Send"
                        });
                }
            } else {
                let mut on = enabled;
                ui.place(check, Checkbox::without_text(&mut on))
                    .on_hover_text("Include this header when sending");
                changed |= on != enabled;
                h.disabled = !on;
            }
            let key = row.with_min_x(flag).with_max_x(split);
            let value = row
                .with_min_x(split)
                .with_max_x(row.right() - if file { 0. } else { 32. });
            for (rect, text, hint) in [
                (key, &mut h.key, "Header name"),
                (value, &mut h.value, "Value"),
            ] {
                let response = ui.place(
                    rect.shrink2(vec2(12., 1.)),
                    TextEdit::singleline(text)
                        .id(ui.scope_id().with(hint))
                        .frame(egui::Frame::NONE)
                        .align(Align2::LEFT_CENTER)
                        .clip_text(true)
                        .text_color(if h.disabled { c.muted } else { c.ink })
                        .hint_text(hint),
                );
                changed |= response.changed();
                if add && index + 1 == count && rect == key {
                    response.request_focus();
                    response.scroll_to_me(None);
                }
                if response.has_focus() {
                    ui.painter().rect_stroke(
                        rect,
                        2.,
                        Stroke::new(1.5, c.accent),
                        StrokeKind::Inside,
                    );
                }
            }
            if !file
                && count > 0
                && ui
                    .place(
                        row.with_min_x(row.right() - 32.),
                        Button::new("×").frame(false),
                    )
                    .on_hover_text("Remove header")
                    .clicked()
            {
                remove = Some(index);
            }
        });
    }
    if !blank.key.is_empty() || !blank.value.is_empty() {
        headers.push(blank);
    }
    if let Some(i) = remove {
        headers.remove(i);
        meta.remove(i);
        changed = true;
    }
    ui.painter()
        .rect_stroke(table, 5., stroke, StrokeKind::Inside);
    changed
}

fn parameters(ui: &mut Ui, d: &mut Draft, add: bool) -> bool {
    let mut changed = add;
    let mut action = None;
    if add {
        d.params.push(Default::default())
    }
    if d.params.is_empty() {
        ui.weak("No query parameters. Edit the URL or add a parameter.");
        return false;
    }
    let count = d.params.len();
    let width = ((ui.available_width() - 220.) / 3.).max(92.);
    ScrollArea::both()
        .id_salt("query")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            Grid::new("query rows")
                .striped(true)
                .spacing(vec2(5., 5.))
                .show(ui, |ui| {
                    for title in ["On", "Key", "=", "Value", "Description", "Order"] {
                        if matches!(title, "Key" | "Value" | "Description") {
                            ui.add_sized(
                                vec2(width, 24.),
                                Label::new(RichText::new(title).color(colors(ui).muted))
                                    .halign(Align::Min),
                            );
                        } else {
                            ui.weak(title);
                        }
                    }
                    ui.end_row();
                    for (i, p) in d.params.iter_mut().enumerate() {
                        let mut enabled = !p.disabled;
                        changed |= ui
                            .add(Checkbox::without_text(&mut enabled))
                            .on_hover_text("Include this parameter in the URL")
                            .changed();
                        p.disabled = !enabled;
                        let key = ui.add(
                            TextEdit::singleline(&mut p.key)
                                .desired_width(width)
                                .hint_text("Name"),
                        );
                        changed |= key.changed();
                        if add && i + 1 == count {
                            key.request_focus();
                            key.scroll_to_me(None)
                        }
                        let mut equal = p.value.is_some();
                        if ui
                            .add(Checkbox::without_text(&mut equal))
                            .on_hover_text("Include an equals sign, even when the value is empty")
                            .changed()
                        {
                            p.value = equal.then(String::new);
                            changed = true;
                        }
                        let mut value = String::new();
                        if ui
                            .add(
                                TextEdit::singleline(p.value.as_mut().unwrap_or(&mut value))
                                    .desired_width(width)
                                    .hint_text("Value"),
                            )
                            .changed()
                        {
                            if p.value.is_none() {
                                p.value = Some(value)
                            }
                            changed = true
                        }
                        changed |= ui
                            .add(
                                TextEdit::singleline(&mut p.description)
                                    .desired_width(width)
                                    .hint_text("Description"),
                            )
                            .changed();
                        ui.horizontal(|ui| {
                            if ui
                                .add_enabled(i > 0, Button::new("↑"))
                                .on_hover_text("Move up")
                                .clicked()
                            {
                                action = Some((i, Some(i.saturating_sub(1))))
                            }
                            if ui
                                .add_enabled(i + 1 < count, Button::new("↓"))
                                .on_hover_text("Move down")
                                .clicked()
                            {
                                action = Some((i, Some(i + 1)))
                            }
                            if ui.button("×").on_hover_text("Remove parameter").clicked() {
                                action = Some((i, None))
                            }
                        });
                        ui.end_row();
                    }
                });
        });
    if let Some((i, to)) = action {
        if let Some(j) = to {
            d.params.swap(i, j)
        } else {
            d.params.remove(i);
        }
        changed = true
    }
    changed
}
