//! Mount one ConfirmationModal in the webview that requests confirmations.
use dioxus::prelude::*;
use tokio::sync::oneshot;

pub struct Confirmation {
    pub title: String,
    pub message: String,
    pub accept: &'static str,
    pub cancel: &'static str,
    pub destructive: bool,
}

struct Pending {
    prompt: Confirmation,
    reply: oneshot::Sender<bool>,
}

#[derive(Clone, Copy, PartialEq)]
pub struct Dialog(Signal<Option<Pending>>);

pub fn use_dialog() -> Dialog {
    Dialog(use_signal(|| None))
}

impl Dialog {
    pub fn active(self) -> bool {
        self.0.read().is_some()
    }

    pub fn focus(self) {
        dioxus::desktop::window().set_focus();
        document::eval("document.getElementById('confirmation-safe')?.focus()");
    }

    pub async fn confirm(mut self, prompt: Confirmation) -> bool {
        if self.active() {
            self.focus();
            return false;
        }
        let (reply, answer) = oneshot::channel();
        self.0.set(Some(Pending { prompt, reply }));
        answer.await.unwrap_or(false)
    }

    fn finish(mut self, accepted: bool) {
        if let Some(pending) = self.0.write().take() {
            let _ = pending.reply.send(accepted);
        }
    }

    pub fn cancel(self) {
        self.finish(false);
    }
}

#[component]
pub fn ConfirmationModal(host: Dialog) -> Element {
    let pending = host.0.read();
    let Some(Pending { prompt, .. }) = pending.as_ref() else {
        return rsx! {};
    };
    rsx! {
        dialog {
            id:"confirmation", class:"confirmation", role:"alertdialog",
            aria_labelledby:"question", aria_describedby:"explanation",
            onmounted:move |_| {
                document::eval("document.getElementById('confirmation').showModal(); document.getElementById('confirmation-safe').focus()");
            },
            oncancel:move |event| {
                event.prevent_default();
                host.cancel();
            },
            h2 {id:"question","{prompt.title}"}
            p {id:"explanation","{prompt.message}"}
            div {class:"editor-actions",
                button {id:"confirmation-safe",class:"subtle",onclick:move |_|host.cancel(),"{prompt.cancel}"}
                button {class:if prompt.destructive {"danger"} else {"primary"},
                    onclick:move |_|host.finish(true),"{prompt.accept}"}
            }
        }
    }
}
