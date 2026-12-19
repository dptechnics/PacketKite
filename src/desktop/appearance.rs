//! The egui context owns the preference for all viewports. Only explicit choices write to disk.
use super::{Job, style::colors};
use eframe::egui::*;
use std::{
    env,
    fs::{self, File},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};
use tokio::sync::oneshot;

const CHOICES: [(ThemePreference, &str); 3] = [
    (ThemePreference::System, "System"),
    (ThemePreference::Light, "Light"),
    (ThemePreference::Dark, "Dark"),
];

fn config_path() -> io::Result<PathBuf> {
    #[cfg(target_os = "windows")]
    let base = env::var_os("APPDATA").map(PathBuf::from);
    #[cfg(target_os = "macos")]
    let base = env::home_dir().map(|p| p.join("Library/Application Support"));
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let base = env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| env::home_dir().map(|p| p.join(".config")));
    let root = base
        .filter(|p| p.is_absolute())
        .ok_or_else(|| io::Error::other("No application configuration directory"))?;
    Ok(root.join("PacketKite").join("appearance"))
}

fn read(path: &Path) -> io::Result<ThemePreference> {
    let file = match File::open(path) {
        Ok(file) => file,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(ThemePreference::System),
        Err(e) => return Err(e),
    };
    let mut value = String::new();
    file.take(32).read_to_string(&mut value)?;
    CHOICES
        .iter()
        .find(|(_, label)| value.len() < 32 && value.trim() == *label)
        .map(|&(mode, _)| mode)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "Invalid appearance preference"))
}

fn write(path: &Path, label: &str) -> io::Result<()> {
    let dir = path
        .parent()
        .ok_or_else(|| io::Error::other("Missing settings directory"))?;
    fs::create_dir_all(dir)?;
    let mut temp = tempfile::NamedTempFile::new_in(dir)?;
    writeln!(temp, "{label}")?;
    temp.as_file().sync_all()?;
    temp.persist(path)?;
    Ok(())
}

#[derive(Default)]
pub(crate) struct Appearance {
    loading: Option<Job<io::Result<ThemePreference>>>,
    saving: Option<Job<io::Result<()>>>,
    report_startup: bool,
    revision: u64,
    last_write: Arc<Mutex<u64>>,
    pub(super) path: Option<PathBuf>,
}

fn apply(ctx: &Context, choice: ThemePreference) {
    // egui resolves System on each OS theme event and syncs each viewport's native decorations.
    ctx.set_theme(choice);
    let ids = ctx.input(|i| i.raw.viewports.keys().copied().collect::<Vec<_>>());
    for id in ids {
        ctx.request_repaint_of(id);
    }
}

impl Appearance {
    pub fn preload() -> oneshot::Receiver<io::Result<ThemePreference>> {
        let (tx, rx) = oneshot::channel();
        tokio::task::spawn_blocking(move || {
            let _ = tx.send(config_path().and_then(|path| read(&path)));
        });
        rx
    }
    pub fn attach(
        &mut self,
        ctx: &Context,
        mut rx: oneshot::Receiver<io::Result<ThemePreference>>,
    ) {
        self.report_startup = env::var_os("PACKETKITE_LOG_APPEARANCE").is_some();
        match rx.try_recv() {
            Ok(Ok(mode)) => apply(ctx, mode),
            Ok(Err(err)) => self.loading = Some(Job::spawn(ctx, async { Err(err) })),
            Err(_) => {
                self.loading = Some(Job::spawn(ctx, async {
                    rx.await.map_err(io::Error::other)?
                }))
            }
        }
    }
    pub fn poll(&mut self, ctx: &Context) -> Option<String> {
        if let Some(result) = self
            .loading
            .as_ref()
            .and_then(|job| job.result.try_recv().ok())
        {
            self.loading = None;
            match result {
                Ok(choice) => apply(ctx, choice),
                Err(e) => return Some(format!("Could not load appearance. Using System. {e}")),
            }
        }
        // Optional local diagnostics for OS theme integration. No request or path data.
        if self.report_startup && self.loading.is_none() {
            self.report_startup = false;
            let preference = ctx.options(|o| o.theme_preference);
            let effective = ctx.theme();
            let system = ctx.input(|i| i.raw.system_theme);
            tokio::task::spawn_blocking(move || {
                let _ = writeln!(
                    io::stderr(),
                    "appearance={preference:?} effective={effective:?} system={system:?}"
                );
            });
        }
        if let Some(result) = self
            .saving
            .as_ref()
            .and_then(|job| job.result.try_recv().ok())
        {
            self.saving = None;
            if let Err(e) = result {
                return Some(format!("Appearance changed but could not be saved. {e}"));
            }
        }
        None
    }
    fn choose(&mut self, ctx: &Context, mode: ThemePreference, label: &'static str) {
        self.loading = None;
        apply(ctx, mode);
        self.revision += 1;
        let revision = self.revision;
        let last = self.last_write.clone();
        let path = self.path.clone();
        // Submit before returning to the UI. Runtime shutdown drains blocking work even on immediate quit.
        let task = tokio::task::spawn_blocking(move || {
            let path = path.map_or_else(config_path, Ok)?;
            let mut completed = last
                .lock()
                .map_err(|_| io::Error::other("Appearance writer interrupted"))?;
            if revision > *completed {
                *completed = revision;
                write(&path, label)?;
            }
            Ok(())
        });
        self.saving = Some(Job::spawn(ctx, async {
            task.await.map_err(io::Error::other)?
        }));
    }

    pub fn button(&mut self, ui: &mut Ui) {
        let button = ui
            .add(
                Button::new("")
                    .min_size(vec2(30., 28.))
                    .frame_when_inactive(false),
            )
            .on_hover_text("Appearance");
        let p = ui.painter();
        let center = button.rect.center();
        let color = colors(ui).ink;
        p.circle_stroke(center, 7.5, Stroke::new(1.3, color));
        p.with_clip_rect(button.rect.with_max_x(center.x))
            .circle_filled(center, 7., color);
        Popup::menu(&button)
            .align(RectAlign::BOTTOM_END)
            .gap(4.)
            .width(132.)
            .show(|ui| self.menu(ui));
    }

    // Reuse this menu for View > Appearance when the full menu bar lands.
    fn menu(&mut self, ui: &mut Ui) {
        let selected = ui.ctx().options(|o| o.theme_preference);
        for (choice, label) in CHOICES {
            if ui.radio(selected == choice, label).clicked() {
                self.choose(ui.ctx(), choice, label);
                ui.close();
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn os_events_and_native_decorations_follow_preference() {
        let ctx = Context::default();
        for (choice, system, expected, native) in [
            (
                ThemePreference::System,
                Theme::Dark,
                Theme::Dark,
                SystemTheme::SystemDefault,
            ),
            (
                ThemePreference::Light,
                Theme::Dark,
                Theme::Light,
                SystemTheme::Light,
            ),
            (
                ThemePreference::Dark,
                Theme::Light,
                Theme::Dark,
                SystemTheme::Dark,
            ),
            (
                ThemePreference::System,
                Theme::Light,
                Theme::Light,
                SystemTheme::SystemDefault,
            ),
        ] {
            apply(&ctx, choice);
            let mut output = ctx.run_ui(
                RawInput {
                    system_theme: Some(system),
                    ..Default::default()
                },
                |ui| {
                    assert_eq!(ui.visuals().dark_mode, expected == Theme::Dark);
                },
            );
            output.textures_delta.clear();
            assert!(
                output.viewport_output[&ViewportId::ROOT]
                    .commands
                    .iter()
                    .any(|cmd| matches!(cmd,ViewportCommand::SetTheme(mode) if *mode==native))
            );
        }
        let mut output = ctx.run_ui(
            RawInput {
                system_theme: Some(Theme::Dark),
                ..Default::default()
            },
            |ui| assert!(ui.visuals().dark_mode),
        );
        output.textures_delta.clear();
    }
    #[test]
    fn missing_invalid_and_reloaded_settings() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("PacketKite/appearance");
        assert_eq!(read(&path).unwrap(), ThemePreference::System);
        assert!(!path.exists());
        for (mode, label) in CHOICES {
            write(&path, label).unwrap();
            assert_eq!(read(&path).unwrap(), mode);
        }
        fs::write(&path, "bogus").unwrap();
        assert!(read(&path).is_err());
    }
}
