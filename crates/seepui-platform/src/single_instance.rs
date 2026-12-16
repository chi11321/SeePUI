//! One SeePUI per user session.
//!
//! A second launch hands over to the running instance, which opens its Settings window, then
//! exits, so two copies never fight over the global hotkeys and the tray.
//!
//! - **Windows** (`single_instance/windows.rs`): a named mutex in the session's `Local\`
//!   namespace decides who is first; an auto-reset named event carries the "show" request.
//! - **Linux** (`single_instance/linux.rs`): a Unix socket in `$XDG_RUNTIME_DIR` is both the lock
//!   and the channel; a socket file left behind by a crash is detected and replaced.
//! - **macOS** (`single_instance/macos.rs`): nothing to do. Opening the app bundle again only
//!   reopens the running copy (LaunchServices), which SeePUI handles as `reopened()`. Running the
//!   executable inside the bundle directly is not guarded.
//!
//! Debug and release builds share the lock, so `cargo run` hands over to a release build that is
//! already running in the tray.

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
use macos as imp;

#[cfg(target_os = "windows")]
mod windows;
#[cfg(target_os = "windows")]
use windows as imp;

#[cfg(all(unix, not(target_os = "macos")))]
mod linux;
#[cfg(all(unix, not(target_os = "macos")))]
use linux as imp;

/// What this process is, decided by [`acquire`].
pub enum InstanceRole {
    /// The first instance. Keep the guard for the life of the process.
    Primary(InstanceGuard),
    /// Another instance is already running.
    Secondary,
}

/// Held by the first instance; dropping it gives up the claim.
pub struct InstanceGuard(imp::Guard);

impl InstanceGuard {
    /// Calls `on_show` on the background thread `seepui-instance-listener` each time a later launch
    /// asks this instance to show itself. Only the first call starts the thread.
    pub fn listen(&mut self, on_show: impl Fn() + Send + 'static) {
        self.0.listen(on_show);
    }
}

/// Claims the single-instance slot for this user session. Anything unexpected (no runtime
/// directory, a failing system call) counts as [`InstanceRole::Primary`], so SeePUI always starts.
pub fn acquire() -> InstanceRole {
    match imp::acquire() {
        Some(guard) => InstanceRole::Primary(InstanceGuard(guard)),
        None => InstanceRole::Secondary,
    }
}

/// Asks the running instance to open its Settings window. Does nothing if it cannot be reached.
pub fn notify_primary_show() {
    imp::notify_primary_show();
}
