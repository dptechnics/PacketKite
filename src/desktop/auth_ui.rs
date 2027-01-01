//! Request and settings views edit templates only. Generated headers are previews.
use super::*;
use packetkite::document::profile::{Auth, Profile};

pub(super) fn form(ui: &mut Ui, a: &mut Auth) -> bool {
    let before = a.clone();
    ui.horizontal_wrapped(|ui| {
        ui.label("Method");
        ComboBox::from_id_salt("auth-mode")
            .width(176.)
            .selected_text(a.label())
            .show_ui(ui, |ui| {
                for kind in ["", "noauth", "basic", "bearer", "apikey", "digest"] {
                    let next = Auth {
                        kind: kind.into(),
                        ..Default::default()
                    };
                    if ui.selectable_label(a.kind == kind, next.label()).clicked() && a.kind != kind
                    {
                        *a = next
                    }
                }
            });
        if a.kind == "apikey" {
            ui.selectable_value(&mut a.query, false, "Header");
            ui.selectable_value(&mut a.query, true, "Query");
        }
    });
    if !a.supported() {
        ui.colored_label(
            ui.visuals().warn_fg_color,
            format!(
                "{} is preserved. Choose a supported override to send.",
                a.kind
            ),
        );
    }
    if matches!(a.kind.as_str(), "basic" | "digest" | "apikey" | "bearer") {
        let id = ui.scope_id().with(("show", a.kind.as_str()));
        let mut show = ui.data(|d| d.get_temp::<bool>(id).unwrap_or_default());
        let width = (ui.available_width() - 175.).clamp(110., 430.);
        Grid::new("auth-fields")
            .spacing(vec2(12., 8.))
            .show(ui, |ui| {
                if a.kind != "bearer" {
                    ui.weak(if a.kind == "apikey" {
                        "Key name"
                    } else {
                        "Username"
                    });
                    ui.add_sized(
                        vec2(width, 28.),
                        TextEdit::singleline(&mut a.user).desired_width(width),
                    );
                    ui.end_row();
                }
                ui.weak(match a.kind.as_str() {
                    "apikey" => "Value",
                    "bearer" => "Token",
                    _ => "Password",
                });
                ui.add_sized(
                    vec2(width, 28.),
                    TextEdit::singleline(&mut a.secret)
                        .password(!show)
                        .desired_width(width)
                        .hint_text("Literal or {{variable}}"),
                );
                ui.checkbox(&mut show, "Reveal");
                ui.end_row();
            });
        ui.data_mut(|d| d.insert_temp(id, show));
        ui.weak("Literals are saved in plaintext. Use {{variable}} with Ask on use for secrets.");
    }
    *a != before
}
pub(super) fn preview(ui: &mut Ui, a: &Auth, source: &str) {
    let c = colors(ui);
    ui.horizontal_wrapped(|ui| {
        ui.colored_label(c.accent, heading(a.label()));
        ui.weak(format!("from {source}"));
        let text = match a.kind.as_str() {
            "basic" => "Authorization · Basic ••••••••",
            "bearer" => "Authorization · Bearer ••••••••",
            "digest" => "Authorization · Digest •••••••• after challenge",
            "apikey" if a.query => "Query · API key ••••••••",
            "apikey" => "Header · API key ••••••••",
            _ => "",
        };
        if !text.is_empty() {
            ui.monospace(text);
        }
    });
}
pub(super) fn request(ui: &mut Ui, d: &mut Draft, p: &Profile, at: &[usize]) -> bool {
    let mut a = d.auth.as_deref().cloned().unwrap_or_default();
    let changed = form(ui, &mut a);
    let (effective, source) = p.effective(at, &a);
    preview(ui, effective, &source);
    for h in d.headers.iter().filter(|h| !h.disabled) {
        if effective.kind != "noauth"
            && (h.key.eq_ignore_ascii_case("Authorization")
                || effective.kind == "apikey"
                    && !effective.query
                    && h.key.eq_ignore_ascii_case(&effective.user))
        {
            ui.colored_label(
                ui.visuals().warn_fg_color,
                "Manual header conflicts with generated authentication.",
            );
        }
        if h.key.eq_ignore_ascii_case("Cookie") && !d.bypass {
            ui.weak("Manual Cookie blocks sending if the jar also matches.");
        }
    }
    let cookie_change = d.socket.is_some() && behavior(ui, d, true, false);
    if changed {
        d.auth = (!a.kind.is_empty()).then(|| Box::new(a))
    }
    changed || cookie_change
}
pub(super) fn behavior(ui: &mut Ui, d: &mut Draft, collection: bool, http: bool) -> bool {
    let mut changed = false;
    ui.horizontal_wrapped(|ui| {
        if collection {
            let mut use_jar = !d.bypass;
            if ui
                .checkbox(&mut use_jar, "Use collection cookies")
                .on_hover_text("Send and store cookies when enabled in Collection settings.")
                .changed()
            {
                d.bypass = !use_jar;
                changed = true;
            }
        }
        if http {
            changed |= ui
                .checkbox(&mut d.redirects, "Follow redirects")
                .on_hover_text("Up to five redirects for GET or HEAD without a request body.")
                .changed();
        }
    });
    if http && d.redirects && (!matches!(d.method.as_str(), "GET" | "HEAD") || d.has_active_body())
    {
        ui.weak("Redirects pause for review unless you send GET or HEAD without a body.");
    }
    changed
}
pub(super) fn hints(ui: &mut Ui, d: &Draft, p: &Profile, at: &[usize]) {
    let fallback = Auth::default();
    let (a, _) = p.effective(at, d.auth.as_deref().unwrap_or(&fallback));
    let mut seen = std::collections::BTreeSet::new();
    for text in [&d.url, &a.user, &a.secret].into_iter().chain(
        d.headers
            .iter()
            .filter(|h| !h.disabled)
            .flat_map(|h| [&h.key, &h.value]),
    ) {
        for token in text
            .split("{{")
            .skip(1)
            .filter_map(|s| s.split_once("}}").map(|v| v.0))
        {
            if seen.insert(token) && seen.len() <= 4 {
                let found = p.variables.iter().find(|v| !v.disabled && v.name == token);
                let label = match found {
                    Some(v) if v.ask => "Ask on use",
                    Some(_) => "Collection variable",
                    None => "Missing variable",
                };
                ui.colored_label(
                    if found.is_none() {
                        ui.visuals().error_fg_color
                    } else {
                        colors(ui).accent
                    },
                    format!("{{{{{token}}}}} · {label}"),
                );
            }
        }
    }
}
