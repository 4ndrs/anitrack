const PREFIX: &str = if cfg!(feature = "signin-trial") {
    "dev.4ndrs.anitrack.sealedtrial:/signin?reply="
} else {
    "dev.4ndrs.anitrack:/signin?reply="
};
const MAX_URL: usize = PREFIX.len() + 32_768;

fn parse(url: &str) -> Option<&str> {
    let reply = url.strip_prefix(PREFIX)?;
    (!reply.is_empty()
        && url.len() <= MAX_URL
        && reply
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-')))
    .then_some(reply)
}

#[cfg(target_os = "macos")]
pub fn install() -> impl Fn() -> Option<String> {
    thread_local! {
        static PENDING: std::cell::Cell<Option<String>> = const { std::cell::Cell::new(None) };
    }
    unsafe extern "C" {
        fn signin_install(max_bytes: usize, receive: extern "C" fn(*const u8, usize));
    }
    extern "C" fn receive(data: *const u8, len: usize) {
        // SAFETY: AppKit keeps the nonempty NSData alive for this call.
        let bytes = unsafe { std::slice::from_raw_parts(data, len) };
        if let Some(reply) = str::from_utf8(bytes).ok().and_then(parse) {
            PENDING.set(Some(reply.to_owned()));
        }
    }
    // SAFETY: installation, delivery and the Slint timer run on the main thread.
    unsafe { signin_install(MAX_URL, receive) };
    || PENDING.take()
}
#[cfg(target_os = "linux")]
mod linux {
    use super::{MAX_URL, parse};
    use std::{
        os::unix::{fs::MetadataExt, net::UnixDatagram},
        path::PathBuf,
    };

    fn path() -> Option<PathBuf> {
        unsafe extern "C" {
            fn geteuid() -> u32;
        }
        let dir = PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR")?);
        let meta = dir.symlink_metadata().ok()?;
        // SAFETY: Linux geteuid takes no arguments and returns a uid_t.
        let uid = unsafe { geteuid() };
        if !dir.is_absolute() || !meta.is_dir() || meta.uid() != uid || meta.mode() & 0o077 != 0 {
            return None;
        }
        Some(dir.join(if cfg!(feature = "signin-trial") {
            "anitrack-sealed-trial"
        } else {
            "anitrack-signin"
        }))
    }

    pub fn forward(arg: &str) -> bool {
        if parse(arg).is_none() {
            return false;
        }
        if let (Ok(socket), Some(path)) = (UnixDatagram::unbound(), path())
            && socket.set_nonblocking(true).is_ok()
        {
            let _ = socket.send_to(arg.as_bytes(), path);
        }
        // A callback must never open a new session, even if the listener has quit.
        true
    }

    pub struct Listener(UnixDatagram, PathBuf);
    impl Drop for Listener {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.1);
        }
    }

    fn receive(socket: &UnixDatagram) -> Option<String> {
        // One byte of headroom keeps a truncated datagram from passing validation.
        let mut buf = [0; MAX_URL + 1];
        let len = socket.recv(&mut buf).ok()?;
        parse(str::from_utf8(&buf[..len]).ok()?).map(str::to_owned)
    }

    impl Listener {
        pub fn bind() -> Option<Self> {
            Self::bind_at(path()?)
        }

        fn bind_at(path: PathBuf) -> Option<Self> {
            // Another waiting process (or an old socket) may own this name.
            // Never replace it. The user can still paste the encrypted reply.
            let listener = Self(UnixDatagram::bind(&path).ok()?, path);
            listener.0.set_nonblocking(true).ok()?;
            Some(listener)
        }

        pub fn take(&self) -> Option<String> {
            receive(&self.0)
        }
    }

    #[test]
    fn only_a_waiting_attempt_owns_the_socket() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("reply");
        let listener = Listener::bind_at(path.clone()).unwrap();
        assert!(Listener::bind_at(path.clone()).is_none());
        let url = format!("{}abc", super::PREFIX);
        UnixDatagram::unbound()
            .unwrap()
            .send_to(url.as_bytes(), &path)
            .unwrap();
        assert_eq!(listener.take().as_deref(), Some("abc"));
        drop(listener);
        assert!(Listener::bind_at(path).is_some());
    }

    #[test]
    fn rejects_truncated_datagrams_and_delivers_the_next_complete_reply() {
        let (sender, receiver) = UnixDatagram::pair().unwrap();
        let reply = "Q".repeat(32_768);
        let url = format!("{}{reply}", super::PREFIX);
        sender.send(format!("{url}more").as_bytes()).unwrap();
        assert_eq!(receive(&receiver), None);
        sender.send(url.as_bytes()).unwrap();
        assert_eq!(receive(&receiver), Some(reply));
    }
}
#[cfg(target_os = "linux")]
pub use linux::*;

#[test]
fn accepts_only_a_single_bounded_reply_on_this_builds_scheme() {
    let (prefix, other) = if cfg!(feature = "signin-trial") {
        (
            "dev.4ndrs.anitrack.sealedtrial:/signin?reply=",
            "dev.4ndrs.anitrack:/signin?reply=",
        )
    } else {
        (
            "dev.4ndrs.anitrack:/signin?reply=",
            "dev.4ndrs.anitrack.sealedtrial:/signin?reply=",
        )
    };
    assert!(parse(&format!("{other}a")).is_none());
    for reply in ["a", "Az_09-", &"Q".repeat(32_768)] {
        assert_eq!(parse(&format!("{prefix}{reply}")), Some(reply));
    }
    for reply in [
        "",
        "abc=",
        "a&reply=b",
        "a#frag",
        "a?b",
        "%41",
        "a+b",
        "å",
        "a\0b",
        "a\n",
        &"A".repeat(32_769),
    ] {
        assert!(parse(&format!("{prefix}{reply}")).is_none());
    }
    for url in [
        "dev.4ndrs.anitrack://signin?reply=a",
        "dev.4ndrs.anitrack:/signin?x=a&reply=b",
        "dev.4ndrs.anitrack.trial:/signin",
        "dev.4ndrs.anitrack.trial:/signin?reply=a",
        "dev.4ndrs.anitrack.sealedtrial://signin?reply=a",
        "dev.4ndrs.anitrack.sealedtrial:/signin?x=a&reply=b",
    ] {
        assert!(parse(url).is_none());
    }
}
