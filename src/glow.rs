//! Eframe fallback. Deferred native viewports share the workspace and context.
use crate::{App, Command, Result, Session};
use egui::{Context, ViewportCommand, ViewportId};
use std::sync::{Arc, Mutex};

struct Shell {
    session: Session,
    root: App,
    hidden: bool,
    children: Vec<(ViewportId, Arc<Mutex<App>>)>,
    next: u64,
}
fn matches(window: &crate::desktop::Desktop, cmd: &Command) -> bool {
    match cmd {
        Command::New => false,
        Command::Directory(p) => window.directory.as_ref() == Some(p),
        _ => window.directory.is_none(),
    }
}
fn focus(ctx: &Context, id: ViewportId) {
    ctx.send_viewport_cmd_to(id, ViewportCommand::Minimized(false));
    ctx.send_viewport_cmd_to(id, ViewportCommand::Focus);
    ctx.request_repaint_of(id);
}
impl Shell {
    fn route(&mut self, ctx: &Context, cmd: Command) {
        if !self.hidden && matches(self.root.window(), &cmd) {
            if matches!(cmd, Command::File(_)) {
                self.root.window().open(cmd, ctx)
            }
            focus(ctx, ViewportId::ROOT);
            return;
        }
        for (id, child) in &self.children {
            if let Ok(mut child) = child.lock()
                && matches(child.window(), &cmd)
            {
                if matches!(cmd, Command::File(_)) {
                    child.window().open(cmd, ctx);
                }
                focus(ctx, *id);
                return;
            }
        }
        self.next += 1;
        let id = ViewportId::from_hash_of(("native", self.next));
        let app = self.session.app(ctx, cmd);
        self.children.push((id, Arc::new(Mutex::new(app))));
        ctx.request_repaint();
    }
}
impl eframe::App for Shell {
    fn raw_input_hook(&mut self, _: &Context, input: &mut egui::RawInput) {
        self.root.input(input)
    }
    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let mut launch = Vec::new();
        self.children.retain(|(_, c)| {
            let Ok(mut app) = c.lock() else { return false };
            if let Some(cmd) = app.window().launch.take() {
                launch.push(cmd)
            }
            !app.window().closed
        });
        if !self.hidden {
            self.root.draw(ui);
            if let Some(cmd) = self.root.window().launch.take() {
                launch.push(cmd)
            }
            if self.root.window().closed && !self.children.is_empty() {
                self.hidden = true;
                *self.root.window() = crate::desktop::Desktop::default();
                ctx.send_viewport_cmd(ViewportCommand::CancelClose);
                ctx.send_viewport_cmd(ViewportCommand::Visible(false));
            }
        }
        for cmd in launch {
            self.route(&ctx, cmd)
        }
        for ticket in self.session.commands() {
            self.route(&ctx, ticket.command.clone());
            ticket.finish(Ok(()));
        }
        if self.hidden && self.children.is_empty() {
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
        for (id, app) in &self.children {
            let app = app.clone();
            ctx.show_viewport_deferred(*id, self.session.viewport.clone(), move |ui, _| {
                if let Ok(mut child) = app.lock() {
                    child.draw(ui);
                    if child.window().closed || child.window().launch.is_some() {
                        ui.ctx().request_repaint_of(ViewportId::ROOT);
                    }
                }
            });
        }
    }
}
pub(super) fn run(mut session: Session, command: Command) -> Result<()> {
    eframe::run_native(
        "PacketKite",
        eframe::NativeOptions {
            viewport: session.viewport.clone(),
            ..Default::default()
        },
        Box::new(move |cc| {
            let ctx = cc.egui_ctx.clone();
            session.connect(move || ctx.request_repaint_of(ViewportId::ROOT));
            let root = session.app(&cc.egui_ctx, command);
            crate::acknowledge("ready");
            Ok(Box::new(Shell {
                session,
                root,
                children: Vec::new(),
                hidden: false,
                next: 0,
            }))
        }),
    )?;
    Ok(())
}
