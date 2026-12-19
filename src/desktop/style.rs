//! Shared logical sizes and theme colors. Native scale is applied by egui.
use egui::*;
pub const PAD: i8 = 16;
pub const GAP: f32 = 8.;
pub const HEIGHT: f32 = 38.;
pub const SEND_KEY: &str = if cfg!(target_os = "macos") {
    "Cmd+Enter"
} else {
    "Ctrl+Enter"
};
pub const TEAL: Color32 = Color32::from_rgb(0, 119, 107);
#[derive(Clone, Copy)]
pub struct Palette {
    pub paper: Color32,
    pub chrome: Color32,
    pub table: Color32,
    pub line: Color32,
    pub border: Color32,
    pub ink: Color32,
    pub muted: Color32,
    pub accent: Color32,
    pub selected: Color32,
}
impl Palette {
    fn new(dark: bool) -> Self {
        let color = |light: u32, night: u32| {
            let v = if dark { night } else { light };
            Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
        };
        Self {
            paper: color(0xffffff, 0x191e25),
            chrome: color(0xf6f8fa, 0x202730),
            table: color(0xf3f6f9, 0x252e39),
            line: color(0xdce3ec, 0x36424e),
            border: color(0xbecbd9, 0x526372),
            ink: color(0x202c38, 0xe5edf5),
            muted: color(0x55647a, 0xb0bfce),
            accent: color(0x00766b, 0x60dbca),
            selected: color(0xd8efeb, 0x134943),
        }
    }
}
pub fn colors(ui: &Ui) -> Palette {
    Palette::new(ui.visuals().dark_mode)
}
pub fn setup(ctx: &Context) {
    ctx.all_styles_mut(|s| {
        let v = &mut s.visuals;
        let c = Palette::new(v.dark_mode);
        v.panel_fill = c.paper;
        v.error_fg_color = if v.dark_mode {
            Color32::from_rgb(255, 154, 144)
        } else {
            Color32::from_rgb(177, 48, 42)
        };
        v.warn_fg_color = if v.dark_mode {
            Color32::from_rgb(255, 191, 112)
        } else {
            Color32::from_rgb(150, 77, 0)
        };
        v.window_fill = c.paper;
        v.extreme_bg_color = c.paper;
        v.faint_bg_color = c.table;
        v.weak_text_color = Some(c.muted);
        v.selection.bg_fill = c.selected;
        v.selection.stroke = Stroke::new(1.5, c.accent);
        v.text_cursor.stroke = Stroke::new(1.5, c.accent);
        v.text_cursor.blink = false;
        v.hyperlink_color = c.accent;
        v.indent_has_left_vline = false;
        let w = &mut v.widgets;
        for style in [
            &mut w.noninteractive,
            &mut w.inactive,
            &mut w.hovered,
            &mut w.active,
            &mut w.open,
        ] {
            style.corner_radius = 5.into();
            style.expansion = 0.;
            style.fg_stroke = Stroke::new(1.2, c.ink);
            style.bg_stroke = Stroke::new(1., c.line);
            style.bg_fill = c.chrome;
            style.weak_bg_fill = c.chrome;
        }
        w.hovered.bg_stroke = Stroke::new(1., c.accent);
        w.hovered.weak_bg_fill = c.selected;
        w.active.weak_bg_fill = c.selected;
        s.spacing.item_spacing = vec2(GAP, 4.);
        s.spacing.button_padding = vec2(10., 5.);
        s.spacing.interact_size.y = 26.;
        s.spacing.indent = 16.;
        s.animation_time = 0.;
        for name in [TextStyle::Body, TextStyle::Button] {
            s.text_styles.insert(name, FontId::proportional(14.));
        }
        s.text_styles
            .insert(TextStyle::Monospace, FontId::monospace(14.));
    });
    let mut fonts = FontDefinitions::default();
    let bold = FontFamily::Name("heading".into());
    fonts.families.insert(
        bold.clone(),
        fonts.families[&FontFamily::Proportional].clone(),
    );
    ctx.set_fonts(fonts.clone());
    #[cfg(target_os = "windows")]
    {
        let ctx = ctx.clone();
        tokio::task::spawn_blocking(move || {
            static FONTS: std::sync::OnceLock<FontDefinitions> = std::sync::OnceLock::new();
            let fonts = FONTS.get_or_init(|| {
                let Some(root) = std::env::var_os("WINDIR") else {
                    return fonts;
                };
                let dir = std::path::PathBuf::from(root).join("Fonts");
                for (file, family) in [
                    ("segoeui.ttf", FontFamily::Proportional),
                    ("seguisb.ttf", bold),
                ] {
                    if let Ok(bytes) = std::fs::read(dir.join(file)) {
                        fonts
                            .font_data
                            .insert(file.into(), FontData::from_owned(bytes).into());
                        fonts
                            .families
                            .entry(family)
                            .or_default()
                            .insert(0, file.into());
                    }
                }
                fonts
            });
            ctx.set_fonts(fonts.clone());
            ctx.request_repaint();
        });
    }
}
pub fn heading(text: impl Into<String>) -> RichText {
    RichText::new(text)
        .font(FontId::new(14., FontFamily::Name("heading".into())))
        .strong()
}
pub fn frame(fill: Color32, x: i8, y: i8) -> egui::Frame {
    egui::Frame::NONE
        .fill(fill)
        .inner_margin(Margin::symmetric(x, y))
}
pub fn plane(p: &Painter, center: Pos2, size: f32, color: Color32) {
    let pt = |x: f32, y: f32| center + size * vec2(x - 0.5, y - 0.5);
    let tip = pt(1., 0.1);
    let stroke = Stroke::new((size / 16.).max(1.2), color);
    p.add(Shape::line(
        vec![
            pt(0., 0.14),
            tip,
            pt(0.38, 0.92),
            pt(0.34, 0.46),
            pt(0., 0.14),
        ],
        stroke,
    ));
    p.line_segment([pt(0.34, 0.46), tip], stroke);
}
pub fn folder(p: &Painter, center: Pos2, color: Color32) {
    let a = center - vec2(7., 5.);
    p.add(Shape::line(
        [
            (0., 0.),
            (5., 0.),
            (7., 2.),
            (14., 2.),
            (14., 10.),
            (0., 10.),
            (0., 0.),
        ]
        .map(|(x, y)| a + vec2(x, y))
        .to_vec(),
        Stroke::new(1.2, color),
    ));
}
pub fn rule(ui: &Ui, rect: Rect) {
    ui.painter().hline(
        rect.x_range(),
        rect.bottom(),
        Stroke::new(1., colors(ui).line),
    );
}
pub fn warning(ui: &mut Ui, text: &str) -> Response {
    let color = ui.visuals().error_fg_color;
    let (r, _) = ui.allocate_exact_size(vec2(14., 16.), Sense::hover());
    let p = ui.painter();
    p.circle_stroke(r.center(), 6., Stroke::new(1.3, color));
    p.text(
        r.center(),
        Align2::CENTER_CENTER,
        "!",
        FontId::proportional(12.),
        color,
    );
    ui.colored_label(color, text)
}
/// Small two-tone kite for the native window and task switcher.
pub fn icon() -> IconData {
    let tip = pos2(61., 3.);
    let wing = Rect::from_two_pos(pos2(2., 2.), pos2(62., 62.));
    let mut rgba = Vec::with_capacity(64 * 64 * 4);
    for y in 0..64 {
        for x in 0..64 {
            let point = pos2(x as f32, y as f32);
            let inside = |a: Pos2, b: Pos2| {
                let edge = |u: Pos2, v: Pos2| (v - u).rot90().dot(point - u);
                let sides = [edge(a, b), edge(b, tip), edge(tip, a)];
                sides.iter().all(|d| *d >= 0.) || sides.iter().all(|d| *d <= 0.)
            };
            let pixel = if !wing.contains(point) {
                [0, 0, 0, 0]
            } else if inside(pos2(3., 22.), pos2(26., 32.)) {
                [0, 186, 164, 255]
            } else if inside(pos2(30., 36.), pos2(42., 60.)) {
                [0, 118, 107, 255]
            } else if (x + y - 60_i32).abs() < 2 && x > 4 && x < 23 {
                [0, 154, 137, 255]
            } else {
                [0, 0, 0, 0]
            };
            rgba.extend(pixel);
        }
    }
    IconData {
        rgba,
        width: 64,
        height: 64,
    }
}
