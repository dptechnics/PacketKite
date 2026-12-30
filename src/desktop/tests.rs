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
pub(super) fn draw(ctx: &Context, app: &mut Desktop, events: Vec<Event>) -> FullOutput {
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
    assert_eq!(app.tabs[0].draft.url, "é");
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
    assert_eq!(app.tabs[0].draft.url, url);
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
    click(&ctx, &mut app, pos2(380., 250.));
    assert!(app.tabs[0].draft.headers.is_empty());
    draw(&ctx, &mut app, vec![Event::Text("X-Device".into())]);
    assert_eq!(app.tabs[0].draft.headers[0].key, "X-Device");
    click(&ctx, &mut app, pos2(780., 250.));
    let value = format!("  {}  ", "value".repeat(300));
    draw(&ctx, &mut app, vec![Event::Paste(value.clone())]);
    assert_eq!(app.tabs[0].draft.headers[0].value, value);
    assert_eq!(app.tabs[0].draft.headers.len(), 1);
}

#[tokio::test]
async fn shortcut_sends_and_escape_cancels_delayed_exchange() {
    let ctx = Context::default();
    style::setup(&ctx);
    let mut app = Desktop::default();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    app.tabs[0].draft.url = format!("http://{}/delay", listener.local_addr().unwrap());
    draw(&ctx, &mut app, vec![]);
    draw(&ctx, &mut app, vec![key(Key::Enter, Modifiers::COMMAND)]);
    assert!(app.tabs[0].active.is_some());
    let (_socket, _) = tokio::time::timeout(std::time::Duration::from_secs(2), listener.accept())
        .await
        .unwrap()
        .unwrap();
    app.hidden = true;
    app.session.layout.side = true;
    draw(&ctx, &mut app, vec![key(Key::P, Modifiers::COMMAND)]);
    assert!(!app.hidden && app.organize.searching);
    draw(&ctx, &mut app, vec![key(Key::Escape, Modifiers::NONE)]);
    assert!(!app.organize.searching && app.tabs[0].active.is_some());
    draw(&ctx, &mut app, vec![key(Key::Escape, Modifiers::NONE)]);
    assert!(app.tabs[0].active.is_none());
    assert!(matches!(app.tabs[0].reply,Some(Err(ref msg)) if msg=="Cancelled"));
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
    let mut app = Desktop::default();
    let path = path.canonicalize().unwrap();
    {
        let mut store = app.shared.lock().unwrap();
        store.global.push(catalog::inspect(&path).unwrap());
        store.docs.insert(
            path.clone(),
            Collection::new(Document::open(&path).unwrap()),
        );
        app.expanded.insert(path.clone());
    }
    draw(&ctx, &mut app, vec![]);
    draw(&ctx, &mut app, vec![]);
    click(&ctx, &mut app, pos2(145., 189.));
    assert_eq!(app.tabs[app.current].key, Some((path.clone(), 0)));
    let original = app.shared.lock().unwrap().docs[&path].edits[&0].url.clone();
    click(&ctx, &mut app, pos2(468., 135.));
    draw(
        &ctx,
        &mut app,
        vec![
            key(Key::A, Modifiers::COMMAND),
            Event::Paste("http://127.0.0.1/changed".into()),
        ],
    );
    assert_eq!(
        app.shared.lock().unwrap().docs[&path].edits[&0].url,
        "http://127.0.0.1/changed"
    );
    draw(
        &ctx,
        &mut app,
        vec![
            key(Key::A, Modifiers::COMMAND),
            Event::Paste(original.clone()),
        ],
    );
    assert_eq!(
        app.shared.lock().unwrap().docs[&path].edits[&0].url,
        original
    );
    click(&ctx, &mut app, pos2(718., 250.));
    draw(
        &ctx,
        &mut app,
        vec![
            key(Key::A, Modifiers::COMMAND),
            Event::Paste("walter-02".into()),
        ],
    );
    assert!(app.shared.lock().unwrap().docs[&path].dirty());
    draw(&ctx, &mut app, vec![key(Key::S, Modifiers::COMMAND)]);
    tokio::time::timeout(std::time::Duration::from_secs(3), async {
        while app.shared.lock().unwrap().docs[&path].saving() {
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
    app.tabs[0].draft.headers = vec![packetkite::request::Header::default(); 40];
    let pos = pos2(780., 250.);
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
        app.tabs[0]
            .draft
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
    app.shared.lock().unwrap().appearance.path = Some(path.clone());
    draw(&ctx, &mut app, vec![]);
    assert_eq!(ctx.options(|o| o.theme_preference), ThemePreference::System);
    assert!(!path.exists());
    let second = Context::default();
    let mut other = Desktop::new(app.shared.clone());
    for (label, mode) in [
        ("Dark", ThemePreference::Dark),
        ("Light", ThemePreference::Light),
        ("System", ThemePreference::System),
    ] {
        click(&ctx, &mut app, pos2(992., 20.));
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
        draw(&second, &mut other, vec![]);
        assert_eq!(second.options(|o| o.theme_preference), mode);
        tokio::time::timeout(std::time::Duration::from_secs(5), async {
            while std::fs::read_to_string(&path).unwrap_or_default().trim() != label {
                assert!(
                    app.message.is_none(),
                    "appearance write failed: {:?}",
                    app.message
                );
                tokio::time::sleep(std::time::Duration::from_millis(5)).await;
                draw(&ctx, &mut app, vec![]);
            }
        })
        .await
        .unwrap();
        assert!(!Popup::is_any_open(&ctx));
    }
}

fn shown(out: &FullOutput, text: &str) -> Option<Pos2> {
    out.shapes.iter().find_map(|s| match &s.shape {
        Shape::Text(t) if t.galley.text().contains(text) => Some(t.pos + t.galley.size() / 2.),
        _ => None,
    })
}
pub(super) fn choose(ctx: &Context, app: &mut Desktop, label: &str) {
    for _ in 0..3 {
        draw(ctx, app, vec![]);
    }
    let out = draw(ctx, app, vec![]);
    let point = out
        .shapes
        .iter()
        .rev()
        .find_map(|s| match &s.shape {
            Shape::Text(t) if t.galley.text() == label => Some(t.pos + t.galley.size() / 2.),
            _ => None,
        })
        .expect("confirmation button");
    click(ctx, app, point);
}
fn pair(dir: &Path) -> (PathBuf, Context, Desktop, Context, Desktop) {
    let path = dir.join("devices.json");
    std::fs::write(
        &path,
        include_bytes!("../../fixtures/postman/roundtrip.json"),
    )
    .unwrap();
    let path = path.canonicalize().unwrap();
    let shared = Shared::default();
    let (a, b) = (Context::default(), Context::default());
    style::setup(&a);
    style::setup(&b);
    let mut left = Desktop::new(shared.clone());
    let mut right = Desktop::new(shared.clone());
    let mut s = shared.lock().unwrap();
    s.add(catalog::inspect(&path).unwrap(), &a);
    s.docs.insert(
        path.clone(),
        Collection::new(Document::open(&path).unwrap()),
    );
    left.select(&path, 0, &mut s, &a);
    right.select(&path, 0, &mut s, &b);
    right.select(&path, 1, &mut s, &b);
    s.docs
        .get_mut(&path)
        .unwrap()
        .edits
        .get_mut(&0)
        .unwrap()
        .headers[0]
        .value = "shared".into();
    (path, a, left, b, right)
}
#[tokio::test]
async fn last_clean_view_releases_document_while_global_reference_survives() {
    let dir = tempfile::tempdir().unwrap();
    let (path, a, mut left, b, mut right) = pair(dir.path());
    let shared = left.shared.clone();
    let mut idle = Desktop::new(shared.clone());
    let ctx = Context::default();
    style::setup(&ctx);
    draw(&ctx, &mut idle, vec![]);
    let weak = {
        let mut store = shared.lock().unwrap();
        let collection = store.docs.get_mut(&path).unwrap();
        collection.edits.get_mut(&0).unwrap().headers[0].value = "walter-01".into();
        assert!(!collection.dirty());
        std::sync::Arc::downgrade(&collection.doc)
    };
    draw(&a, &mut left, vec![]);
    draw(&b, &mut right, vec![]);
    drop(left);
    assert!(weak.upgrade().is_some());
    drop(right);
    for _ in 0..100 {
        draw(&ctx, &mut idle, vec![]);
        if weak.upgrade().is_none() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    let store = shared.lock().unwrap();
    assert_eq!(store.views.len(), 1);
    assert_eq!(store.global[0].path, path);
    assert!(store.docs.is_empty());
    assert!(weak.upgrade().is_none());
}

async fn finish_write(ctx: &Context, app: &mut Desktop, path: &Path) {
    tokio::time::timeout(std::time::Duration::from_secs(3), async {
        loop {
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
            draw(ctx, app, vec![]);
            if !app.shared.lock().unwrap().docs[path].saving() {
                break;
            }
        }
    })
    .await
    .unwrap()
}
#[tokio::test]
async fn clean_close_cancel_then_save_every_request_across_windows() {
    let dir = tempfile::tempdir().unwrap();
    let (path, a, mut left, b, mut right) = pair(dir.path());
    let shared = left.shared.clone();
    {
        let mut s = shared.lock().unwrap();
        right.request_close(2, &mut s, &b);
        assert!(right.prompt.is_none());
        right.select(&path, 1, &mut s, &b);
        s.docs
            .get_mut(&path)
            .unwrap()
            .edits
            .get_mut(&1)
            .unwrap()
            .url
            .push_str("/changed");
        left.request_close(1, &mut s, &a);
    }
    draw(&a, &mut left, vec![]);
    let out = draw(&a, &mut left, vec![]);
    assert!(shown(&out, "another window").is_some());
    assert!(shown(&out, "1 other request").is_some());
    draw(&a, &mut left, vec![key(Key::Escape, Modifiers::NONE)]);
    assert!(left.prompt.is_none());
    assert_eq!(shared.lock().unwrap().docs[&path].count(), 2);
    draw(&a, &mut left, vec![key(Key::W, Modifiers::COMMAND)]);
    choose(&a, &mut left, "Save Collection");
    finish_write(&a, &mut left, &path).await;
    assert_eq!(left.tabs.len(), 1);
    assert_eq!(right.tabs.len(), 3);
    let doc = Document::open(&path).unwrap();
    assert_eq!(doc.entries[0].draft.headers[0].value, "shared");
    assert!(doc.entries[1].draft.url.ends_with("/changed"));
    assert!(!shared.lock().unwrap().docs[&path].dirty());
    drop(right);
    assert!(shared.lock().unwrap().docs.is_empty());
}
#[tokio::test]
async fn native_close_veto_and_discard_affect_only_selected_request() {
    let dir = tempfile::tempdir().unwrap();
    let (path, a, mut left, _b, right) = pair(dir.path());
    let shared = left.shared.clone();
    shared
        .lock()
        .unwrap()
        .docs
        .get_mut(&path)
        .unwrap()
        .edits
        .get_mut(&1)
        .unwrap()
        .url
        .push_str("/changed");
    draw(&a, &mut left, vec![]);
    let mut input = RawInput::default();
    input
        .viewports
        .entry(ViewportId::ROOT)
        .or_default()
        .events
        .push(ViewportEvent::Close);
    let mut out = a.run_ui(input, |ui| left.draw(ui));
    out.textures_delta.clear();
    assert!(
        out.viewport_output[&ViewportId::ROOT]
            .commands
            .iter()
            .any(|c| matches!(c, ViewportCommand::CancelClose))
    );
    assert!(left.prompt.is_some() && !left.closed);
    choose(&a, &mut left, "Discard Request Changes");
    draw(&a, &mut left, vec![]);
    assert!(left.closed);
    let s = shared.lock().unwrap();
    assert!(!s.docs[&path].changed(0) && s.docs[&path].changed(1));
    assert_eq!(right.tabs.len(), 3);
    assert_eq!(
        std::fs::read(path).unwrap(),
        include_bytes!("../../fixtures/postman/roundtrip.json")
    );
}
#[tokio::test]
async fn conflict_keeps_tab_and_shows_warning_in_both_editors() {
    let dir = tempfile::tempdir().unwrap();
    let (path, a, mut left, b, mut right) = pair(dir.path());
    std::fs::write(&path, "external").unwrap();
    left.hidden = true;
    left.shared
        .clone()
        .lock()
        .unwrap()
        .docs
        .get_mut(&path)
        .unwrap()
        .generation += 1;
    draw(&a, &mut left, vec![key(Key::W, Modifiers::COMMAND)]);
    choose(&a, &mut left, "Save Collection");
    finish_write(&a, &mut left, &path).await;
    assert_eq!(left.tabs.len(), 2);
    assert!(left.prompt.is_none());
    for (ctx, app) in [(&a, &mut left), (&b, &mut right)] {
        let out = draw(ctx, app, vec![]);
        assert!(shown(&out, "Not saved").is_some());
        assert!(app.tabs[1].active.is_none());
    }
    assert_eq!(std::fs::read(&path).unwrap(), b"external");
}
#[tokio::test]
async fn temporary_directory_promotes_only_selected_references_and_relocates() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = Context::default();
    let mut app = Desktop::default();
    for file in ["one.json", "two.json", "three.json"] {
        std::fs::write(
            dir.path().join(file),
            include_bytes!("../../fixtures/postman/roundtrip.json"),
        )
        .unwrap();
    }
    app.open(Command::Directory(dir.path().to_owned()), &ctx);
    tokio::time::timeout(std::time::Duration::from_secs(2), async {
        while app.scan.is_some() {
            app.poll(&ctx);
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    let shared = app.shared.clone();
    let [one, two, three]: [Reference; 3] = app.local.clone().try_into().unwrap();
    drop(app);
    let fresh = Desktop::new(shared.clone());
    assert!(fresh.local.is_empty() && fresh.directory.is_none());
    let mut s = shared.lock().unwrap();
    assert!(s.global.is_empty());
    for item in [&one, &two, &one] {
        s.add(item.clone(), &ctx);
    }
    s.reorder(&two.path, &one.path, &ctx);
    assert_eq!(s.global, [two.clone(), one.clone()]);
    s.replace(&two.path, one.clone(), &ctx);
    assert_eq!(s.global[0], two);
    s.replace(&two.path, three.clone(), &ctx);
    assert_eq!(s.global, [three, one]);
}

#[tokio::test]
async fn dispatched_data_is_frozen_and_replies_are_private() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::time::{Duration, timeout};
    let dir = tempfile::tempdir().unwrap();
    let (path, a, mut left, b, mut right) = pair(dir.path());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let input = include_str!("../../fixtures/postman/roundtrip.json")
        .replace("18080", &listener.local_addr().unwrap().port().to_string());
    std::fs::write(&path, input).unwrap();
    let shared = left.shared.clone();
    {
        let mut s = shared.lock().unwrap();
        let file = s.docs.get_mut(&path).unwrap();
        *file = Collection::new(Document::open(&path).unwrap());
        file.select(0);
        file.select(1);
        file.edits.get_mut(&0).unwrap().headers[0].value = "sent".into();
        left.tabs[1].dispatch(&a, Some((file, 0)));
        right.select(&path, 0, &mut s, &b);
        s.docs
            .get_mut(&path)
            .unwrap()
            .edits
            .get_mut(&0)
            .unwrap()
            .headers[0]
            .value = "newer".into();
    }
    right.tabs[1].reply = Some(Err("earlier".into()));
    timeout(Duration::from_secs(3), async {
        let (mut socket, _) = listener.accept().await.unwrap();
        let mut request = Vec::new();
        while !request.ends_with(b"\r\n\r\n") {
            request.push(socket.read_u8().await.unwrap());
        }
        assert!(
            String::from_utf8(request)
                .unwrap()
                .to_lowercase()
                .contains("x-device: sent")
        );
        socket
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n")
            .await
            .unwrap();
        while left.tabs[1].active.is_some() {
            left.poll(&a);
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    finish_write(&b, &mut right, &path).await;
    assert_eq!(
        left.tabs[1]
            .reply
            .as_ref()
            .unwrap()
            .as_ref()
            .unwrap()
            .status,
        200
    );
    assert!(matches!(&right.tabs[1].reply,Some(Err(e)) if e=="earlier"));
    let s = shared.lock().unwrap();
    assert_eq!(s.docs[&path].edits[&0].headers[0].value, "newer");
    assert_eq!(s.docs[&path].doc.entries[0].draft.headers[0].value, "sent");
    assert!(s.docs[&path].dirty());
}

#[tokio::test]
async fn read_only_failure_retry_and_newer_edits_on_close() {
    let dir = tempfile::tempdir().unwrap();
    let (path, a, mut left, b, mut right) = pair(dir.path());
    let original = std::fs::metadata(&path).unwrap().permissions();
    let mut locked = original.clone();
    locked.set_readonly(true);
    std::fs::set_permissions(&path, locked).unwrap();
    let shared = left.shared.clone();
    draw(&a, &mut left, vec![key(Key::W, Modifiers::COMMAND)]);
    choose(&a, &mut left, "Save Collection");
    finish_write(&a, &mut left, &path).await;
    std::fs::set_permissions(&path, original).unwrap();
    assert_eq!(left.tabs.len(), 2);
    assert!(shown(&draw(&b, &mut right, vec![]), "Not saved").is_some());
    choose(&b, &mut right, "Retry save");
    finish_write(&b, &mut right, &path).await;
    assert!(shared.lock().unwrap().docs[&path].failure.is_none());
    assert_eq!(
        Document::open(&path).unwrap().entries[0].draft.headers[0].value,
        "shared"
    );
    assert!(left.tabs[1].active.is_none() && right.tabs[2].active.is_none());
    shared
        .lock()
        .unwrap()
        .docs
        .get_mut(&path)
        .unwrap()
        .edits
        .get_mut(&0)
        .unwrap()
        .headers[0]
        .value = "save-me".into();
    left.request_close(1, &mut shared.lock().unwrap(), &a);
    choose(&a, &mut left, "Save Collection");
    shared
        .lock()
        .unwrap()
        .docs
        .get_mut(&path)
        .unwrap()
        .edits
        .get_mut(&0)
        .unwrap()
        .headers[0]
        .value = "later".into();
    finish_write(&a, &mut left, &path).await;
    assert_eq!(left.tabs.len(), 2);
    assert!(shared.lock().unwrap().docs[&path].dirty());
    assert_eq!(
        Document::open(&path).unwrap().entries[0].draft.headers[0].value,
        "save-me"
    );
}

use super::{
    operations::{Target, Work},
    organize::Dialog,
};
use packetkite::document::structure::{Change, Disk};

async fn settle(ctx: &Context, app: &mut Desktop) {
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        loop {
            draw(ctx, app, vec![]);
            if !app.shared.lock().unwrap().working() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(4)).await;
        }
    })
    .await
    .unwrap()
}
#[tokio::test]
async fn first_save_preserves_tab_response_and_sends_only_on_command() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let dir = tempfile::tempdir().unwrap();
    let (path, a, mut left, _b, _right) = pair(dir.path());
    let other = dir.path().join("other.json");
    std::fs::copy(&path, &other).unwrap();
    let other = other.canonicalize().unwrap();
    let shared = left.shared.clone();
    {
        let mut s = shared.lock().unwrap();
        s.add(catalog::inspect(&other).unwrap(), &a);
        s.docs.insert(
            other.clone(),
            Collection::new(Document::open(&other).unwrap()),
        );
    }
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/temp", listener.local_addr().unwrap());
    draw(&a, &mut left, vec![key(Key::N, Modifiers::COMMAND)]);
    let i = left.current;
    let id = left.tabs[i].id;
    left.tabs[i].draft.url = url.clone();
    choose(&a, &mut left, "Keep log");
    for n in 0..3 {
        if n == 2 {
            draw(&a, &mut left, vec![key(Key::S, Modifiers::COMMAND)]);
            assert!(matches!(left.organize.dialog, Some(Dialog::Save { .. })));
            draw(&a, &mut left, vec![key(Key::Escape, Modifiers::NONE)]);
            assert!(left.organize.dialog.is_none());
            assert_eq!(left.tabs[i].draft.url, url);
            assert!(left.tabs[i].reply.is_some());
            left.first_save(i, false, &shared.lock().unwrap());
            if let Some(Dialog::Save {
                dest, name, parent, ..
            }) = &mut left.organize.dialog
            {
                *dest = 1;
                *name = "Status".into();
                *parent = vec![0, 0];
            }
            draw(&a, &mut left, vec![]);
            tokio::time::timeout(std::time::Duration::from_secs(3), async {
                while !shared.lock().unwrap().docs.contains_key(&other) {
                    tokio::time::sleep(std::time::Duration::from_millis(5)).await;
                    draw(&a, &mut left, vec![]);
                }
            })
            .await
            .unwrap();
            choose(&a, &mut left, "Save Request");
            settle(&a, &mut left).await;
            assert_eq!(left.tabs[i].id, id);
            {
                let s = shared.lock().unwrap();
                assert_eq!(
                    left.tabs[i].key,
                    Some((other.clone(), 2)),
                    "modal={} error={:?} docs={:?}",
                    left.organize.modal(),
                    s.error,
                    s.docs.keys()
                );
            }
            assert!(left.tabs[i].reply.is_some());
            assert!(left.tabs[i].active.is_none());
            shared
                .lock()
                .unwrap()
                .docs
                .get_mut(&other)
                .unwrap()
                .edits
                .get_mut(&2)
                .unwrap()
                .url
                .push_str("/changed");
        }
        draw(&a, &mut left, vec![key(Key::Enter, Modifiers::COMMAND)]);
        tokio::time::timeout(std::time::Duration::from_secs(3), async {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut buf = [0; 512];
            let size = socket.read(&mut buf).await.unwrap();
            assert!(String::from_utf8_lossy(&buf[..size]).contains(if n == 2 {
                "/temp/changed"
            } else {
                "/temp "
            }));
            socket
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n")
                .await
                .unwrap();
            while left.tabs[i].active.is_some() {
                left.poll(&a);
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap();
    }
    finish_write(&a, &mut left, &other).await;
    let archive: serde_json::Value = serde_json::from_str(&left.logbook.test_archive()).unwrap();
    assert_eq!(archive["log"]["entries"].as_array().unwrap().len(), 3);
    assert!(
        archive["log"]["entries"][2]["request"]["url"]
            .as_str()
            .unwrap()
            .ends_with("/temp/changed")
    );
    assert!(
        !std::fs::read_to_string(&other)
            .unwrap()
            .to_lowercase()
            .contains("logbook")
    );
    assert_eq!(Document::open(&other).unwrap().entries.len(), 3);
    assert_eq!(
        std::fs::read(path).unwrap(),
        include_bytes!("../../fixtures/postman/roundtrip.json")
    );
    assert!(
        tokio::time::timeout(std::time::Duration::from_millis(50), listener.accept())
            .await
            .is_err()
    );
}
#[tokio::test]
async fn shared_delete_counts_cancel_and_commit() {
    let dir = tempfile::tempdir().unwrap();
    let (path, a, mut left, b, mut right) = pair(dir.path());
    let shared = left.shared.clone();
    right.tabs[1].active = Some(Job::spawn(&b, std::future::pending()));
    draw(&b, &mut right, vec![]);
    let mut op = Dialog::Delete(path.clone(), vec![0], String::new());
    left.organize.dialog = Some(op);
    draw(&a, &mut left, vec![]);
    let (text, _) = organize::impact(&shared.lock().unwrap(), &path, &[0]).unwrap();
    assert!(
        text.contains("3 tabs")
            && text.contains("2 windows")
            && text.contains("1 request will be lost")
    );
    draw(&a, &mut left, vec![key(Key::Escape, Modifiers::NONE)]);
    assert_eq!(left.tabs.len(), 2);
    assert!(shared.lock().unwrap().docs[&path].dirty());
    op = Dialog::Delete(path.clone(), vec![0], String::new());
    left.organize.dialog = Some(op);
    choose(&a, &mut left, "Delete Folder");
    settle(&a, &mut left).await;
    tokio::task::yield_now().await;
    assert!(right.tabs[1].active.as_ref().unwrap().task.is_finished());
    draw(&b, &mut right, vec![]);
    assert_eq!((left.tabs.len(), right.tabs.len()), (1, 1));
    assert!(Document::open(&path).unwrap().entries.is_empty());
}
#[tokio::test]
async fn duplicate_name_move_preserves_tab_and_reply_identity() {
    let dir = tempfile::tempdir().unwrap();
    let (path, a, mut left, b, mut right) = pair(dir.path());
    let shared = left.shared.clone();
    let other = Draft {
        url: "http://127.0.0.1:18080/distinct".into(),
        ..Draft::default()
    };
    let dest = packetkite::document::structure::create(
        &dir.path().join("target.json"),
        Some(("List devices", &other)),
        None,
    )
    .unwrap();
    let target = dest.path.clone();
    {
        let mut s = shared.lock().unwrap();
        s.docs.insert(target.clone(), Collection::new(dest));
        right.select(&target, 0, &mut s, &b);
    }
    left.tabs[1].reply = Some(Err("first window".into()));
    right.tabs[1].reply = Some(Err("second window".into()));
    right.tabs[3].reply = Some(Err("original destination".into()));
    draw(&a, &mut left, vec![]);
    draw(&b, &mut right, vec![]);
    assert!(shared.lock().unwrap().submit(
        &a,
        Work::Edit(
            path.clone(),
            Some(target.clone()),
            Change::Transfer {
                from: vec![0, 0, 0],
                parent: vec![],
                at: 0,
                copy: false
            }
        ),
        Target::default()
    ));
    settle(&a, &mut left).await;
    draw(&b, &mut right, vec![]);
    for (tab, index, reply) in [
        (&left.tabs[1], 0, "first window"),
        (&right.tabs[1], 0, "second window"),
        (&right.tabs[3], 1, "original destination"),
    ] {
        assert_eq!(tab.key, Some((target.clone(), index)));
        assert!(matches!(&tab.reply,Some(Err(message)) if message==reply));
    }
    assert_eq!(right.tabs[2].key, Some((path, 0)));
    let saved = Document::open(&target).unwrap();
    assert_eq!(saved.entries.len(), 2);
    assert_eq!(saved.entries[0].name, saved.entries[1].name);
    assert_eq!(saved.entries[0].draft.headers[0].value, "shared");
    assert_eq!(saved.entries[1].draft, other);
}
#[tokio::test]
async fn scheduled_edits_survive_transfer_and_queued_saves() {
    let dir = tempfile::tempdir().unwrap();
    let (path, a, mut left, b, mut right) = pair(dir.path());
    let shared = left.shared.clone();
    let dest = dir.path().join("target.json");
    let new = packetkite::document::structure::create(&dest, None, None).unwrap();
    let dest = new.path.clone();
    {
        let mut s = shared.lock().unwrap();
        s.docs.insert(dest.clone(), Collection::new(new));
        s.docs.get_mut(&path).unwrap().save(&a);
        let work = Work::Edit(
            path.clone(),
            Some(dest.clone()),
            Change::Transfer {
                from: vec![0, 0, 0],
                parent: vec![],
                at: 0,
                copy: false,
            },
        );
        assert!(s.submit(&a, work, Target::default()));
        let f = s.docs.get_mut(&path).unwrap();
        f.edits.get_mut(&1).unwrap().url.push_str("/newer");
        f.save(&b);
    }
    settle(&a, &mut left).await;
    draw(&b, &mut right, vec![]);
    finish_write(&b, &mut right, &path).await;
    assert_eq!(left.tabs[1].key, Some((dest.clone(), 0)));
    assert_eq!(right.tabs[1].key, left.tabs[1].key);
    assert_eq!(right.tabs[2].key, Some((path.clone(), 0)));
    assert!(
        Document::open(&path).unwrap().entries[0]
            .draft
            .url
            .ends_with("/newer")
    );
    assert_eq!(
        Document::open(&dest).unwrap().entries[0].draft.headers[0].value,
        "shared"
    );
}
#[tokio::test]
async fn clean_reload_retains_view_and_conflict_protects_new_edits() {
    let dir = tempfile::tempdir().unwrap();
    let (path, a, mut left, b, mut right) = pair(dir.path());
    let shared = left.shared.clone();
    left.tabs[1].reply = Some(Err("prior response".into()));
    shared
        .lock()
        .unwrap()
        .docs
        .get_mut(&path)
        .unwrap()
        .discard(0);
    let source = std::fs::read_to_string(&path).unwrap();
    for name in ["revision two", "revision three"] {
        std::fs::write(&path, source.replace("PacketKite loopback", name)).unwrap();
        shared.lock().unwrap().rescan();
        tokio::time::timeout(std::time::Duration::from_secs(3), async {
            loop {
                draw(&a, &mut left, vec![]);
                draw(&b, &mut right, vec![]);
                let ready = {
                    let s = shared.lock().unwrap();
                    let f = &s.docs[&path];
                    f.doc.name == name || matches!(f.disk, Some(Disk::Changed(_)))
                };
                if ready {
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_millis(4)).await;
            }
        })
        .await
        .unwrap();
        assert!(left.tabs[1].reply.is_some());
        let mut s = shared.lock().unwrap();
        assert_eq!(s.docs[&path].doc.name, "revision two");
        s.docs
            .get_mut(&path)
            .unwrap()
            .edits
            .get_mut(&0)
            .unwrap()
            .headers[0]
            .value = "local".into();
    }
    shared.lock().unwrap().reload(&a, &path);
    draw(&a, &mut left, vec![]);
    assert_eq!(
        shared.lock().unwrap().docs[&path].doc.name,
        "revision three"
    );
}
#[test]
fn shortest_unique_hints_and_same_directory_filenames() {
    let entry = |p: &str| Reference {
        path: p.into(),
        name: "API".into(),
        missing: false,
        openapi: false,
    };
    let a = entry("Blue/docs/api.json");
    let b = entry("Walter/docs/api.json");
    assert_eq!(
        organize::hint(&[a.clone(), b], &a),
        Path::new("Blue").join("docs").display().to_string()
    );
    assert_eq!(
        organize::hint(&[a.clone(), entry("Blue/docs/other.json")], &a),
        "api.json"
    );
    assert_eq!(organize::hint(std::slice::from_ref(&a), &a), "");
}

#[tokio::test]
async fn read_only_delete_retains_jobs_and_removal_preserves_local_membership() {
    let dir = tempfile::tempdir().unwrap();
    let (path, a, mut left, b, mut right) = pair(dir.path());
    let shared = left.shared.clone();
    let entry = catalog::inspect(&path).unwrap();
    left.local.push(entry.clone());
    left.tabs[1].active = Some(Job::spawn(&a, std::future::pending()));
    draw(&a, &mut left, vec![]);
    let (impact, _) = organize::impact(&shared.lock().unwrap(), &path, &[0]).unwrap();
    assert!(impact.contains("1 running request"));
    let perms = std::fs::metadata(&path).unwrap().permissions();
    let mut locked = perms.clone();
    locked.set_readonly(true);
    std::fs::set_permissions(&path, locked).unwrap();
    left.organize.dialog = Some(Dialog::Delete(path.clone(), vec![0], String::new()));
    choose(&a, &mut left, "Delete Folder");
    settle(&a, &mut left).await;
    std::fs::set_permissions(&path, perms).unwrap();
    draw(&b, &mut right, vec![]);
    assert_eq!((left.tabs.len(), right.tabs.len()), (2, 3));
    assert!(left.tabs[1].active.is_some());
    {
        let mut s = shared.lock().unwrap();
        assert!(s.error.take().unwrap().contains("Deletion rolled back"));
        assert!(s.ops.retry.is_none() && s.docs[&path].dirty());
    }
    left.organize.dialog = Some(Dialog::Remove(entry.clone()));
    draw(&a, &mut left, vec![key(Key::Escape, Modifiers::NONE)]);
    assert_eq!(shared.lock().unwrap().global.len(), 1);
    left.organize.dialog = Some(Dialog::Remove(entry.clone()));
    choose(&a, &mut left, "Remove from Global");
    assert_eq!(left.local, [entry]);
    assert!(left.tabs[1].active.is_some());
    assert!(shared.lock().unwrap().global.is_empty());
    assert_eq!(
        std::fs::read(&path).unwrap(),
        include_bytes!("../../fixtures/postman/roundtrip.json")
    );
    shared.lock().unwrap().docs.get_mut(&path).unwrap().save(&a);
    finish_write(&a, &mut left, &path).await;
    let saved = Document::open(&path).unwrap();
    assert_eq!(saved.entries.len(), 2);
    assert_eq!(saved.entries[0].draft.headers[0].value, "shared");
}
#[tokio::test]
async fn new_collection_first_save_and_close_without_replaying() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("Device lab.v2.json");
    let mut app = Desktop::default();
    let ctx = Context::default();
    style::setup(&ctx);
    let shared = app.shared.clone();
    app.tabs[0].draft.url = "http://127.0.0.1:18080/status".into();
    let id = app.tabs[0].id;
    draw(&ctx, &mut app, vec![]);
    let create = Work::Create(
        p.clone(),
        Some(("Health".into(), app.tabs[0].draft.clone())),
        None,
    );
    shared.lock().unwrap().submit(
        &ctx,
        create,
        Target {
            window: app.id,
            tab: Some(id),
            ..Default::default()
        },
    );
    settle(&ctx, &mut app).await;
    assert_eq!(app.tabs[0].id, id);
    assert_eq!(app.tabs[0].key, Some((p.canonicalize().unwrap(), 0)));
    assert!(app.tabs[0].active.is_none());
    assert_eq!(shared.lock().unwrap().global[0].name, "Device lab.v2");
    assert_eq!(Document::open(&p).unwrap().entries.len(), 1);
}

#[tokio::test]
async fn inline_creation_cancel_root_and_nested() {
    let dir = tempfile::tempdir().unwrap();
    let (path, a, mut left, _b, _right) = pair(dir.path());
    left.expanded.insert(path.clone());
    let shared = left.shared.clone();
    left.bind(&a, &mut shared.lock().unwrap());
    draw(&a, &mut left, vec![]);
    left.organize.start(path.clone(), vec![], false);
    draw(&a, &mut left, vec![]);
    draw(&a, &mut left, vec![key(Key::Escape, Modifiers::NONE)]);
    assert!(left.organize.edit.is_none());
    assert_eq!(
        std::fs::read(&path).unwrap(),
        include_bytes!("../../fixtures/postman/roundtrip.json")
    );
    for (parent, name) in [(vec![], "Root health"), (vec![0, 0], "Device health")] {
        left.organize.start(path.clone(), parent, false);
        draw(&a, &mut left, vec![]);
        draw(
            &a,
            &mut left,
            vec![key(Key::A, Modifiers::COMMAND), Event::Paste(name.into())],
        );
        draw(&a, &mut left, vec![key(Key::Enter, Modifiers::NONE)]);
        settle(&a, &mut left).await;
        assert!(
            left.tabs[left.current].trail.ends_with(name),
            "{}",
            left.tabs[left.current].trail
        );
        assert!(left.tabs[left.current].active.is_none());
    }
    let doc = Document::open(&path).unwrap();
    assert_eq!(doc.entries[2].name, "Device health");
    assert_eq!(doc.entries[3].name, "Root health");
    assert_eq!(doc.entries[0].draft.headers[0].value, "shared");
}
#[tokio::test]
async fn temporary_close_cancel_and_failed_first_save_preserve_draft() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = Context::default();
    style::setup(&ctx);
    let mut app = Desktop::default();
    app.tabs[0].draft.url = "http://127.0.0.1:18080/status".into();
    app.tabs[0].reply = Some(Err("prior response".into()));
    let before = app.tabs[0].draft.clone();
    draw(&ctx, &mut app, vec![]);
    draw(&ctx, &mut app, vec![key(Key::W, Modifiers::COMMAND)]);
    choose(&ctx, &mut app, "Save Request");
    assert!(app.organize.modal());
    draw(&ctx, &mut app, vec![key(Key::Escape, Modifiers::NONE)]);
    let p = dir.path().join("missing/collection.json");
    app.shared.lock().unwrap().submit(
        &ctx,
        Work::Create(p.clone(), Some(("Health".into(), before.clone())), None),
        Target {
            window: app.id,
            tab: Some(app.tabs[0].id),
            close: true,
            quit: false,
        },
    );
    settle(&ctx, &mut app).await;
    assert!(!p.exists() && !p.parent().unwrap().exists());
    assert_eq!(app.tabs[0].draft, before);
    assert!(app.tabs[0].reply.is_some() && app.tabs[0].key.is_none());
    assert!(app.shared.lock().unwrap().global.is_empty());
}

#[tokio::test]
async fn explicit_discard_is_absent_after_quit_and_restart() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = Context::default();
    style::setup(&ctx);
    let mut app = Desktop::default();
    app.session.root = Some(dir.path().into());
    app.session.main = true;
    app.tabs[0].draft.url = "http://127.0.0.1/discard".into();
    app.tabs.push(Tab::temporary());
    app.tabs[1].draft.url = "http://127.0.0.1/keep".into();
    draw(&ctx, &mut app, vec![]);
    draw(&ctx, &mut app, vec![key(Key::W, Modifiers::COMMAND)]);
    choose(&ctx, &mut app, "Discard Request");
    app.quit = true;
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        while !app.closed {
            draw(&ctx, &mut app, vec![]);
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();
    let mut restart = Desktop::default();
    restart.restore(session::read(dir.path()).unwrap());
    assert_eq!(restart.tabs.len(), 1);
    assert!(restart.tabs[0].draft.url.ends_with("/keep"));
}

#[tokio::test]
async fn shared_access_uses_own_jar_while_save_fails_and_cancel_still_works() {
    use packetkite::document::profile::{Auth, Variable};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let dir = tempfile::tempdir().unwrap();
    let (path, a, mut left, b, mut right) = pair(dir.path());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let shared = left.shared.clone();
    draw(&a, &mut left, vec![]);
    draw(&b, &mut right, vec![]);
    {
        let mut store = shared.lock().unwrap();
        let f = store.docs.get_mut(&path).unwrap();
        let mut p = f.doc.profile.clone();
        p.variables.push(Variable {
            name: "host".into(),
            value: listener.local_addr().unwrap().to_string(),
            ..Default::default()
        });
        f.edits.profile = Some(Box::new(p));
        let d = f.edits.get_mut(&0).unwrap();
        d.url = "http://{{host}}/login".into();
        d.parse_url();
        d.auth = Some(Box::new(Auth {
            kind: "bearer".into(),
            secret: "fixture-125".into(),
            ..Default::default()
        }));
        std::fs::write(&path, "external").unwrap();
        left.tabs[1].dispatch(&a, Some((f, 0)));
    }
    let receive = || async {
        let (mut socket, _) =
            tokio::time::timeout(std::time::Duration::from_secs(3), listener.accept())
                .await
                .unwrap()
                .unwrap();
        let mut bytes = vec![];
        while !bytes.ends_with(b"\r\n\r\n") {
            bytes.push(socket.read_u8().await.unwrap())
        }
        (socket, String::from_utf8(bytes).unwrap())
    };
    let (mut socket, text) = receive().await;
    assert!(text.contains("authorization: Bearer fixture-125"));
    socket.write_all(b"HTTP/1.1 200 OK\r\nSet-Cookie: fixture=shared-725; Path=/\r\nContent-Length: 0\r\n\r\n").await.unwrap();
    tokio::time::timeout(std::time::Duration::from_secs(3), async {
        loop {
            draw(&a, &mut left, vec![]);
            if left.tabs[1].reply.is_some() && shared.lock().unwrap().docs[&path].failure.is_some()
            {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(5)).await
        }
    })
    .await
    .unwrap();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "external");
    right.current = 1;
    {
        let mut s = shared.lock().unwrap();
        let f = s.docs.get_mut(&path).unwrap();
        assert!(f.profile_dirty());
        right.tabs[1].dispatch(&b, Some((f, 0)));
    }
    let (_socket, text) = receive().await;
    assert!(text.contains("fixture=shared-725") && text.contains("Bearer fixture-125"));
    draw(&b, &mut right, vec![key(Key::Escape, Modifiers::NONE)]);
    assert!(right.tabs[1].active.is_none());
    assert!(matches!(&right.tabs[1].reply,Some(Err(e)) if e=="Cancelled"));
}

#[test]
fn release_unused_jars_without_losing_session_state() {
    let mut store = Store::default();
    for i in 0..1000 {
        store.jars.entry(PathBuf::from(i.to_string())).or_default();
    }
    store.jars[Path::new("0")].lock().unwrap().disabled = true;
    store.jars[Path::new("1")]
        .lock()
        .unwrap()
        .receive(&url::Url::parse("https://localhost/").unwrap(), "a=one");
    let held = store.jars[Path::new("2")].clone();
    store.collect();
    assert_eq!(store.jars.len(), 3);
    drop(held);
    store.collect();
    assert_eq!(store.jars.len(), 2);
}

#[tokio::test]
async fn response_views_keep_cookie_values_private_and_do_not_resend() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let ctx = Context::default();
    style::setup(&ctx);
    let mut app = Desktop::default();
    app.tabs[0].draft.url = format!("http://{}/", listener.local_addr().unwrap());
    draw(&ctx, &mut app, vec![]);
    draw(&ctx, &mut app, vec![key(Key::Enter, Modifiers::COMMAND)]);
    let (mut client, _) =
        tokio::time::timeout(std::time::Duration::from_secs(3), listener.accept())
            .await
            .unwrap()
            .unwrap();
    let mut req = [0; 1024];
    assert!(client.read(&mut req).await.unwrap() > 0);
    client.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nSet-Cookie: demo_session=never-show-this; HttpOnly; Secure\r\nSet-Cookie: language=private-value\r\nConnection: close\r\n\r\nok").await.unwrap();
    tokio::time::timeout(std::time::Duration::from_secs(3), async {
        while app.tabs[0].reply.is_none() {
            draw(&ctx, &mut app, vec![]);
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();
    let reply = app.tabs[0]
        .reply
        .as_ref()
        .unwrap()
        .as_ref()
        .unwrap()
        .clone();
    let details = reply.details.as_ref().unwrap();
    assert!(details.headers_after <= reply.elapsed);
    assert_eq!(details.cookie_count, 2);
    assert!(details.cookies[0].secure && details.cookies[0].http_only);
    assert!(!reply.headers.contains("never-show-this"));
    assert!(
        !serde_json::to_string(&reply.previous())
            .unwrap()
            .contains("demo_session")
    );
    for (name, expected) in [
        ("Cookies", "demo_session"),
        ("Timing", "Time to final headers"),
        ("Headers", "[redacted]"),
    ] {
        choose(&ctx, &mut app, name);
        let frame = draw(&ctx, &mut app, vec![]);
        assert!(shown(&frame, expected).is_some(), "{name}");
        assert!(shown(&frame, "never-show-this").is_none());
        assert!(shown(&frame, "private-value").is_none());
        assert!(app.tabs[0].active.is_none());
        assert!(std::sync::Arc::ptr_eq(
            app.tabs[0].reply.as_ref().unwrap().as_ref().unwrap(),
            &reply
        ));
    }
}

#[tokio::test]
async fn url_shortcut_and_settings_are_local_edits() {
    let ctx = Context::default();
    style::setup(&ctx);
    let mut app = Desktop::default();
    app.tabs[0].draft.url = "http://127.0.0.1/old".into();
    draw(&ctx, &mut app, vec![]);
    choose(&ctx, &mut app, "Settings");
    choose(&ctx, &mut app, "Follow redirects");
    assert!(app.tabs[0].draft.redirects);
    choose(&ctx, &mut app, "Side by side");
    let side = draw(&ctx, &mut app, vec![]);
    assert!(shown(&side, "TLS security").is_some());
    assert!(app.session.layout.side);
    choose(&ctx, &mut app, "Stacked");
    assert!(shown(&draw(&ctx, &mut app, vec![]), "TLS security").is_some());
    draw(&ctx, &mut app, vec![key(Key::L, Modifiers::COMMAND)]);
    draw(
        &ctx,
        &mut app,
        vec![Event::Paste("http://127.0.0.1/new?a=b".into())],
    );
    assert_eq!(app.tabs[0].draft.url, "http://127.0.0.1/new?a=b");
    assert_eq!(app.tabs[0].draft.params.len(), 1);
    assert!(app.tabs[0].active.is_none());
}

#[tokio::test]
async fn scale_transitions_keep_request_controls_visible() {
    let ctx = Context::default();
    style::setup(&ctx);
    let mut app = Desktop::default();
    choose(&ctx, &mut app, "Settings");
    for size in [vec2(1280., 800.), vec2(820., 520.)] {
        let screen = Rect::from_min_size(Pos2::ZERO, size);
        for scale in [1., 1.25, 1.5, 2., 1.] {
            let frame = |app: &mut Desktop| {
                let mut input = RawInput {
                    screen_rect: Some(screen),
                    focused: true,
                    ..Default::default()
                };
                input
                    .viewports
                    .get_mut(&ViewportId::ROOT)
                    .unwrap()
                    .native_pixels_per_point = Some(scale);
                let mut out = ctx.run_ui(input, |ui| app.draw(ui));
                out.textures_delta.clear();
                out
            };
            frame(&mut app);
            let out = frame(&mut app);
            assert_eq!(out.pixels_per_point, scale);
            let settings = if size.x < 900. {
                "Settings  ▼"
            } else {
                "Settings"
            };
            for label in ["GET", "Send", settings] {
                assert!(out.shapes.iter().any(|s| matches!(&s.shape, Shape::Text(t)
                    if t.galley.text().trim() == label && screen.intersect(s.clip_rect).contains_rect(Rect::from_min_size(t.pos,t.galley.size())))),
                    "{label} clipped at {size:?} scale {scale}");
            }
        }
    }
}
