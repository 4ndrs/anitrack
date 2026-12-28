//! Use one adapter per Slint window. No real desktop, accounts or network.
use super::*;
use slint::{
    Model, PhysicalSize,
    platform::{
        Platform, WindowAdapter,
        software_renderer::{MinimalSoftwareWindow, RepaintBufferType},
    },
};

struct Desktop;
impl Platform for Desktop {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, slint::PlatformError> {
        Ok(MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer))
    }
}

fn start() -> (AppWindow, Rc<Trial>) {
    slint::platform::set_platform(Box::new(Desktop)).unwrap();
    let (main, session) = crate::build(Session::demo(crate::fixtures::library()).unwrap()).unwrap();
    main.set_offscreen(true);
    let lab = attach(&main, session);
    main.show().unwrap();
    main.window().set_size(PhysicalSize::new(1280, 800));
    (main, lab)
}

#[test]
fn closing_siblings_and_cancelling_prompts_keeps_the_same_draft() {
    let (main, lab) = start();
    let app = main.global::<App>();
    app.invoke_open("catalog".into(), 0);
    app.invoke_open("editor".into(), 1);
    app.invoke_open("editor".into(), 1);
    assert_eq!(lab.children.borrow().len(), 2);
    assert!(app.get_panel().is_empty());
    let editor = lab.child(View::Editor).unwrap();
    let draft = editor.global::<App>();
    draft.set_draft_notes("A new note".into());
    app.invoke_step(1, 1);
    assert_eq!(lab.session.borrow().library.entry(1).unwrap().progress, 11);
    app.invoke_step(2, 1);
    app.invoke_open("details".into(), 2);
    assert_eq!(app.get_panel(), "details");
    assert_eq!(app.get_selected().progress, 5);
    app.invoke_close();
    assert!(draft.get_confirm().is_empty());
    let find = lab.child(View::Find).unwrap();
    find.window().dispatch_event(WindowEvent::CloseRequested);
    assert!(lab.child(View::Find).is_none());
    main.invoke_choose_layout(WindowLayout::Mixed);
    assert_eq!(main.get_prototype_layout(), WindowLayout::Windows);
    main.window().dispatch_event(WindowEvent::CloseRequested);
    assert_eq!(draft.get_confirm(), "discard");
    let prompt = lab.child(View::Prompt).unwrap();
    assert_eq!(
        prompt.global::<App>().get_confirm_accept(),
        "Discard and quit"
    );
    prompt.window().dispatch_event(WindowEvent::CloseRequested);
    assert!(main.window().is_visible());
    assert_eq!(draft.get_draft_notes(), "A new note");
    draft.invoke_remove();
    lab.child(View::Prompt)
        .unwrap()
        .global::<App>()
        .invoke_answer(false);
    assert!(draft.get_confirm().is_empty());
    app.invoke_open("details".into(), 1);
    draft.invoke_save();
    assert!(lab.child(View::Editor).is_none());
    assert_eq!(app.get_selected().notes, "A new note");
    app.invoke_close();
    app.invoke_open("editor".into(), 1);
    app.invoke_open("details".into(), 1);
    lab.child(View::Editor)
        .unwrap()
        .global::<App>()
        .invoke_remove();
    lab.child(View::Prompt)
        .unwrap()
        .global::<App>()
        .invoke_answer(true);
    assert!(lab.children.borrow().is_empty());
    assert!(lab.session.borrow().library.entry(1).is_none());
    assert!(app.get_panel().is_empty());
    assert_eq!(app.get_message(), "Entry removed");
    main.window().dispatch_event(WindowEvent::CloseRequested);
    assert!(!main.window().is_visible());
}

#[test]
fn find_and_the_library_share_membership_across_layouts() {
    let (main, lab) = start();
    let app = main.global::<App>();
    app.invoke_open("catalog".into(), 0);
    let find = lab.child(View::Find).unwrap();
    let search = find.global::<App>();
    search.set_catalog_query("Midnight Ferry".into());
    search.invoke_search_catalog();
    let id = search.get_catalog().row_data(0).unwrap().id;
    search.invoke_preview(id);
    assert!(!search.get_selected().local);
    search.invoke_add(id);
    assert!(search.get_selected().local);
    search.invoke_view(id);
    assert_eq!(app.get_query(), "The Midnight Ferry");
    assert_eq!(app.get_rows().row_count(), 1);
    main.invoke_choose_layout(WindowLayout::Mixed);
    app.invoke_open("catalog".into(), 0);
    let find = lab.child(View::Find).unwrap();
    assert_eq!(find.global::<App>().get_catalog_query(), "Midnight Ferry");
    app.invoke_open("editor".into(), 1);
    let search = find.global::<App>();
    assert!(search.get_library_covered());
    search.invoke_view(id);
    assert!(find.window().is_visible());
    assert_eq!(app.get_selected().id, 1);
    app.invoke_close();
    assert!(!search.get_library_covered());
    app.invoke_open("editor".into(), id);
    assert_eq!(app.get_panel(), "editor");
    app.invoke_remove();
    app.invoke_answer(true);
    assert!(!find.global::<App>().get_selected().local);
    main.invoke_choose_layout(WindowLayout::Panels);
    assert!(lab.children.borrow().is_empty());
    app.invoke_open("catalog".into(), 0);
    assert_eq!(app.get_panel(), "catalog");
    assert_eq!(app.get_catalog_query(), "Midnight Ferry");
    assert_eq!(app.get_selected().id, id);
    assert!(!app.get_selected().local);
    app.invoke_close();
    main.invoke_choose_layout(WindowLayout::Windows);
    app.invoke_open("account".into(), 0);
    assert_eq!(app.get_panel(), "account");
    assert!(lab.children.borrow().is_empty());
    main.window().dispatch_event(WindowEvent::CloseRequested);
    assert!(lab.children.borrow().is_empty());
    assert!(!main.window().is_visible());
}

fn render(window: &Window, name: &str, width: u32, height: u32) {
    window.set_size(PhysicalSize::new(width, height));
    window.dispatch_event(WindowEvent::WindowActiveChanged(true));
    slint::platform::update_timers_and_animations();
    let image = window.take_snapshot().unwrap();
    assert_eq!((image.width(), image.height()), (width, height));
    if let Some(dir) = std::env::var_os("ANITRACK_WINDOW_PREVIEWS") {
        image::save_buffer(
            std::path::Path::new(&dir).join(format!("{name}.png")),
            image.as_bytes(),
            width,
            height,
            image::ColorType::Rgba8,
        )
        .unwrap();
    }
}

fn click(window: &Window, x: f32, y: f32) {
    let position = slint::LogicalPosition::new(x, y);
    let button = slint::platform::PointerEventButton::Left;
    window.dispatch_event(WindowEvent::PointerMoved { position });
    window.dispatch_event(WindowEvent::PointerPressed { position, button });
    window.dispatch_event(WindowEvent::PointerReleased { position, button });
}

#[test]
fn the_window_controls_and_shortcuts_route_to_their_own_views() {
    let (main, lab) = start();
    render(main.window(), "library", 1280, 800);
    click(main.window(), 1160., 135.);
    let catalog = lab.child(View::Find).unwrap();
    let app = catalog.global::<App>();
    app.set_catalog_query("ferry".into());
    app.invoke_search_catalog();
    let id = app.get_catalog().row_data(0).unwrap().id;
    app.invoke_preview(id);
    render(catalog.window(), "find", 940, 710);
    click(main.window(), 75., 437.);
    let editor = lab.child(View::Editor).unwrap();
    render(editor.window(), "editor", 760, 650);
    editor.global::<App>().set_draft_notes("Draft".into());
    click(editor.window(), 730., 28.);
    let prompt = lab.child(View::Prompt).unwrap();
    render(prompt.window(), "discard", 460, 218);
    click(prompt.window(), 225., 174.);
    assert!(lab.child(View::Prompt).is_none());
    assert_eq!(editor.global::<App>().get_draft_notes(), "Draft");
    editor.global::<App>().invoke_remove();
    let prompt = lab.child(View::Prompt).unwrap();
    render(prompt.window(), "delete", 460, 218);
    prompt.window().dispatch_event(WindowEvent::KeyPressed {
        text: slint::platform::Key::Escape.into(),
    });
    assert!(lab.child(View::Prompt).is_none());
    editor.window().dispatch_event(WindowEvent::CloseRequested);
    lab.child(View::Prompt)
        .unwrap()
        .global::<App>()
        .invoke_answer(true);
    assert!(lab.child(View::Editor).is_none());
    assert!(catalog.window().is_visible());
    click(main.window(), 787., 767.);
    assert_eq!(main.get_prototype_layout(), WindowLayout::Mixed);
    assert!(lab.children.borrow().is_empty());
    main.window().dispatch_event(WindowEvent::CloseRequested);
}

#[test]
fn side_panels_stay_in_the_library_in_every_layout() {
    let (main, lab) = start();
    let app = main.global::<App>();
    for layout in [
        WindowLayout::Windows,
        WindowLayout::Mixed,
        WindowLayout::Panels,
    ] {
        main.invoke_choose_layout(layout);
        for (panel, id) in [("account", 0), ("details", 1)] {
            app.invoke_open(panel.into(), id);
            assert_eq!(app.get_panel(), panel);
            assert!(lab.children.borrow().is_empty());
            app.invoke_close();
        }
    }
    main.window().dispatch_event(WindowEvent::CloseRequested);
}
