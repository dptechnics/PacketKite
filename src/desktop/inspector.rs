//! Certificate parsing, native file dialogs and exports run on workers.
use super::*;
use packetkite::tls::{
    Check, Evidence, Summary, Trace,
    certificate::{self, Der, Details},
};
use std::sync::Arc;

type Parsed = Result<((usize, usize), Details), String>;
#[derive(Default)]
pub(super) struct Inspector {
    pub trace: Trace,
    pub open: bool,
    hop: usize,
    offline: Option<Arc<[Der]>>,
    reading: Option<Job<Result<Vec<Der>, String>>>,
    save: Option<Job<Result<(), String>>>,
    parsed: std::collections::BTreeMap<(usize, usize), Details>,
    parsing: Option<Job<Parsed>>,
    message: String,
}
fn row(ui: &mut Ui, name: &str, value: &str) {
    let value = if value.is_empty() {
        "Unavailable"
    } else {
        value
    };
    let width = ui.available_width();
    ui.horizontal_top(|ui| {
        ui.add_sized(
            vec2((width * 0.30).min(162.), 18.),
            Label::new(RichText::new(name).color(colors(ui).muted))
                .wrap()
                .halign(Align::Min),
        );
        let available = ui.available_width();
        ui.allocate_ui_with_layout(
            vec2((available - 60.).max(40.), 18.),
            Layout::top_down(Align::Min),
            |ui| {
                ui.add(Label::new(value).wrap().selectable(true));
            },
        );
        if ui
            .small_button("Copy")
            .on_hover_text("Copy value")
            .clicked()
        {
            ui.ctx().copy_text(value.to_owned())
        }
    });
}
fn summary(ui: &mut Ui, s: &Summary) {
    if matches!(s.trust, Check::Disabled) || matches!(s.hostname, Check::Disabled) {
        ui.colored_label(
            ui.visuals().warn_fg_color,
            "Warning · Verification disabled · identity unverified",
        );
    }
    row(ui, "TLS version", &s.protocol.replace("TLSv1_", "TLS 1."));
    row(ui, "Key exchange", &s.group);
    row(ui, "Classification", &s.classification);
    row(ui, "Server signature", &s.signature);
    row(ui, "Leaf format", &s.format);
    row(ui, "Leaf public key", &s.public_key);
    row(ui, "Certificate path", &format!("{:?}", s.trust));
    row(ui, "Hostname", &format!("{:?}", s.hostname));
    row(ui, "Client certificate", &s.client);
    row(ui, "Cipher", &s.cipher);
    row(ui, "ALPN", &s.alpn);
    row(
        ui,
        "Connection",
        if s.reused {
            "Reused · earlier handshake"
        } else {
            "New"
        },
    );
    if !s.duration.is_zero() {
        row(
            ui,
            "Handshake",
            &format!("{:.3} ms", s.duration.as_secs_f64() * 1000.),
        );
    }
    row(
        ui,
        "Resumption",
        match s.resumed {
            Some(true) => "Resumed",
            Some(false) => "Full handshake",
            None => "Unknown",
        },
    );
}
impl Inspector {
    pub fn local(&mut self, ui: &mut Ui) {
        if ui.button("Inspect public certificate…").clicked() {
            self.reading = Some(Job::blocking(ui.ctx(), || {
                let Some(path) = rfd::FileDialog::new()
                    .set_title("Inspect public PEM or DER")
                    .pick_file()
                else {
                    return Ok(vec![]);
                };
                certificate::load(&path)
            }));
        }
        if let Some(result) = done(&mut self.reading) {
            match result {
                Ok(v) if !v.is_empty() => {
                    self.offline = Some(v.into());
                    self.parsing = None;
                    self.parsed.clear();
                    self.message.clear()
                }
                Err(e) => self.message = e,
                _ => {}
            }
        }
        if let Some(chain) = self.offline.clone() {
            self.chain(ui, &chain, false)
        } else if !self.message.is_empty() {
            ui.label(&self.message);
        }
    }
    pub fn show(&mut self, ui: &mut Ui, history: Option<&Summary>) {
        ScrollArea::vertical().id_salt("tls-result").show(ui, |ui| {
            if let Some(s) = history {
                ui.weak("Historical handshake · public chain not stored");
                summary(ui, s);
                return;
            }
            let hops = self.trace.snapshots();
            if hops.len() > 1 {
                ui.horizontal_wrapped(|ui| {
                    for i in 0..hops.len() {
                        ui.selectable_value(&mut self.hop, i, format!("TLS hop {}", i + 1));
                    }
                });
            }
            if let Some(e) = hops.get(self.hop) {
                self.connection(ui, e)
            }
        });
    }
    fn connection(&mut self, ui: &mut Ui, e: &Evidence) {
        if let Some(f) = &e.failure {
            ui.collapsing("Failure details", |ui| {
                ui.label(f);
                row(ui, "Endpoint", &e.target);
            });
        }
        self.chain(ui, &e.chain, true);
        ui.label(heading("Connection"));
        summary(ui, &e.summary);
        ui.collapsing("Endpoint and trust", |ui| {
            row(ui, "Target", &e.target);
            row(ui, "Remote", &e.remote);
            row(ui, "SNI", &e.sni);
            row(ui, "HTTP", &e.http);
            row(ui, "Local trust", &e.local);
            ui.weak(
                "The exact local trust anchor is unavailable. Only peer certificates are listed.",
            );
        });
        let expanded =
            cfg!(feature = "review") && std::env::var("KITE_SCENE").as_deref() == Ok("hybrid-tls");
        CollapsingHeader::new("Client capabilities").default_open(expanded).show(ui,|ui|{
            ui.label("AWS-LC supports X25519MLKEM768, P-256 + ML-KEM-768 and P-384 + ML-KEM-1024. The list actually offered is unavailable.");
            ui.weak("The negotiated group describes this handshake only. Certificate and signature algorithms are independent.");
        });
    }
    fn chain(&mut self, ui: &mut Ui, chain: &[Der], peer: bool) {
        ui.separator();
        if chain.is_empty() {
            ui.weak("No public certificate available");
            return;
        }
        if let Some(Ok((key, d))) = done(&mut self.parsing) {
            self.parsed.insert(key, d);
        }
        if let Some(result) = done(&mut self.save) {
            self.message = result
                .err()
                .unwrap_or_else(|| "Export dialog closed".into())
        }
        ui.horizontal_wrapped(|ui| {
            let bytes = chain.iter().map(|d| d.len()).sum::<usize>();
            ui.label(heading(if peer {
                "Peer certificate chain"
            } else {
                "Local certificates · unverified"
            }));
            ui.weak(format!("{} bytes", bytes));
            if ui.button("Export chain…").clicked() {
                self.export(ui, chain, true);
            }
        });
        if !self.message.is_empty() {
            ui.label(&self.message);
        }
        for (i, der) in chain.iter().enumerate() {
            let key = (self.hop, i);
            let d = self.parsed.get(&key);
            let role = if !peer {
                "Certificate"
            } else if i == 0 {
                "Leaf"
            } else if d.is_some_and(|d| d.self_signed) {
                "Self-signed root candidate"
            } else {
                "Issuer / intermediate"
            };
            let label = d.map_or("Details", |d| d.format.label());
            let title = format!("{} · {role} · {label} · {} bytes", i + 1, der.len());
            #[cfg(feature = "review")]
            let expand = std::env::var("KITE_SCENE").as_deref() == Ok("detail-tls");
            #[cfg(not(feature = "review"))]
            let expand = false;
            CollapsingHeader::new(title)
                .id_salt(("certificate", key))
                .default_open(expand && i == 0)
                .show(ui, |ui| {
                    if !self.parsed.contains_key(&key) && self.parsing.is_none() {
                        let bytes = der.clone();
                        self.parsing = Some(Job::blocking(ui.ctx(), move || {
                            Ok((key, certificate::inspect(&bytes)))
                        }));
                    }
                    ui.horizontal_wrapped(|ui| {
                        if ui.button("Copy PEM").clicked() {
                            ui.ctx().copy_text(certificate::pem(der))
                        }
                        for (label, pem) in [("Save PEM…", true), ("Save DER…", false)] {
                            if ui.button(label).clicked() {
                                self.export(ui, std::slice::from_ref(der), pem);
                            }
                        }
                    });
                    if let Some(info) = self.parsed.get(&key) {
                        if let Some(w) = &info.warning {
                            ui.colored_label(ui.visuals().error_fg_color, w);
                        }
                        for (label, value) in &info.fields {
                            row(ui, label, value);
                        }
                    } else {
                        ui.weak("Reading details…");
                    }
                });
        }
    }
    fn export(&mut self, ui: &Ui, chain: &[Der], pem: bool) {
        let certs = chain.to_vec();
        self.save = Some(Job::blocking(ui.ctx(), move || {
            let Some(path) = rfd::FileDialog::new()
                .set_file_name(if pem { "public.pem" } else { "public.der" })
                .save_file()
            else {
                return Ok(());
            };
            let bytes = if pem {
                certs
                    .iter()
                    .map(|d| certificate::pem(d))
                    .collect::<String>()
                    .into_bytes()
            } else {
                certs[0].to_vec()
            };
            packetkite::catalog::write_settings(&path, &bytes)
                .map_err(|e| format!("Certificate export failed ({})", e.kind()))
        }));
    }
}
