//! One native surface per editor. Directory identity and focus are routed on the event loop.
use crate::{App, Command, Result, Session};
use egui::{Context, ViewportCommand, ViewportId};
use egui_software_backend::{BufferMutRef, ColorFieldOrder, EguiSoftwareRender};
use std::{collections::HashMap, num::NonZeroU32, sync::Arc, time::Instant};
use winit::{
    application::ApplicationHandler,
    event::WindowEvent,
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy},
    window::{Window, WindowId},
};

enum Wake {
    Paint(WindowId, Instant),
    Launch,
}
struct Host {
    session: Session,
    initial: Option<Command>,
    proxy: EventLoopProxy<Wake>,
    views: HashMap<WindowId, View>,
    error: Option<Box<dyn std::error::Error>>,
}
struct View {
    window: Arc<Window>,
    surface: softbuffer::Surface<Arc<Window>, Arc<Window>>,
    painter: EguiSoftwareRender,
    ctx: Context,
    state: egui_winit::State,
    app: App,
    deadline: Option<Instant>,
    next_frame: Instant,
    closing: bool,
}
impl Host {
    fn open(&mut self, active: &ActiveEventLoop, cmd: Command) -> Result<()> {
        let target = self
            .views
            .values_mut()
            .filter_map(|view| {
                let existing = match &cmd {
                    Command::Directory(p) => view.app.window().directory.as_ref() == Some(p),
                    Command::Global | Command::File(_) => view.app.window().directory.is_none(),
                    Command::New => false,
                };
                existing.then(|| (view.app.window().id, view))
            })
            .max_by_key(|(id, _)| *id);
        if let Some((_, view)) = target {
            if matches!(cmd, Command::File(_)) {
                view.app.window().open(cmd, &view.ctx);
            }
            view.window.set_minimized(false);
            view.window.focus_window();
            view.window.request_redraw();
            return Ok(());
        }

        let ctx = Context::default();
        let window = Arc::new(egui_winit::create_window(
            &ctx,
            active,
            &self.session.viewport,
        )?);
        let id = window.id();
        let proxy = self.proxy.clone();
        ctx.set_request_repaint_callback(move |r| {
            if let Some(at) = Instant::now().checked_add(r.delay) {
                let _ = proxy.send_event(Wake::Paint(id, at));
            }
        });
        let state = egui_winit::State::new(
            ctx.clone(),
            ViewportId::ROOT,
            window.as_ref(),
            Some(window.scale_factor() as f32),
            window.theme(),
            Some(2048),
        );
        let display = softbuffer::Context::new(window.clone())?;
        let surface = softbuffer::Surface::new(&display, window.clone())?;
        let app = self.session.app(&ctx, cmd);
        window.request_redraw();
        self.views.insert(
            id,
            View {
                window,
                surface,
                painter: EguiSoftwareRender::new(ColorFieldOrder::Bgra),
                ctx,
                state,
                app,
                deadline: None,
                next_frame: Instant::now(),
                closing: false,
            },
        );
        Ok(())
    }
}
impl View {
    fn frame(&mut self, active: &ActiveEventLoop) -> Result<bool> {
        let w = &self.window;
        let size = w.inner_size();
        let (Some(width), Some(height)) =
            (NonZeroU32::new(size.width), NonZeroU32::new(size.height))
        else {
            return Ok(false);
        };
        if size.width > 8192
            || size.height > 8192
            || u64::from(size.width) * u64::from(size.height) > 33_554_432
        {
            // Keep drafts alive if a virtual desktop exceeds the surface budget.
            let _ = w.request_inner_size(winit::dpi::PhysicalSize::new(1280, 800));
            return Ok(false);
        }
        // GDI blits have no vsync. Pace animation wakes, leaving native input immediate.
        self.next_frame = Instant::now() + std::time::Duration::from_micros(16_667);
        self.surface.resize(width, height)?;
        let mut buffer = self.surface.buffer_mut()?;
        #[cfg(feature = "review")]
        if self.ctx.cumulative_frame_nr() == 0 {
            crate::desktop::review::FIRST_BUFFER.store(
                buffer.as_ptr() as usize,
                std::sync::atomic::Ordering::Relaxed,
            );
        }
        let mut input = self.state.take_egui_input(w);
        let info = input.viewports.entry(ViewportId::ROOT).or_default();
        egui_winit::update_viewport_info(info, &self.ctx, w, self.ctx.cumulative_frame_nr() == 0);
        if self.closing {
            info.events.push(egui::ViewportEvent::Close);
        }
        self.app.input(&mut input);
        let mut out = self.ctx.run_ui(input, |ui| self.app.draw(ui));
        self.state
            .handle_platform_output_with_event_loop(w, active, out.platform_output);
        let mut actions = Vec::new();
        if let Some(root) = out.viewport_output.remove(&ViewportId::ROOT) {
            let mut cancel = false;
            for command in &root.commands {
                match command {
                    ViewportCommand::Close => self.closing = true,
                    ViewportCommand::CancelClose => cancel = true,
                    _ => {}
                }
            }
            self.closing &= !cancel;
            egui_winit::process_viewport_commands(
                &self.ctx,
                &mut Default::default(),
                root.commands,
                w,
                &mut actions,
            );
        }
        let mut jobs = self.ctx.tessellate(out.shapes, out.pixels_per_point);
        buffer.fill(0x00ffffff);
        let (x, y) = (size.width as usize, size.height as usize);
        self.painter.render(
            &mut BufferMutRef::new(bytemuck::cast_slice_mut(&mut buffer[..]), x, y),
            &mut jobs,
            &out.textures_delta,
            out.pixels_per_point,
        );
        out.textures_delta.clear();
        for action in actions {
            if let egui_winit::ActionRequested::Screenshot(cb) = action {
                let pixels = buffer
                    .iter()
                    .map(|p| egui::Color32::from_rgb((p >> 16) as u8, (p >> 8) as u8, *p as u8))
                    .collect();
                cb.complete(Arc::new(egui::ColorImage::new([x, y], pixels)));
            }
        }
        w.pre_present_notify();
        buffer.present()?;
        Ok(self.closing)
    }
}
impl ApplicationHandler<Wake> for Host {
    fn resumed(&mut self, active: &ActiveEventLoop) {
        if let Some(cmd) = self.initial.take() {
            match self.open(active, cmd) {
                Ok(()) => crate::acknowledge("ready"),
                Err(e) => {
                    self.error = Some(e);
                    active.exit();
                }
            }
        }
    }
    fn user_event(&mut self, active: &ActiveEventLoop, event: Wake) {
        match event {
            Wake::Launch => {
                for ticket in self.session.commands() {
                    let result = self
                        .open(active, ticket.command.clone())
                        .map_err(|e| e.to_string());
                    ticket.finish(result);
                }
            }
            Wake::Paint(id, at) => {
                if let Some(v) = self.views.get_mut(&id) {
                    v.deadline = Some(v.deadline.map_or(at, |old| old.min(at)));
                } else if let Some(v) = self.views.values().next() {
                    // A shared job may complete after the initiating window closed.
                    v.window.request_redraw();
                }
            }
        }
    }
    fn about_to_wait(&mut self, active: &ActiveEventLoop) {
        #[cfg(feature = "review")]
        if std::env::var("KITE_PROBE").as_deref() == Ok("multi") && !self.views.is_empty() {
            let count = match self.session.start.elapsed().as_secs() / 5 {
                0 => 1,
                1 => 2,
                2 => 3,
                3 => 5,
                _ => 1,
            };
            while self.views.len() < count {
                if let Err(e) = self.open(active, Command::New) {
                    self.error = Some(e);
                    active.exit();
                    return;
                }
            }
            if self.views.len() > count {
                let keep = self.views.keys().copied().next();
                self.views.retain(|id, _| Some(*id) == keep);
            }
            if let Some(view) = self.views.values().next() {
                view.ctx
                    .request_repaint_after(std::time::Duration::from_secs(1));
            }
        }
        let now = Instant::now();
        for v in self.views.values_mut() {
            v.deadline = v.deadline.map(|t| t.max(v.next_frame));
            if v.deadline.is_some_and(|t| t <= now) {
                v.deadline = None;
                v.window.request_redraw();
            }
        }
        active.set_control_flow(
            self.views
                .values()
                .filter_map(|v| v.deadline)
                .min()
                .map_or(ControlFlow::Wait, ControlFlow::WaitUntil),
        );
    }
    fn window_event(&mut self, active: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        let Some(v) = self.views.get_mut(&id) else {
            return;
        };
        if !matches!(event, WindowEvent::RedrawRequested)
            && v.state.on_window_event(&v.window, &event).repaint
        {
            v.window.request_redraw();
        }
        match event {
            WindowEvent::CloseRequested => v.closing = true,
            WindowEvent::RedrawRequested => match v.frame(active) {
                Ok(false) => {
                    if let Some(cmd) = v.app.window().launch.take()
                        && let Err(e) = self.open(active, cmd)
                        && let Some(v) = self.views.get_mut(&id)
                    {
                        v.app.window().message = Some(e.to_string());
                        v.window.request_redraw();
                    }
                }
                Ok(true) => {
                    self.views.remove(&id);
                    if self.views.is_empty() {
                        active.exit();
                    }
                }
                Err(e) => {
                    self.error = Some(e);
                    active.exit();
                }
            },
            _ => {}
        }
    }
}
pub(super) fn run(session: Session, command: Command) -> Result<()> {
    let events = EventLoop::<Wake>::with_user_event().build()?;
    let proxy = events.create_proxy();
    session.connect(move || {
        let _ = proxy.send_event(Wake::Launch);
    });
    let mut host = Host {
        session,
        initial: Some(command),
        proxy: events.create_proxy(),
        views: HashMap::new(),
        error: None,
    };
    events.run_app(&mut host)?;
    host.error.map_or(Ok(()), Err)
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Color32, Rect, pos2, vec2};

    #[test]
    fn clipped_translucent_mesh_blends_in_bgra_and_reuses_atlas() {
        let ctx = Context::default();
        let mut painter = EguiSoftwareRender::new(ColorFieldOrder::Bgra);
        for scale in [1., 1.25, 1.5, 2.] {
            ctx.set_pixels_per_point(scale);
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                let clip = Rect::from_min_size(pos2(8., 8.), vec2(16., 16.));
                let p = ui
                    .painter()
                    .with_clip_rect(clip)
                    .with_clip_rect(clip.shrink(2.));
                p.rect_filled(clip, 0., Color32::from_rgba_unmultiplied(255, 0, 0, 128));
            });
            let mut jobs = ctx.tessellate(out.shapes, out.pixels_per_point);
            let mut pixels = vec![[255u8; 4]; 64 * 64];
            painter.render(
                &mut BufferMutRef::new(&mut pixels, 64, 64),
                &mut jobs,
                &out.textures_delta,
                out.pixels_per_point,
            );
            out.textures_delta.clear();
            let at = |x: f32| pixels[(x * out.pixels_per_point) as usize * 65];
            assert_eq!(at(9.), [255; 4]);
            let [b, g, r, _] = at(16.);
            assert_eq!(r, 255);
            assert_eq!(b, g);
            assert!((126..=129).contains(&g));
        }
    }
}
