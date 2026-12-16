//! Linux and other Unix desktops: a Unix socket is both the lock and the channel. The first
//! instance binds it; a later launch connects and writes [`SHOW_REQUEST`].

use std::io::{Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::time::Duration;

const SHOW_REQUEST: &[u8] = b"show\n";

pub struct Guard {
    /// Where the socket file lives; removed again when the guard drops.
    path: PathBuf,
    /// The bound socket, until `listen` hands it to the listener thread. `None` from the start
    /// when the socket could not be bound and SeePUI runs unguarded.
    listener: Option<UnixListener>,
    owns_path: bool,
}

impl Drop for Guard {
    fn drop(&mut self) {
        if self.owns_path {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

impl Guard {
    pub fn listen(&mut self, on_show: impl Fn() + Send + 'static) {
        let Some(listener) = self.listener.take() else {
            return;
        };
        let _ = std::thread::Builder::new()
            .name("seepui-instance-listener".into())
            .spawn(move || {
                for stream in listener.incoming() {
                    let Ok(mut stream) = stream else {
                        continue;
                    };
                    // A launch that only checked whether we are alive sends nothing.
                    let _ = stream.set_read_timeout(Some(Duration::from_secs(1)));
                    let mut buf = [0_u8; 16];
                    let mut len = 0;
                    while len < SHOW_REQUEST.len() {
                        match stream.read(&mut buf[len..]) {
                            Ok(0) | Err(_) => break,
                            Ok(n) => len += n,
                        }
                    }
                    if buf[..len].starts_with(SHOW_REQUEST) {
                        on_show();
                    }
                }
            });
    }
}

pub fn acquire() -> Option<Guard> {
    acquire_at(socket_path())
}

pub fn notify_primary_show() {
    notify_at(&socket_path());
}

/// `$XDG_RUNTIME_DIR/seepui-instance.sock`, which is private to the user and cleared at logout;
/// without it, a per-user name in the temp directory.
fn socket_path() -> PathBuf {
    if let Some(dir) = std::env::var_os("XDG_RUNTIME_DIR").filter(|d| !d.is_empty()) {
        return PathBuf::from(dir).join("seepui-instance.sock");
    }
    let user = std::env::var("USER").unwrap_or_else(|_| "user".into());
    std::env::temp_dir().join(format!("seepui-{user}.sock"))
}

/// `Some` for the first instance, `None` when a live instance answers on `path`.
fn acquire_at(path: PathBuf) -> Option<Guard> {
    // Two rounds: a socket file left by a crashed instance is removed and the bind retried once;
    // if another launch wins that race, the second round finds it alive.
    for _ in 0..2 {
        match UnixListener::bind(&path) {
            Ok(listener) => {
                return Some(Guard {
                    path,
                    listener: Some(listener),
                    owns_path: true,
                });
            }
            Err(err) if err.kind() == std::io::ErrorKind::AddrInUse => {
                if UnixStream::connect(&path).is_ok() {
                    return None;
                }
                let _ = std::fs::remove_file(&path);
            }
            Err(_) => break,
        }
    }
    // No usable socket: start anyway, without single-instance protection.
    Some(Guard {
        path,
        listener: None,
        owns_path: false,
    })
}

fn notify_at(path: &Path) {
    if let Ok(mut stream) = UnixStream::connect(path) {
        let _ = stream.set_write_timeout(Some(Duration::from_secs(1)));
        let _ = stream.write_all(SHOW_REQUEST);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;

    use super::*;

    #[test]
    fn second_acquire_is_refused_and_show_reaches_the_first() {
        let dir = std::env::temp_dir().join(format!("seepui-instance-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("instance.sock");

        // A socket file left by a crashed instance does not block the next start.
        drop(UnixListener::bind(&path).unwrap());
        assert!(path.exists());

        let mut primary = acquire_at(path.clone()).expect("stale socket is replaced");
        assert!(primary.listener.is_some());
        assert!(acquire_at(path.clone()).is_none());

        let (tx, rx) = mpsc::channel();
        primary.listen(move || {
            let _ = tx.send(());
        });
        notify_at(&path);
        rx.recv_timeout(Duration::from_secs(5))
            .expect("show request delivered");
        // The liveness probe from the refused acquire above did not count as a request.
        assert!(rx.recv_timeout(Duration::from_millis(200)).is_err());

        drop(primary);
        assert!(!path.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
