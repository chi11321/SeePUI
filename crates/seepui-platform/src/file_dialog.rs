//! Native Save dialog that runs outside CPUI's per-window dialog plumbing (Windows only).
//!
//! CPUI hands a dialog's result only to a frame of the window that opened it. While the Save
//! dialog is up the capture toolbar is hidden with `SW_HIDE`, and Windows sends no `WM_PAINT` to a
//! hidden window, so that frame never comes: the file is never written and the capture session
//! never ends. On Windows the app therefore runs this blocking dialog on a worker thread and passes
//! the result back to `App::update` through a channel. macOS and Linux keep CPUI's dialog.

#[cfg(target_os = "windows")]
pub use windows_impl::save_file_dialog_blocking;

#[cfg(target_os = "windows")]
mod windows_impl {
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt;
    use std::path::PathBuf;

    use windows::Win32::UI::Controls::Dialogs::{
        GetSaveFileNameW, OFN_EXPLORER, OFN_NOCHANGEDIR, OFN_OVERWRITEPROMPT, OFN_PATHMUSTEXIST,
        OPENFILENAMEW,
    };
    use windows::core::{PCWSTR, PWSTR};

    /// UTF-16 units available for the chosen path.
    const BUFFER: usize = 32 * 1024;

    /// Shows a blocking native Save dialog with no owner window and returns the chosen path, or
    /// `None` when the user cancels or the dialog fails. Call it from a worker thread: it blocks
    /// until the dialog closes.
    pub fn save_file_dialog_blocking(
        default_name: &str,
        filter_name: &str,
        extensions: &[&str],
    ) -> Option<PathBuf> {
        let mut buffer = vec![0u16; BUFFER];
        let name: Vec<u16> = default_name.encode_utf16().take(BUFFER - 1).collect();
        buffer[..name.len()].copy_from_slice(&name);
        let filter = filter_string(filter_name, extensions);
        let default_ext: Option<Vec<u16>> = extensions.first().map(|ext| wide(ext));

        let mut options = OPENFILENAMEW {
            lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
            lpstrFile: PWSTR(buffer.as_mut_ptr()),
            nMaxFile: BUFFER as u32,
            Flags: OFN_EXPLORER | OFN_NOCHANGEDIR | OFN_PATHMUSTEXIST | OFN_OVERWRITEPROMPT,
            ..Default::default()
        };
        if let Some(filter) = filter.as_ref() {
            options.lpstrFilter = PCWSTR(filter.as_ptr());
            options.nFilterIndex = 1;
        }
        if let Some(ext) = default_ext.as_ref() {
            // Appends the format's extension when the user types a bare name, so the overwrite
            // prompt checks the file that will actually be written.
            options.lpstrDefExt = PCWSTR(ext.as_ptr());
        }

        // SAFETY: `options` is a fully initialized `OPENFILENAMEW` with its true size. `buffer`,
        // `filter` and `default_ext` are NUL-terminated UTF-16 that outlive the blocking call, and
        // `nMaxFile` is `buffer`'s real length.
        let chosen = unsafe { GetSaveFileNameW(&mut options) }.as_bool();
        if !chosen {
            return None;
        }
        let len = buffer.iter().position(|&c| c == 0).unwrap_or(buffer.len());
        (len > 0).then(|| PathBuf::from(OsString::from_wide(&buffer[..len])))
    }

    /// NUL-terminated UTF-16.
    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }

    /// `name (*.a;*.b)\0*.a;*.b\0\0`, or `None` without extensions.
    fn filter_string(name: &str, extensions: &[&str]) -> Option<Vec<u16>> {
        if extensions.is_empty() {
            return None;
        }
        let patterns = extensions
            .iter()
            .map(|ext| format!("*.{ext}"))
            .collect::<Vec<_>>()
            .join(";");
        Some(
            format!("{name} ({patterns})\0{patterns}\0\0")
                .encode_utf16()
                .collect(),
        )
    }

    #[cfg(test)]
    mod tests {
        use super::filter_string;

        #[test]
        fn filter_string_is_double_nul_terminated() {
            let filter = filter_string("JPEG", &["jpg", "jpeg"]).expect("filter");
            let text = String::from_utf16(&filter).expect("utf16");
            assert_eq!(text, "JPEG (*.jpg;*.jpeg)\0*.jpg;*.jpeg\0\0");
            assert!(filter_string("PNG", &[]).is_none());
        }
    }
}
