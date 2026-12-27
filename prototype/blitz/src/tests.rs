use super::*;
use blitz_dom::Document;
use blitz_traits::events::UiEvent;
use dioxus::native::DioxusDocument;

fn document() -> DioxusDocument {
    let mut doc = DioxusDocument::new(VirtualDom::new(App), Default::default());
    let mut viewport = doc.get_viewport();
    viewport.window_size = (1280, 800);
    doc.set_viewport(viewport);
    doc.initial_build();
    doc.resolve(0.);
    doc
}

fn node<'a>(doc: &'a DioxusDocument, selector: &str) -> &'a blitz_dom::Node {
    doc.get_node(
        doc.query_selector(selector)
            .unwrap()
            .unwrap_or_else(|| panic!("missing {selector}")),
    )
    .unwrap()
}

fn click(doc: &mut DioxusDocument, selector: &str) {
    let target = node(doc, selector);
    let event = target.synthetic_click_event_data(Default::default());
    doc.handle_ui_event(UiEvent::MouseMove(event.clone()));
    doc.resolve(0.1);
    doc.handle_ui_event(UiEvent::MouseDown(event.clone()));
    doc.handle_ui_event(UiEvent::MouseUp(event));
    doc.poll(None);
    doc.resolve(0.2);
}

#[test]
fn native_layout_and_completed_episode() {
    let mut doc = document();
    assert_eq!(node(&doc, ".header").final_layout.size.height, 72.);
    let poster = node(&doc, ".poster").final_layout.size;
    assert!((poster.width - 174.).abs() <= 1.);
    assert!((poster.height - 249.).abs() <= 1.);
    assert_eq!(node(&doc, ".poster img").final_layout.size, poster);
    click(&mut doc, ".episode-controls button:last-child");
    assert!(
        node(&doc, ".tab.active")
            .text_content()
            .contains("Completed")
    );
    assert_eq!(doc.query_selector_all(".card").unwrap().len(), 1);
    assert_eq!(node(&doc, ".card h2").text_content(), "Skyline Post");
    click(&mut doc, ".clear-search");
    assert_eq!(doc.query_selector_all(".card").unwrap().len(), 7);
}

#[test]
fn native_overlays() {
    let mut doc = document();
    for (open, pane, close) in [
        (".pencil", ".entry-editor", ".editor-close"),
        (".card-details", ".details-pane", ".window-close"),
        (".header .subtle", ".account-pane", ".window-close"),
        (".find-anime", ".catalog", ".editor-close"),
    ] {
        click(&mut doc, open);
        assert!(node(&doc, pane).final_layout.size.width > 0.);
        click(&mut doc, close);
        assert!(doc.query_selector(".details").unwrap().is_none());
    }
}

fn type_text(doc: &mut DioxusDocument, text: &str) {
    use blitz_traits::events::{BlitzKeyEvent, KeyState};
    for c in text.chars() {
        let key = BlitzKeyEvent {
            key: Key::Character(c.to_string()),
            code: Code::Unidentified,
            modifiers: Default::default(),
            location: Default::default(),
            is_auto_repeating: false,
            is_composing: false,
            state: KeyState::Pressed,
            text: Some(c.to_string().into()),
        };
        doc.handle_ui_event(UiEvent::KeyDown(key));
        doc.poll(None);
        doc.resolve(0.3);
    }
}

#[test]
fn native_search_editor_and_catalog() {
    let mut doc = document();
    click(&mut doc, "#search");
    type_text(&mut doc, "SKY");
    assert_eq!(doc.query_selector_all(".card").unwrap().len(), 1);
    click(&mut doc, ".pencil");
    click(&mut doc, ".editor-notes textarea");
    type_text(&mut doc, "note");
    click(&mut doc, ".status-trigger");
    click(&mut doc, ".editor-body .tab:nth-child(3)");
    click(&mut doc, ".editor-actions .primary");
    assert!(node(&doc, ".tab.active").text_content().contains("On hold"));
    click(&mut doc, ".card-details");
    assert_eq!(node(&doc, ".details-text").text_content(), "note");
    click(&mut doc, ".window-close");
    click(&mut doc, ".find-anime");
    click(&mut doc, ".catalog-add .primary");
    assert_eq!(node(&doc, ".card h2").text_content(), "The Midnight Ferry");
}

#[test]
fn invalid_dates_are_atomic_and_future_start_suppresses_automatic_finish() {
    let mut list = Library::demo();
    let mut draft = model::Draft::new(&list.entries[0]);
    draft.entry.start = "2024-02-30".into();
    assert!(draft.clone().save(&mut list, 0).is_err());
    draft.entry.start = "9999-12-31".into();
    draft.entry.finish = "2024-01-01".into();
    assert!(draft.clone().save(&mut list, 0).is_err());
    assert!(list.entries[0].start.is_empty());
    draft.entry.finish.clear();
    draft.save(&mut list, 0).unwrap();
    list.step(0, 1).unwrap();
    assert_eq!(list.tab, "COMPLETED");
    assert!(list.entries[0].finish.is_empty());
}

#[test]
fn planning_and_rewatch_follow_the_desktop_progress_rules() {
    let mut list = Library::demo();
    let movie = list
        .entries
        .iter()
        .position(|e| e.status == "PLANNING" && e.total == 1)
        .unwrap();
    list.step(movie, 1).unwrap();
    let entry = &list.entries[movie];
    assert_eq!(entry.status, "COMPLETED");
    assert!(!entry.start.is_empty());
    assert_eq!(entry.start, entry.finish);
    let rewatch = list
        .entries
        .iter()
        .position(|e| e.status == "REPEATING" && e.progress + 1 == e.total)
        .unwrap();
    list.step(rewatch, 1).unwrap();
    list.step(rewatch, 1).unwrap();
    let entry = &list.entries[rewatch];
    assert_eq!(entry.repeat, 1);
    assert_eq!(entry.progress, entry.total);
    assert!(entry.finish.is_empty());
}

#[test]
fn explicit_editor_choices_override_automatic_updates() {
    let mut list = Library::demo();
    let mut draft = model::Draft::new(&list.entries[0]);
    draft.progress = draft.entry.total.to_string();
    draft.touched.insert("status");
    draft.save(&mut list, 0).unwrap();
    assert_eq!(list.entries[0].status, "CURRENT");
    assert!(list.entries[0].finish.is_empty());

    let movie = list
        .entries
        .iter()
        .position(|e| e.status == "PLANNING" && e.total == 1)
        .unwrap();
    let mut draft = model::Draft::new(&list.entries[movie]);
    draft.progress = "1".into();
    draft.touched.extend(["startedAt", "completedAt"]);
    draft.save(&mut list, movie).unwrap();
    let entry = &list.entries[movie];
    assert_eq!(entry.status, "COMPLETED");
    assert!(entry.start.is_empty() && entry.finish.is_empty());

    let rewatch = list
        .entries
        .iter()
        .position(|e| e.status == "REPEATING")
        .unwrap();
    let mut draft = model::Draft::new(&list.entries[rewatch]);
    draft.progress = draft.entry.total.to_string();
    draft.touched.insert("repeat");
    draft.save(&mut list, rewatch).unwrap();
    assert_eq!(list.entries[rewatch].repeat, 0);
}
