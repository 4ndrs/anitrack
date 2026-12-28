pub struct Confirmation {
    pub title: String,
    pub message: String,
    pub accept: &'static str,
    pub cancel: &'static str,
    pub destructive: bool,
}

impl Confirmation {
    pub fn show(self, app: &crate::App, kind: &str) {
        debug_assert!(self.destructive);
        app.set_confirm_title(self.title.into());
        app.set_confirm_message(self.message.into());
        app.set_confirm_accept(self.accept.into());
        app.set_confirm_cancel(self.cancel.into());
        app.set_confirm(kind.into());
    }
}
