//! Demo-only experiment. Compare independent windows, a mixed layout, and
//! the original panels against the same disposable library (ADR 0003).
use crate::{
    App, AppWindow, Calendar, PanelWindow, Session, WindowLayout, calendar,
    editor::{self, Intent},
};
use slint::{
    CloseRequestResponse, ComponentHandle, PhysicalPosition, SharedString, Window,
    platform::WindowEvent, winit_030::WinitWindowAccessor,
};
use std::{cell::RefCell, collections::HashMap, rc::Rc};

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum View {
    Find,
    Editor,
    Prompt,
}

pub(super) struct Trial {
    main: slint::Weak<AppWindow>,
    session: Rc<RefCell<Session>>,
    children: RefCell<HashMap<View, PanelWindow>>,
}

pub fn attach(main: &AppWindow, session: Rc<RefCell<Session>>) -> Rc<Trial> {
    let trial = Rc::new(Trial {
        main: main.as_weak(),
        session,
        children: RefCell::new(HashMap::new()),
    });
    let mode = match std::env::args_os().find(|a| a == "--mixed" || a == "--panels") {
        Some(a) if a == "--mixed" => WindowLayout::Mixed,
        Some(_) => WindowLayout::Panels,
        None => WindowLayout::Windows,
    };
    main.set_prototype_layout(mode);
    let app = main.global::<App>();
    let lab = trial.clone();
    app.on_open(move |panel, id| lab.open(panel, id));
    let lab = trial.clone();
    app.on_step(move |id, delta| {
        let main = lab.main.unwrap();
        let app = main.global::<App>();
        if app.get_detached_editor_id() != id {
            lab.session.borrow_mut().step(&app, id, delta);
            lab.refresh();
        }
    });
    // A drawer or inline editor can temporarily cover the library while Find is open.
    let lab = trial.clone();
    app.on_close(move || {
        lab.session
            .borrow_mut()
            .close(&lab.main.unwrap().global::<App>(), Intent::Close);
        lab.refresh();
    });
    let lab = trial.clone();
    app.on_save(move || {
        lab.session
            .borrow_mut()
            .save(&lab.main.unwrap().global::<App>());
        lab.refresh();
    });
    let lab = trial.clone();
    app.on_answer(move |yes| {
        lab.session
            .borrow_mut()
            .answer(&lab.main.unwrap().global::<App>(), yes);
        lab.refresh();
    });
    let lab = trial.clone();
    main.on_choose_layout(move |mode| lab.switch(mode));
    let lab = trial.clone();
    main.on_close_front(move || {
        // AppKit's Window menu belongs to the main component even when a
        // different desktop window is key.
        let front = lab.children.borrow().iter().find_map(|(&view, ui)| {
            ui.window()
                .with_winit_window(|w| w.has_focus())
                .unwrap_or(false)
                .then_some(view)
        });
        if let Some(view) = front {
            lab.close(view);
        } else {
            lab.main
                .unwrap()
                .window()
                .dispatch_event(WindowEvent::CloseRequested);
        }
    });
    let lab = trial.clone();
    main.window().on_close_requested(move || lab.quit());
    trial
}

impl Trial {
    fn child(&self, view: View) -> Option<PanelWindow> {
        self.children
            .borrow()
            .get(&view)
            .map(ComponentHandle::clone_strong)
    }

    fn remove(&self, view: View) {
        let child = self.children.borrow_mut().remove(&view);
        if let Some(child) = child {
            let _ = child.hide();
        }
        if view == View::Editor {
            self.main.unwrap().global::<App>().set_detached_editor_id(0);
        }
    }

    fn switch(self: &Rc<Self>, mode: WindowLayout) {
        let main = self.main.unwrap();
        if !main.global::<App>().get_panel().is_empty() {
            return;
        }
        if let Some(ui) = self
            .child(View::Prompt)
            .or_else(|| self.child(View::Editor))
        {
            focus(ui.window());
            return;
        }
        let views: Vec<_> = self.children.borrow().keys().copied().collect();
        for view in views {
            self.close(view);
        }
        main.set_prototype_layout(mode);
    }

    fn open(self: &Rc<Self>, panel: SharedString, id: i32) {
        let main = self.main.unwrap();
        let app = main.global::<App>();
        if !app.get_panel().is_empty() {
            return;
        }
        let view = match (panel.as_str(), main.get_prototype_layout()) {
            ("catalog", WindowLayout::Windows | WindowLayout::Mixed) => View::Find,
            ("editor", WindowLayout::Windows) => View::Editor,
            _ => {
                // Both sliding drawers always belong to the library.
                self.session.borrow_mut().open(&app, panel, id);
                self.refresh();
                return;
            }
        };
        if let Some(existing) = self.child(view) {
            let prompt = (view == View::Editor)
                .then(|| self.child(View::Prompt))
                .flatten();
            focus(prompt.as_ref().unwrap_or(&existing).window());
            return;
        }
        let Ok(ui) = PanelWindow::new() else {
            app.set_error("Could not create another window.".into());
            return;
        };
        let local = ui.global::<App>();
        local.set_demo(true);
        local.on_valid_number(|text, decimal| editor::valid_number(&text, decimal));
        local.set_tabs(app.get_tabs());
        local.set_can_add(app.get_can_add());
        local.set_can_edit(app.get_can_edit());
        local.set_message(app.get_message());
        match view {
            View::Find => self.bind_search(&ui, &app),
            View::Editor => self.bind_editor(&ui),
            _ => {}
        }
        self.session.borrow_mut().open(&local, panel, id);
        if local.get_panel().is_empty() {
            return;
        }
        if !self.show(view, &ui, main.window()) {
            self.session.borrow_mut().close(&local, Intent::Close);
            app.set_error("Could not show another window.".into());
        } else if view == View::Editor {
            app.set_detached_editor_id(id);
        }
    }

    fn bind_editor(self: &Rc<Self>, ui: &PanelWindow) {
        let local = ui.global::<App>();
        calendar::connect(ui.global::<Calendar>());
        let session = self.session.clone();
        local.on_touch(move |field| {
            if let Some(editor) = &mut session.borrow_mut().editor {
                editor.touch(&field);
            }
        });
        let lab = Rc::downgrade(self);
        local.on_save(move || {
            if let Some(lab) = lab.upgrade() {
                lab.change(View::Editor, Session::save);
            }
        });
        let lab = Rc::downgrade(self);
        local.on_remove(move || {
            if let Some(lab) = lab.upgrade() {
                lab.request(Intent::Delete);
            }
        });
        let lab = Rc::downgrade(self);
        ui.on_show_prompt(move || {
            if let Some(prompt) = lab.upgrade().and_then(|lab| lab.child(View::Prompt)) {
                focus(prompt.window());
            }
        });
    }

    fn bind_search(self: &Rc<Self>, ui: &PanelWindow, main: &App) {
        let local = ui.global::<App>();
        copy_search(main, &local);
        let search = |delta| {
            let state = self.session.clone();
            let weak = ui.as_weak();
            move || {
                state
                    .borrow_mut()
                    .search(&weak.unwrap().global::<App>(), delta)
            }
        };
        local.on_search_catalog(search(0));
        local.on_previous(search(-1));
        local.on_more(search(1));
        let state = self.session.clone();
        let weak = ui.as_weak();
        local.on_preview(move |id| {
            state
                .borrow_mut()
                .preview(&weak.unwrap().global::<App>(), id)
        });
        let lab = Rc::downgrade(self);
        local.on_add(move |id| {
            if let Some(lab) = lab.upgrade() {
                lab.change(View::Find, |s, app| s.add(app, id));
            }
        });
        let lab = Rc::downgrade(self);
        local.on_view(move |id| {
            if let Some(lab) = lab.upgrade()
                && lab.main.unwrap().global::<App>().get_panel().is_empty()
            {
                lab.change(View::Find, |s, app| s.view(app, id));
                focus(lab.main.unwrap().window());
            }
        });
    }

    fn show(self: &Rc<Self>, view: View, ui: &PanelWindow, anchor: &Window) -> bool {
        let lab = Rc::downgrade(self);
        ui.global::<App>().on_close(move || {
            if let Some(lab) = lab.upgrade() {
                lab.close(view);
            }
        });
        let main = self.main.clone();
        ui.on_quit(move || {
            main.unwrap()
                .window()
                .dispatch_event(WindowEvent::CloseRequested)
        });
        let weak = ui.as_weak();
        ui.window().on_close_requested(move || {
            weak.unwrap().global::<App>().invoke_close();
            CloseRequestResponse::KeepWindowShown
        });
        place(ui, anchor);
        if ui.show().is_err() {
            return false;
        }
        self.children.borrow_mut().insert(view, ui.clone_strong());
        true
    }

    fn close(self: &Rc<Self>, view: View) {
        match view {
            View::Editor => {
                self.request(Intent::Close);
            }
            View::Prompt => self.answer(false),
            View::Find => {
                let Some(ui) = self.child(view) else { return };
                let local = ui.global::<App>();
                copy_search(&local, &self.main.unwrap().global::<App>());
                self.session.borrow_mut().close(&local, Intent::Close);
                self.remove(view);
            }
        }
    }

    fn quit(self: &Rc<Self>) -> CloseRequestResponse {
        let allowed = if self.child(View::Editor).is_some() {
            self.request(Intent::Quit)
        } else {
            self.session
                .borrow_mut()
                .close(&self.main.unwrap().global::<App>(), Intent::Quit)
        };
        if !allowed {
            return CloseRequestResponse::KeepWindowShown;
        }
        let children = self.children.take();
        for ui in children.into_values() {
            let _ = ui.hide();
        }
        CloseRequestResponse::HideWindow
    }

    fn request(self: &Rc<Self>, intent: Intent) -> bool {
        if let Some(prompt) = self.child(View::Prompt) {
            focus(prompt.window());
            return false;
        }
        let Some(editor) = self.child(View::Editor) else {
            return false;
        };
        let local = editor.global::<App>();
        if self.session.borrow_mut().close(&local, intent) {
            self.remove(View::Editor);
            return true;
        }
        if local.get_confirm().is_empty() {
            return false;
        }
        if let Ok(prompt) = PanelWindow::new() {
            let dialog = prompt.global::<App>();
            dialog.set_confirm_title(local.get_confirm_title());
            dialog.set_confirm_message(local.get_confirm_message());
            dialog.set_confirm_accept(local.get_confirm_accept());
            dialog.set_confirm_cancel(local.get_confirm_cancel());
            let lab = Rc::downgrade(self);
            dialog.on_answer(move |yes| {
                if let Some(lab) = lab.upgrade() {
                    lab.answer(yes);
                }
            });
            prompt.set_prompt(true);
            if self.show(View::Prompt, &prompt, editor.window()) {
                return false;
            }
        }
        // A failed prompt must neither discard the draft nor lock the editor.
        self.session.borrow_mut().answer(&local, false);
        local.set_error("Could not open the confirmation. Your draft is still here.".into());
        false
    }

    fn answer(&self, yes: bool) {
        self.remove(View::Prompt);
        self.change(View::Editor, |s, app| s.answer(app, yes));
        if let Some(ui) = self.child(View::Editor) {
            focus(ui.window());
        }
    }

    // The controller can navigate on a save or "View in list". Start from
    // the library's current filter, even if it changed after the window opened.
    fn change(&self, view: View, action: impl FnOnce(&mut Session, &App)) {
        let Some(ui) = self.child(view) else { return };
        let main = self.main.unwrap();
        let app = main.global::<App>();
        let local = ui.global::<App>();
        local.set_tab(app.get_tab());
        local.set_query(app.get_query());
        local.set_message(app.get_message());
        action(&mut self.session.borrow_mut(), &local);
        app.set_message(local.get_message());
        app.set_tab(local.get_tab());
        app.set_query(local.get_query());
        if local.get_panel().is_empty() {
            if view == View::Find {
                copy_search(&local, &app);
            }
            self.remove(view);
        }
        self.refresh();
    }

    fn refresh(&self) {
        let main = self.main.unwrap();
        let mut session = self.session.borrow_mut();
        let app = main.global::<App>();
        session.library.refresh(&app);
        if app.get_panel() == "details" && !session.select(&app, app.get_selected().id, true) {
            // The entry displayed in the drawer was just deleted in the editor.
            session.close(&app, Intent::Close);
        }
        if let Some(find) = self.child(View::Find) {
            let local = find.global::<App>();
            local.set_library_covered(!app.get_panel().is_empty());
            session.update_catalog(&local);
        }
    }
}

fn copy_search(from: &App, to: &App) {
    to.set_catalog_query(from.get_catalog_query());
    to.set_page(from.get_page());
    to.set_has_more(from.get_has_more());
}

fn focus(window: &Window) {
    window.with_winit_window(|native| {
        if native.is_minimized() == Some(true) {
            native.set_minimized(false);
        }
        native.focus_window();
    });
}

fn place(ui: &PanelWindow, anchor: &Window) {
    // At creation Slint can still report the unscaled minimum size. Use the
    // requested logical size on the parent display instead. Wayland handles
    // placement itself and does not provide an outer position.
    anchor.with_winit_window(|native| {
        let (Ok(origin), Some(display)) = (native.outer_position(), native.current_monitor())
        else {
            return;
        };
        let area = native.inner_size();
        let size = slint::LogicalSize::new(ui.get_initial_width(), ui.get_initial_height())
            .to_physical(anchor.scale_factor());
        let start = display.position();
        let bounds = display.size();
        let center = |parent: i32, extent: u32, length: u32, min: i32, limit: u32| {
            let centered = parent + (extent as i32 - length as i32) / 2;
            centered.clamp(min, min + limit.saturating_sub(length) as i32)
        };
        ui.window().set_position(PhysicalPosition::new(
            center(origin.x, area.width, size.width, start.x, bounds.width),
            center(origin.y, area.height, size.height, start.y, bounds.height),
        ));
    });
}

#[cfg(test)]
mod tests;
