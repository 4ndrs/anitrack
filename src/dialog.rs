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

pub fn local_data(
    action: crate::worker::LocalAction,
    data: crate::storage::LocalData,
) -> Confirmation {
    use crate::worker::LocalAction;
    let count = match data.edits {
        0 => "No pending edits.".into(),
        1 => "1 pending edit.".into(),
        n if data.accounts == 1 => format!("{n} pending edits."),
        n => format!("{n} pending edits across {} accounts.", data.accounts),
    };
    let (title, message, accept) = match action {
        LocalAction::Disconnect => (
            "Disconnect AniList?",
            "Remove the saved login from this computer. Your library and pending edits stay on this device. To revoke access, use AniList’s Apps settings.",
            "Disconnect",
        ),
        LocalAction::Remove => (
            "Remove profile?",
            "Remove this profile’s login, library and unsent edits from this computer. Other profiles and your list on AniList stay intact.",
            "Remove profile",
        ),
        LocalAction::Clear => (
            "Clear local data?",
            "Clear every profile’s offline library, covers and notes on this computer. Unsent edits will be lost. Profiles and saved logins stay here. AniList is unchanged.",
            "Clear local data",
        ),
    };
    Confirmation {
        title: title.into(),
        message: format!("{count} {message}"),
        accept,
        cancel: "Cancel",
        destructive: true,
    }
}
