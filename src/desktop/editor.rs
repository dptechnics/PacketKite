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
) -> (bool, bool, bool) {
    let mut changed = false;
    let c = colors(ui);
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), HEIGHT), Sense::hover());
    let save_rect = Rect::from_min_size(row.right_top() - vec2(86., 0.), vec2(86., HEIGHT));
    let send_rect = if entry.is_none() {
        row.with_min_x(row.right() - 100.)
    } else {
        save_rect
            .translate(vec2(-108., 0.))
            .with_max_x(save_rect.left() - GAP)
    };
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
    changed |= response.changed();
    if focus {
        response.request_focus();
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
    if !busy {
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
    let save_clicked = if entry.is_some() {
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
        save.clicked()
    } else {
        false
    };
    ui.add_space(8.);
    let (title, _) = ui.allocate_exact_size(vec2(ui.available_width(), 32.), Sense::hover());
    ui.place(
        title.with_max_x(title.left() + 110.),
        Label::new(heading("Request headers")),
    );
    let add = entry.is_none()
        && ui
            .place(
                title.with_min_x(title.right() - 112.),
                Button::new(RichText::new("+  Add header").color(c.accent)).frame(false),
            )
            .clicked();
    if add {
        draft.headers.push(Header::default());
    }
    rule(ui, title);
    ui.add_space(4.);
    ScrollArea::vertical()
        .id_salt("headers")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            changed |= grid(ui, &mut draft.headers, entry.is_some(), add);
        });
    (
        send.on_hover_text(if busy { "Esc" } else { SEND_KEY })
            .clicked(),
        save_clicked,
        changed,
    )
}

fn grid(ui: &mut Ui, headers: &mut Vec<Header>, file: bool, add: bool) -> bool {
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
                ui.place(check, Checkbox::without_text(&mut on));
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
    }
    ui.painter()
        .rect_stroke(table, 5., stroke, StrokeKind::Inside);
    changed
}
