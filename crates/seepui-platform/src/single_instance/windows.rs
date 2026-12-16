//! Windows: a named mutex in the session's `Local\` namespace marks the first instance; an
//! auto-reset named event, created by that instance at once, carries the "show" request.

use windows::Win32::Foundation::{
    CloseHandle, ERROR_ACCESS_DENIED, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, WAIT_OBJECT_0,
};
use windows::Win32::System::Threading::{
    CreateEventW, CreateMutexW, EVENT_MODIFY_STATE, INFINITE, OpenEventW, SetEvent,
    WaitForSingleObject,
};
use windows::Win32::UI::WindowsAndMessaging::{ASFW_ANY, AllowSetForegroundWindow};
use windows::core::PCWSTR;

const MUTEX_NAME: &str = "Local\\SeePUI.SingleInstance";
const SHOW_EVENT_NAME: &str = "Local\\SeePUI.ShowSettings";

pub struct Guard {
    mutex: HANDLE,
    /// The show event, until `listen` hands it to the listener thread.
    show_event: Option<HANDLE>,
}

// The handles are plain kernel object handles, usable from any thread.
unsafe impl Send for Guard {}

impl Drop for Guard {
    fn drop(&mut self) {
        unsafe {
            if let Some(event) = self.show_event.take() {
                let _ = CloseHandle(event);
            }
            if !self.mutex.is_invalid() {
                let _ = CloseHandle(self.mutex);
            }
        }
    }
}

impl Guard {
    pub fn listen(&mut self, on_show: impl Fn() + Send + 'static) {
        let Some(event) = self.show_event.take() else {
            return;
        };
        // A raw handle value crosses to the thread, which owns the event from then on.
        let event_raw = event.0 as usize;
        let spawned = std::thread::Builder::new()
            .name("seepui-instance-listener".into())
            .spawn(move || {
                let event = HANDLE(event_raw as *mut _);
                while unsafe { WaitForSingleObject(event, INFINITE) } == WAIT_OBJECT_0 {
                    on_show();
                }
                unsafe {
                    let _ = CloseHandle(event);
                }
            });
        if spawned.is_err() {
            unsafe {
                let _ = CloseHandle(event);
            }
        }
    }
}

pub fn acquire() -> Option<Guard> {
    acquire_named(MUTEX_NAME, SHOW_EVENT_NAME)
}

pub fn notify_primary_show() {
    notify_named(SHOW_EVENT_NAME);
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// `Some` for the first instance, `None` when another process already holds `mutex_name`.
fn acquire_named(mutex_name: &str, event_name: &str) -> Option<Guard> {
    let mutex_w = wide(mutex_name);
    let mutex = match unsafe { CreateMutexW(None, false, PCWSTR(mutex_w.as_ptr())) } {
        Ok(handle) => handle,
        // The mutex exists but belongs to an instance at another integrity level (for example
        // one run as administrator): treat it as running rather than start a second tray.
        Err(err) if err.code() == ERROR_ACCESS_DENIED.to_hresult() => return None,
        // Any other failure: start anyway, without single-instance protection.
        Err(_) => {
            return Some(Guard {
                mutex: HANDLE::default(),
                show_event: None,
            });
        }
    };
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        unsafe {
            let _ = CloseHandle(mutex);
        }
        return None;
    }
    // Created now, not when the app starts listening, so a launch in between is not lost: the
    // event stays signaled until the listener waits on it.
    let event_w = wide(event_name);
    let show_event = unsafe { CreateEventW(None, false, false, PCWSTR(event_w.as_ptr())) }.ok();
    Some(Guard { mutex, show_event })
}

fn notify_named(event_name: &str) {
    let event_w = wide(event_name);
    if let Ok(event) = unsafe { OpenEventW(EVENT_MODIFY_STATE, false, PCWSTR(event_w.as_ptr())) } {
        unsafe {
            // This launch came from the user, so it may bring a window to the front; pass that on
            // so the running instance's Settings window is not left behind other windows.
            let _ = AllowSetForegroundWindow(ASFW_ANY);
            let _ = SetEvent(event);
            let _ = CloseHandle(event);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;
    use std::time::Duration;

    use super::*;

    #[test]
    fn second_acquire_is_refused_and_show_reaches_the_first() {
        let tag = format!("SeePUI.Test.{}", std::process::id());
        let mutex_name = format!("Local\\{tag}.Mutex");
        let event_name = format!("Local\\{tag}.Show");

        let mut primary = acquire_named(&mutex_name, &event_name).expect("first claim wins");
        assert!(acquire_named(&mutex_name, &event_name).is_none());

        // A request sent before the listener starts is kept by the event.
        notify_named(&event_name);
        let (tx, rx) = mpsc::channel();
        primary.listen(move || {
            let _ = tx.send(());
        });
        rx.recv_timeout(Duration::from_secs(5))
            .expect("show request delivered");

        notify_named(&event_name);
        rx.recv_timeout(Duration::from_secs(5))
            .expect("second show request delivered");

        drop(primary);
        assert!(acquire_named(&mutex_name, &event_name).is_some());
    }
}
