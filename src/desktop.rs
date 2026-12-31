//! The main window keeps its drawers. Each secondary Slint root has an
//! independent App global, selection and focus, but shares the same Session.
use crate::{
    App, AppWindow, Calendar, DesktopApp, PanelWindow, Session, TABS, VERSION, calendar,
    editor::{self, Intent},
    frame, window,
    worker::{Event, Job, Link, LocalAction},
};
use slint::{CloseRequestResponse, ComponentHandle, SharedString, platform::WindowEvent};
use std::{cell::RefCell, rc::Rc};

pub use crate::View;

pub struct Windows {
    library: AppWindow,
    find: PanelWindow,
    editor: PanelWindow,
}

impl Windows {
    pub fn new() -> Result<Self, slint::PlatformError> {
        let library = AppWindow::new()?;
        frame::connect(&library);
        let find = PanelWindow::new()?;
        // The adapter may read preferred dimensions before a search opens.
        find.set_view(View::Find);
        let editor = PanelWindow::new()?;
        calendar::connect(editor.global::<Calendar>());
        let windows = Self {
            library,
            find,
            editor,
        };
        windows.main().set_version(VERSION.into());
        for app in [windows.main(), windows.find(), windows.editor()] {
            app.set_tabs(TABS.map(|t| t.1.into()).into());
            app.on_valid_number(|text, decimal| editor::valid_number(&text, decimal));
        }
        Ok(windows)
    }

    pub fn main(&self) -> App<'_> {
        self.library.global::<App>()
    }

    pub fn reveal_title(&self, status: &str, title: &str) {
        let app = self.main();
        app.set_tab(crate::tab_index(status));
        app.set_query(title.into());
        // The exact match comes first even when the filter is already this title.
        self.library.invoke_scroll_to_top();
    }

    pub fn find(&self) -> App<'_> {
        self.find.global::<App>()
    }

    pub fn editor(&self) -> App<'_> {
        self.editor.global::<App>()
    }
}

pub struct Desktop {
    windows: Windows,
    session: RefCell<Session>,
    prompt: RefCell<Option<PanelWindow>>,
    pub pending_size: window::PendingSize,
}

impl Desktop {
    pub fn build(mut session: Session) -> Result<DesktopApp, slint::PlatformError> {
        let windows = Windows::new()?;
        session.init(&windows.main());
        let desktop = Rc::new(Self {
            windows,
            session: RefCell::new(session),
            prompt: RefCell::default(),
            pending_size: Default::default(),
        });
        desktop.bind();
        desktop.update();
        Ok((desktop.windows.library.clone_strong(), desktop))
    }

    // Only the run loop owns the desktop. In particular a visible child must
    // not keep the worker or a dismissed draft alive through its callbacks.
    fn bind(self: &Rc<Self>) {
        let main = self.windows.main();
        let find = self.windows.find();
        let editor = self.windows.editor();
        macro_rules! on {
            ($app:expr, $name:ident, |$this:ident $(, $arg:ident)*| $body:block) => {{
                let weak = Rc::downgrade(self);
                $app.$name(move |$($arg),*| {
                    let Some($this) = weak.upgrade() else { return };
                    $body
                });
            }};
        }
        macro_rules! change {
            ($app:expr, $name:ident, |$s:ident, $w:ident $(, $arg:ident)*| $body:block) => {
                on!($app, $name, |this $(, $arg)*| {
                    {
                        let $w = &this.windows;
                        let $s = &mut *this.session.borrow_mut();
                        $body
                    }
                    this.update();
                });
            };
        }

        on!(main, on_open, |this, panel, id| {
            this.open(panel, id);
        });
        change!(main, on_close, |s, w| {
            s.close(&w.main(), Intent::Close);
        });
        change!(main, on_filter, |s, w| {
            s.library.refresh(&w.main());
        });
        change!(main, on_select_tab, |s, w, tab| {
            let app = w.main();
            if TABS.get(tab as usize).is_some() && app.get_panel().is_empty() {
                app.set_tab(tab);
                s.library.refresh(&app);
            }
        });
        change!(main, on_step, |s, w, id, delta| {
            s.step(w, id, delta);
        });
        change!(main, on_sync_list, |s, w| {
            s.sync(&w.main());
        });
        change!(main, on_switch_profile, |s, w, index| {
            s.switch_profile(&w.main(), index);
        });
        change!(main, on_remove_profile, |s, w| {
            s.inspect(&w.main(), LocalAction::Remove);
        });
        change!(main, on_disconnect, |s, w| {
            s.inspect(&w.main(), LocalAction::Disconnect);
        });
        change!(main, on_clear_local, |s, w| {
            s.inspect(&w.main(), LocalAction::Clear);
        });
        on!(self.windows.library, on_show_prompt, |this| {
            this.focus_prompt();
        });
        change!(main, on_connect_account, |s, w| {
            s.connect(&w.main());
        });
        change!(main, on_authorize, |s, w| {
            s.authorize(&w.main());
        });
        change!(main, on_developer_settings, |s, w| {
            if w.main().get_panel() == "account" {
                s.send(&w.main(), Job::Browser(Link::Developer));
            }
        });
        change!(main, on_privacy_policy, |s, w| {
            if w.main().get_panel() == "account" {
                s.send(&w.main(), Job::Browser(Link::Privacy));
            }
        });

        change!(find, on_close, |s, w| {
            s.close(&w.find(), Intent::Close);
        });
        change!(find, on_search_catalog, |s, w| {
            s.search(&w.find(), 0);
        });
        change!(find, on_previous, |s, w| {
            s.search(&w.find(), -1);
        });
        change!(find, on_more, |s, w| {
            s.search(&w.find(), 1);
        });
        change!(find, on_preview, |s, w, id| {
            s.preview(&w.find(), id);
        });
        change!(find, on_add, |s, w, id| {
            s.add(w, id);
        });
        change!(find, on_visit, |s, w, id| {
            if w.find().get_panel() == "catalog" && s.catalog.hit(id).is_some() {
                s.send(&w.find(), Job::Browser(Link::Anime(id)));
            }
        });
        on!(find, on_view, |this, id| {
            if this.session.borrow_mut().view(&this.windows, id) {
                this.update();
                window::focus(this.windows.library.window());
            }
        });

        change!(editor, on_retry_fields, |s, w| {
            s.load_fields(&w.editor());
        });
        on!(editor, on_touch, |this, field| {
            if let Some(editor) = &mut this.session.borrow_mut().editor {
                editor.touch(&field);
            }
        });
        change!(editor, on_save, |s, w| {
            s.save(w);
        });
        on!(editor, on_close, |this| {
            this.request(Intent::Close);
        });
        on!(editor, on_remove, |this| {
            this.request(Intent::Delete);
        });
        on!(self.windows.editor, on_show_prompt, |this| {
            this.focus_prompt();
        });
        let weak = Rc::downgrade(self);
        self.windows.library.window().on_close_requested(move || {
            if weak.upgrade().is_none_or(|desktop| desktop.can_quit()) {
                CloseRequestResponse::HideWindow
            } else {
                CloseRequestResponse::KeepWindowShown
            }
        });
        self.bind_close(&self.windows.find);
        self.bind_close(&self.windows.editor);
    }

    fn bind_close(self: &Rc<Self>, ui: &PanelWindow) {
        ui.set_offscreen(cfg!(test));
        let weak = Rc::downgrade(self);
        ui.on_quit(move || {
            if let Some(desktop) = weak.upgrade() {
                desktop.quit();
            }
        });
        let weak = ui.as_weak();
        ui.window().on_close_requested(move || {
            if let Some(ui) = weak.upgrade() {
                ui.global::<App>().invoke_close();
            }
            CloseRequestResponse::KeepWindowShown
        });
    }

    pub fn child(&self, view: View) -> Option<PanelWindow> {
        let ui = match view {
            View::Find => &self.windows.find,
            View::Editor => &self.windows.editor,
            View::Prompt => {
                return self
                    .prompt
                    .borrow()
                    .as_ref()
                    .map(ComponentHandle::clone_strong);
            }
        };
        ui.window().is_visible().then(|| ui.clone_strong())
    }

    pub fn signin_owner(&self) -> Option<i64> {
        self.session.borrow().signin_owner()
    }

    pub fn confirm_signin(&self, job: Job) -> bool {
        let queued = self
            .session
            .borrow_mut()
            .confirm_signin(&self.windows.main(), job);
        self.update();
        queued
    }

    pub fn receive(self: &Rc<Self>, event: Event) {
        if let Event::WindowSize(saved) = event {
            window::remember(&self.windows.library, saved, self.pending_size.clone());
            return;
        }
        self.session.borrow_mut().receive(&self.windows, event);
        let main = self.windows.main();
        if main.get_confirm() == "local"
            && self.prompt.borrow().is_none()
            && self
                .show_prompt(&main, self.windows.library.window())
                .is_err()
        {
            self.session.borrow_mut().answer_local(&main, false);
            main.set_error("Could not open the confirmation. Nothing was removed.".into());
        }
        self.update();
    }

    fn update(&self) {
        let main = self.windows.main();
        let find = self.windows.find();
        let editor = self.windows.editor();
        main.set_editing_id(if editor.get_panel() == "editor" {
            editor.get_selected().id
        } else {
            0
        });
        find.set_library_covered(!main.get_panel().is_empty());
        for window in [&self.windows.find, &self.windows.editor] {
            let app = window.global::<App>();
            app.set_library_busy(
                (main.get_busy() && !app.get_busy()) || editor.get_confirm() == "delete",
            );
            if !main.get_busy() {
                app.set_can_edit(main.get_can_edit());
                app.set_can_add(main.get_can_add());
                app.set_needs_reconnect(main.get_needs_reconnect());
            }
            if app.get_panel().is_empty() && window.window().is_visible() {
                let _ = window.hide();
            }
        }
    }

    fn open(&self, panel: SharedString, id: i32) {
        let main = self.windows.main();
        if !main.get_panel().is_empty() {
            return;
        }
        let window = match panel.as_str() {
            "catalog" => &self.windows.find,
            "editor" if self.focus_prompt() => return,
            "editor" => &self.windows.editor,
            _ => {
                self.session.borrow_mut().open(&main, panel, id);
                self.update();
                return;
            }
        };
        if window.window().is_visible() {
            window::focus(window.window());
            return;
        }
        if main.get_busy() {
            return;
        }
        self.update();
        let app = window.global::<App>();
        app.set_demo(main.get_demo());
        self.session.borrow_mut().open(&app, panel, id);
        if app.get_panel().is_empty() {
            return;
        }
        window::place(window, self.windows.library.window());
        if window.show().is_err() {
            let _ = window.hide();
            self.session.borrow_mut().close(&app, Intent::Close);
            main.set_error("Could not open another window.".into());
        }
        self.update();
    }

    fn quit(&self) {
        self.windows
            .library
            .window()
            .dispatch_event(WindowEvent::CloseRequested);
    }

    fn can_quit(self: &Rc<Self>) -> bool {
        for view in [View::Find, View::Editor] {
            if let Some(ui) = self.child(view)
                && ui.global::<App>().get_busy()
            {
                window::focus(ui.window());
                return false;
            }
        }
        if self.child(View::Editor).is_some() && !self.request(Intent::Quit) {
            return false;
        }
        if !self
            .session
            .borrow_mut()
            .close(&self.windows.main(), Intent::Quit)
        {
            return false;
        }
        if let Some(find) = self.child(View::Find) {
            let _ = find.hide();
        }
        true
    }

    fn focus_prompt(&self) -> bool {
        if let Some(ui) = self.child(View::Prompt) {
            window::focus(ui.window());
            return true;
        }
        false
    }

    fn request(self: &Rc<Self>, intent: Intent) -> bool {
        if self.focus_prompt() {
            return false;
        }
        let editor = self.windows.editor();
        if self.session.borrow_mut().close(&editor, intent) {
            self.update();
            return true;
        }
        if !editor.get_confirm().is_empty()
            && self
                .show_prompt(&editor, self.windows.editor.window())
                .is_err()
        {
            self.session.borrow_mut().answer(&self.windows, false);
            editor.set_error("Could not open the confirmation. Your draft is still here.".into());
        }
        self.update();
        false
    }

    fn show_prompt(
        self: &Rc<Self>,
        source: &App,
        parent: &slint::Window,
    ) -> Result<(), slint::PlatformError> {
        let prompt = PanelWindow::new()?;
        let dialog = prompt.global::<App>();
        dialog.set_confirm_title(source.get_confirm_title());
        dialog.set_confirm_message(source.get_confirm_message());
        dialog.set_confirm_accept(source.get_confirm_accept());
        dialog.set_confirm_cancel(source.get_confirm_cancel());
        let weak = Rc::downgrade(self);
        dialog.on_answer(move |yes| {
            if let Some(desktop) = weak.upgrade() {
                desktop.answer(yes);
            }
        });
        let weak = Rc::downgrade(self);
        dialog.on_close(move || {
            if let Some(desktop) = weak.upgrade() {
                desktop.answer(false);
            }
        });
        prompt.set_view(View::Prompt);
        self.bind_close(&prompt);
        window::place(&prompt, parent);
        if let Err(error) = prompt.show() {
            let _ = prompt.hide();
            return Err(error);
        }
        self.prompt.replace(Some(prompt));
        Ok(())
    }

    fn answer(&self, yes: bool) {
        let Some(prompt) = self.prompt.take() else {
            return;
        };
        let _ = prompt.hide();
        let main = self.windows.main();
        if main.get_confirm() == "local" {
            self.session.borrow_mut().answer_local(&main, yes);
            self.update();
            window::focus(self.windows.library.window());
            return;
        }
        let quit = self.session.borrow_mut().answer(&self.windows, yes);
        self.update();
        if quit {
            self.quit();
        } else if let Some(editor) = self.child(View::Editor) {
            window::focus(editor.window());
        }
    }
}

#[test]
fn find_has_its_own_preferred_size_before_the_first_search() {
    crate::headless::setup_controller_test();
    let windows = Windows::new().unwrap();
    // Native adapters can read this before the content is mounted.
    assert_eq!(windows.find.get_initial_width(), 940.);
    assert_eq!(windows.find.get_initial_height(), 710.);
    assert_eq!(windows.editor.get_initial_width(), 760.);
    assert_eq!(windows.editor.get_initial_height(), 650.);
}
