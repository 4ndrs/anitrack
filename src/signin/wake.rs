#[cfg(target_os = "macos")]
pub fn install() -> impl Fn() -> bool {
    unsafe extern "C" {
        fn trial_install();
        fn trial_take_wake() -> i32;
    }
    // SAFETY: installed on the AppKit main thread and only polled from a
    // Slint timer on that same thread. Neither call passes pointers.
    unsafe { trial_install() };
    || unsafe { trial_take_wake() != 0 }
}

#[cfg(target_os = "linux")]
mod linux {
    use std::{os::unix::net::UnixDatagram, path::PathBuf};
    const LINK: &str = "dev.4ndrs.anitrack.trial:/signin";
    fn path() -> Option<PathBuf> {
        use std::os::unix::fs::PermissionsExt;
        let dir = directories::BaseDirs::new()?.runtime_dir()?.to_owned();
        if !dir.is_absolute() || dir.metadata().ok()?.permissions().mode() & 0o077 != 0 {
            return None;
        }
        Some(dir.join("anitrack-signin-trial"))
    }
    pub fn forward(arg: &str) -> bool {
        if arg != LINK {
            return false;
        }
        if let (Ok(socket), Some(path)) = (UnixDatagram::unbound(), path()) {
            let _ = socket.set_nonblocking(true);
            let _ = socket.send_to(b"wake", path);
        }
        true
    }
    struct Listener(UnixDatagram, PathBuf);
    impl Drop for Listener {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.1);
        }
    }
    pub fn install() -> impl Fn() -> bool {
        let listener = path().and_then(|path| {
            let socket = UnixDatagram::bind(&path).ok()?;
            socket.set_nonblocking(true).ok()?;
            Some(Listener(socket, path))
        });
        move || {
            listener.as_ref().is_some_and(|s| {
                let mut buf = [0; 5];
                s.0.recv(&mut buf).ok() == Some(4) && &buf[..4] == b"wake"
            })
        }
    }
}
#[cfg(target_os = "linux")]
pub use linux::*;
