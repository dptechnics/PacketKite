//! Synthetic input goes only through this isolated egui context.
use super::*;

fn key(key: Key, modifiers: Modifiers) -> Event {
    Event::Key {
        key,
        modifiers,
        physical_key: None,
        pressed: true,
        repeat: false,
    }
}
fn draw(ctx: &Context, app: &mut Desktop, events: Vec<Event>) -> FullOutput {
    let mut output = ctx.run_ui(
        RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1024., 700.))),
            events,
            focused: true,
            ..Default::default()
        },
        |ui| app.draw(ui),
    );
    output.textures_delta.clear();
    output
}
fn click(ctx: &Context, app: &mut Desktop, pos: Pos2) {
    for pressed in [true, false] {
        draw(
            ctx,
            app,
            vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                },
            ],
        );
    }
}
#[tokio::test]
async fn ime_commit_replaces_preedit_in_focused_url() {
    let ctx = Context::default();
    style::setup(&ctx);
    let mut app = Desktop::default();
    draw(&ctx, &mut app, vec![]);
    draw(
        &ctx,
        &mut app,
        vec![Event::Ime(ImeEvent::Preedit {
            text: "e".into(),
            active_range_chars: None,
        })],
    );
    draw(
        &ctx,
        &mut app,
        vec![Event::Ime(ImeEvent::Commit("é".into()))],
    );
    assert_eq!(app.draft.url, "é");
}

#[tokio::test]
async fn immediate_paste_copy_tab_and_blank_row() {
    let ctx = Context::default();
    style::setup(&ctx);
    let mut app = Desktop::default();
    draw(&ctx, &mut app, vec![]);
    let focus = ctx.memory(|m| m.focused()).unwrap();
    let url = format!("http://127.0.0.1/{}", "long".repeat(256));
    draw(&ctx, &mut app, vec![Event::Paste(url.clone())]);
    assert_eq!(app.draft.url, url);
    let out = draw(
        &ctx,
        &mut app,
        vec![key(Key::A, Modifiers::COMMAND), Event::Copy],
    );
    assert!(
        out.platform_output
            .commands
            .iter()
            .any(|cmd| matches!(cmd,OutputCommand::CopyText(t) if t==&url))
    );
    draw(&ctx, &mut app, vec![key(Key::Tab, Modifiers::NONE)]);
    draw(&ctx, &mut app, vec![]);
    assert_ne!(ctx.memory(|m| m.focused()), Some(focus));
    click(&ctx, &mut app, pos2(115., 214.));
    assert!(app.draft.headers.is_empty());
    draw(&ctx, &mut app, vec![Event::Text("X-Device".into())]);
    assert_eq!(app.draft.headers[0].key, "X-Device");
    click(&ctx, &mut app, pos2(620., 214.));
    let value = format!("  {}  ", "value".repeat(300));
    draw(&ctx, &mut app, vec![Event::Paste(value.clone())]);
    assert_eq!(app.draft.headers[0].value, value);
    assert_eq!(app.draft.headers.len(), 1);
}

#[tokio::test]
async fn shortcut_sends_and_escape_cancels_delayed_exchange() {
    let ctx = Context::default();
    style::setup(&ctx);
    let mut app = Desktop::default();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    app.draft.url = format!("http://{}/delay", listener.local_addr().unwrap());
    draw(&ctx, &mut app, vec![]);
    draw(&ctx, &mut app, vec![key(Key::Enter, Modifiers::COMMAND)]);
    assert!(app.active.is_some());
    let (_socket, _) = tokio::time::timeout(std::time::Duration::from_secs(2), listener.accept())
        .await
        .unwrap()
        .unwrap();
    draw(&ctx, &mut app, vec![key(Key::Escape, Modifiers::NONE)]);
    assert!(app.active.is_none());
    assert!(matches!(app.reply,Some(Err(ref msg)) if msg=="Cancelled"));
}
#[tokio::test]
async fn tree_selection_structured_url_and_keyboard_save() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("copy.json");
    std::fs::write(
        &path,
        include_bytes!("../../fixtures/postman/roundtrip.json"),
    )
    .unwrap();
    let ctx = Context::default();
    style::setup(&ctx);
    let mut app = Desktop {
        file: Some(Collection::new(Document::open(&path).unwrap())),
        ..Default::default()
    };
    draw(&ctx, &mut app, vec![]);
    draw(&ctx, &mut app, vec![]);
    click(&ctx, &mut app, pos2(123., 186.));
    assert_eq!(app.file.as_ref().unwrap().selected, Some(0));
    let original = app.file.as_ref().unwrap().edits[&0].url.clone();
    click(&ctx, &mut app, pos2(468., 97.));
    draw(&ctx, &mut app, vec![Event::Paste("must not change".into())]);
    assert_eq!(app.file.as_ref().unwrap().edits[&0].url, original);
    click(&ctx, &mut app, pos2(718., 220.));
    draw(
        &ctx,
        &mut app,
        vec![
            key(Key::A, Modifiers::COMMAND),
            Event::Paste("walter-02".into()),
        ],
    );
    assert!(app.file.as_ref().unwrap().pending());
    draw(&ctx, &mut app, vec![key(Key::S, Modifiers::COMMAND)]);
    tokio::time::timeout(std::time::Duration::from_secs(3), async {
        while app.file.as_ref().unwrap().saving() {
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
            draw(&ctx, &mut app, vec![]);
        }
    })
    .await
    .unwrap();
    assert_eq!(
        std::fs::read(path).unwrap(),
        include_bytes!("../../fixtures/postman/expected-after-edit.json")
    );
}
#[tokio::test]
async fn scrolling_exposes_later_header_rows() {
    let ctx = Context::default();
    style::setup(&ctx);
    let mut app = Desktop::default();
    app.draft.headers = vec![packetkite::request::Header::default(); 40];
    let pos = pos2(610., 214.);
    draw(&ctx, &mut app, vec![]);
    draw(&ctx, &mut app, vec![Event::PointerMoved(pos)]);
    draw(
        &ctx,
        &mut app,
        vec![Event::MouseWheel {
            unit: MouseWheelUnit::Point,
            delta: vec2(0., -320.),
            phase: TouchPhase::Move,
            source: MouseWheelSource::Unknown,
            modifiers: Modifiers::NONE,
        }],
    );
    for _ in 0..30 {
        draw(&ctx, &mut app, vec![]);
    }
    click(&ctx, &mut app, pos);
    draw(&ctx, &mut app, vec![Event::Text("visible".into())]);
    assert!(
        app.draft
            .headers
            .iter()
            .skip(3)
            .any(|h| h.value == "visible")
    );
}
#[tokio::test]
async fn appearance_menu_applies_and_persists_each_choice() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("PacketKite/appearance");
    let ctx = Context::default();
    style::setup(&ctx);
    let mut app = Desktop::default();
    app.appearance.path = Some(path.clone());
    draw(&ctx, &mut app, vec![]);
    assert_eq!(ctx.options(|o| o.theme_preference), ThemePreference::System);
    assert!(!path.exists());
    for (label, mode) in [
        ("Dark", ThemePreference::Dark),
        ("Light", ThemePreference::Light),
        ("System", ThemePreference::System),
    ] {
        click(&ctx, &mut app, pos2(915., 20.));
        draw(&ctx, &mut app, vec![]);
        let out = draw(&ctx, &mut app, vec![]);
        let point = out
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                Shape::Text(t) if t.galley.text() == label => Some(t.pos + t.galley.size() / 2.),
                _ => None,
            })
            .expect("Appearance entry");
        click(&ctx, &mut app, point);
        assert_eq!(ctx.options(|o| o.theme_preference), mode);
        tokio::time::timeout(std::time::Duration::from_secs(2), async {
            while std::fs::read_to_string(&path).unwrap_or_default().trim() != label {
                tokio::time::sleep(std::time::Duration::from_millis(5)).await;
                draw(&ctx, &mut app, vec![]);
            }
        })
        .await
        .unwrap();
        assert!(!Popup::is_any_open(&ctx));
    }
}
