//! Native Save dialog that runs outside CPUI's per-window dialog plumbing (Windows & Linux).
//!
//! CPUI hands a dialog's result only to a frame of the window that opened it. While the Save
//! dialog is up the capture toolbar/overlay is hidden (`SW_HIDE` on Windows, `unmap_window` /
//! `hide_window` on Linux), and neither Windows nor Linux X11/Wayland repaints a hidden window,
//! so that frame never arrives. On Linux, passing an unmapped window handle to
//! `org.freedesktop.portal.FileChooser` or invoking Zenity 4 with the removed
//! `--confirm-overwrite` flag can also prevent the dialog from appearing at all.
//!
//! Running this blocking dialog on a worker thread with an empty parent handle and delivering the
//! result back to `App::update` through a channel avoids both failure modes cleanly.

use std::path::PathBuf;

/// Result of a native OS file/folder dialog run outside CPUI.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NativeDialogOutcome {
    /// User chose a target path.
    Chosen(PathBuf),
    /// User dismissed or cancelled the dialog.
    Cancelled,
    /// No OS file dialog backend (e.g. XDG Desktop Portal, `zenity`, `kdialog`, `yad`) is available.
    Unavailable,
}

#[cfg(target_os = "linux")]
pub use linux_impl::save_file_dialog_blocking;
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

    use super::NativeDialogOutcome;

    /// UTF-16 units available for the chosen path.
    const BUFFER: usize = 32 * 1024;

    /// Shows a blocking native Save dialog with no owner window and returns the chosen path, or
    /// `Cancelled` when the user cancels. Call it from a worker thread: it blocks until closed.
    pub fn save_file_dialog_blocking(
        default_name: &str,
        filter_name: &str,
        extensions: &[&str],
    ) -> NativeDialogOutcome {
        let mut buffer = vec![0u16; BUFFER];
        let name: Vec<u16> = default_name.encode_utf16().take(BUFFER - 1).collect();
        buffer[..name.len()].copy_from_slice(&name);
        let filter = filter_string(filter_name, extensions);
        let default_ext: Option<Vec<u16>> = extensions.first().map(|ext| wide(ext));

        let mut options = OPENFILENAMEW {
            lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
            lpstrFile: PWSTR(buffer.as_mut_ptr()),
            nMaxFile: BUFFER as u32,
            Flags: OFN_EXPLORER | OFN_NOCHANGEDIR | OFN_OVERWRITEPROMPT | OFN_PATHMUSTEXIST,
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
            return NativeDialogOutcome::Cancelled;
        }
        let len = buffer.iter().position(|&c| c == 0).unwrap_or(buffer.len());
        if len > 0 {
            NativeDialogOutcome::Chosen(PathBuf::from(OsString::from_wide(&buffer[..len])))
        } else {
            NativeDialogOutcome::Cancelled
        }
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

#[cfg(any(target_os = "linux", test))]
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
mod linux_impl {
    use std::ffi::{OsStr, OsString};
    use std::path::{Path, PathBuf};

    use super::NativeDialogOutcome;
    use crate::dbus_portal::{self, Body, Message, Writer};

    #[cfg(target_os = "linux")]
    const FILE_CHOOSER_IFACE: &str = "org.freedesktop.portal.FileChooser";
    #[cfg(target_os = "linux")]
    const PORTAL_STARTUP_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10);

    /// Shows a blocking native Linux Save dialog on a worker thread:
    /// 1. XDG Desktop Portal (`org.freedesktop.portal.FileChooser.SaveFile`) with an empty parent
    ///    handle (works on Wayland & X11 without requiring a mapped parent window).
    /// 2. Fallback to `zenity` (Zenity 3 & 4 compatible — omits the removed `--confirm-overwrite`),
    ///    `kdialog`, `yad`, or `qarma`.
    /// 3. Returns [`NativeDialogOutcome::Unavailable`] when no OS dialog backend exists so the app
    ///    can present its built-in CPUI file picker.
    #[cfg(target_os = "linux")]
    pub fn save_file_dialog_blocking(
        default_name: &str,
        filter_name: &str,
        extensions: &[&str],
    ) -> NativeDialogOutcome {
        let start_dir = default_start_dir();
        match try_portal_save(default_name, filter_name, extensions, start_dir.as_deref()) {
            NativeDialogOutcome::Chosen(path) => return NativeDialogOutcome::Chosen(path),
            NativeDialogOutcome::Cancelled => return NativeDialogOutcome::Cancelled,
            NativeDialogOutcome::Unavailable => {}
        }
        try_cli_dialogs(default_name, filter_name, extensions, start_dir.as_deref())
    }

    fn default_start_dir() -> Option<PathBuf> {
        if let Some(pic) = std::env::var_os("XDG_PICTURES_DIR") {
            let p = PathBuf::from(pic);
            if p.is_dir() {
                return Some(p);
            }
        }
        let home = PathBuf::from(std::env::var_os("HOME")?);
        let pictures = home.join("Pictures");
        if pictures.is_dir() {
            Some(pictures)
        } else if home.is_dir() {
            Some(home)
        } else {
            None
        }
    }

    fn case_insensitive_glob(ext: &str) -> String {
        let mut out = String::from("*.");
        for c in ext.chars() {
            let lo = c.to_ascii_lowercase();
            let up = c.to_ascii_uppercase();
            if lo != up {
                out.extend(['[', lo, up, ']']);
            } else {
                out.push(c);
            }
        }
        out
    }

    fn build_portal_save_body(
        handle_token: &str,
        default_name: &str,
        filter_name: &str,
        extensions: &[&str],
        start_dir: Option<&Path>,
    ) -> Writer {
        let mut body = Writer::default();
        body.string(""); // parent_window: empty so hidden/unmapped capture windows never block portal
        body.string("Save Screenshot");
        body.array(8, |opts| {
            opts.entry("handle_token", "s", |w| w.string(handle_token));
            if !default_name.is_empty() {
                opts.entry("current_name", "s", |w| w.string(default_name));
            }
            if let Some(dir) = start_dir {
                #[cfg(unix)]
                {
                    use std::os::unix::ffi::OsStrExt;
                    let mut folder = dir.as_os_str().as_bytes().to_vec();
                    folder.push(0);
                    opts.entry("current_folder", "ay", |w| w.bytes(&folder));
                }
                #[cfg(not(unix))]
                {
                    let mut folder = dir.to_string_lossy().as_bytes().to_vec();
                    folder.push(0);
                    opts.entry("current_folder", "ay", |w| w.bytes(&folder));
                }
            }
            if !extensions.is_empty() {
                opts.entry("filters", "a(sa(us))", |w| {
                    w.array(8, |arr| {
                        arr.structure(|s| {
                            s.string(filter_name);
                            s.array(8, |patterns| {
                                for ext in extensions {
                                    patterns.structure(|pat| {
                                        pat.u32(0); // glob pattern
                                        pat.string(&case_insensitive_glob(ext));
                                    });
                                }
                            });
                        });
                    });
                });
            }
        });
        body
    }

    fn parse_portal_response(message: &Message) -> NativeDialogOutcome {
        let mut body = Body::new(&message.body, message.big);
        match body.u32() {
            Some(0) => {}
            Some(1) => return NativeDialogOutcome::Cancelled,
            _ => return NativeDialogOutcome::Unavailable,
        }
        let mut chosen: Option<PathBuf> = None;
        let ok = body.entries(|b, key, sig| {
            if (key, sig) != ("uris", "as") {
                return b.skip(sig);
            }
            let end = b.array(4)?;
            while b.before(end) {
                let uri = b.string()?;
                if chosen.is_none()
                    && let Some(raw_bytes) = dbus_portal::file_uri_to_path_bytes(uri)
                {
                    #[cfg(unix)]
                    {
                        use std::os::unix::ffi::OsStringExt;
                        chosen = Some(PathBuf::from(OsString::from_vec(raw_bytes)));
                    }
                    #[cfg(not(unix))]
                    {
                        chosen = Some(PathBuf::from(String::from_utf8_lossy(&raw_bytes).into_owned()));
                    }
                }
            }
            Some(())
        });
        if ok.is_none() {
            return NativeDialogOutcome::Unavailable;
        }
        match chosen {
            Some(p) => NativeDialogOutcome::Chosen(p),
            None => NativeDialogOutcome::Cancelled,
        }
    }

    #[cfg(target_os = "linux")]
    fn try_portal_save(
        default_name: &str,
        filter_name: &str,
        extensions: &[&str],
        start_dir: Option<&Path>,
    ) -> NativeDialogOutcome {
        // First try with start folder & format filters; if a strict/older portal rejects those
        // options with a D-Bus Error, retry once with only `current_name`.
        match try_portal_save_once(default_name, filter_name, extensions, start_dir) {
            NativeDialogOutcome::Unavailable if start_dir.is_some() || !extensions.is_empty() => {
                try_portal_save_once(default_name, "", &[], None)
            }
            other => other,
        }
    }

    #[cfg(target_os = "linux")]
    fn try_portal_save_once(
        default_name: &str,
        filter_name: &str,
        extensions: &[&str],
        start_dir: Option<&Path>,
    ) -> NativeDialogOutcome {
        use std::io::Write;
        use crate::dbus_portal::{Kind, PORTAL_DEST, PORTAL_PATH, PORTAL_REQUEST_IFACE};

        let Some(mut bus) = dbus_portal::connect_session_bus() else {
            return NativeDialogOutcome::Unavailable;
        };
        let Some(unique_name) = dbus_portal::hello(&mut bus) else {
            return NativeDialogOutcome::Unavailable;
        };
        let sender_seg = dbus_portal::sender_path_segment(&unique_name);
        let handle_token = dbus_portal::next_token("seepui_save");
        let mut request_path = format!("{PORTAL_PATH}/request/{sender_seg}/{handle_token}");
        let watch = |bus: &mut std::os::unix::net::UnixStream, serial: u32, path: &str| {
            let rule = format!(
                "type='signal',sender='{PORTAL_DEST}',interface='{PORTAL_REQUEST_IFACE}',member='Response',path='{path}'"
            );
            dbus_portal::add_match(bus, serial, &rule)
        };
        if watch(&mut bus, 2, &request_path).is_none() {
            return NativeDialogOutcome::Unavailable;
        }

        let body = build_portal_save_body(
            &handle_token,
            default_name,
            filter_name,
            extensions,
            start_dir,
        );
        let msg = dbus_portal::call(
            3,
            PORTAL_DEST,
            PORTAL_PATH,
            FILE_CHOOSER_IFACE,
            "SaveFile",
            "ssa{sv}",
            body,
        );
        if bus.write_all(&msg).is_err() {
            return NativeDialogOutcome::Unavailable;
        }
        if bus.set_read_timeout(Some(PORTAL_STARTUP_TIMEOUT)).is_err() {
            return NativeDialogOutcome::Unavailable;
        }

        let mut portal_sender: Option<String> = None;
        loop {
            let Some(reply) = Message::read(&mut bus) else {
                return NativeDialogOutcome::Unavailable;
            };
            match reply.kind {
                Kind::Error if reply.reply_to == Some(3) => return NativeDialogOutcome::Unavailable,
                Kind::Return if reply.reply_to == Some(3) => {
                    portal_sender = reply.sender.clone();
                    let returned_path = Body::new(&reply.body, reply.big)
                        .string()
                        .map(str::to_owned);
                    let Some(path) = returned_path else {
                        return NativeDialogOutcome::Unavailable;
                    };
                    if path != request_path && watch(&mut bus, 4, &path).is_none() {
                        return NativeDialogOutcome::Unavailable;
                    }
                    request_path = path;
                    if bus.set_read_timeout(None).is_err() {
                        return NativeDialogOutcome::Unavailable;
                    }
                }
                Kind::Signal
                    if reply.member.as_deref() == Some("Response")
                        && reply.path.as_deref() == Some(request_path.as_str())
                        && portal_sender
                            .as_ref()
                            .is_none_or(|s| reply.sender.as_ref() == Some(s)) =>
                {
                    return parse_portal_response(&reply);
                }
                _ => {}
            }
        }
    }

    fn option_arg(flag: &str, value: impl AsRef<OsStr>) -> OsString {
        let mut arg = OsString::from(flag);
        arg.push("=");
        arg.push(value);
        arg
    }

    fn start_path_arg(default_name: &str, start_dir: Option<&Path>) -> OsString {
        match start_dir {
            Some(dir) => dir.join(default_name).into_os_string(),
            None => OsString::from(default_name),
        }
    }

    /// Zenity 3 & 4 compatible `--file-selection --save` arguments (intentionally omits
    /// `--confirm-overwrite`, which Zenity 4 removed and rejects as an unknown option).
    fn zenity_save_args(
        default_name: &str,
        filter_name: &str,
        extensions: &[&str],
        start_dir: Option<&Path>,
    ) -> Vec<OsString> {
        let mut args: Vec<OsString> = vec![
            "--file-selection".into(),
            "--save".into(),
            "--title=Save Screenshot".into(),
            option_arg("--filename", start_path_arg(default_name, start_dir)),
        ];
        if !extensions.is_empty() {
            let patterns: Vec<String> = extensions.iter().map(|e| format!("*.{e}")).collect();
            let filter_val = format!("{filter_name} | {}", patterns.join(" "));
            args.push(option_arg("--file-filter", filter_val));
        }
        args
    }

    fn kdialog_save_args(
        default_name: &str,
        filter_name: &str,
        extensions: &[&str],
        start_dir: Option<&Path>,
    ) -> Vec<OsString> {
        let mut args: Vec<OsString> = vec![
            "--title".into(),
            "Save Screenshot".into(),
            "--getsavefilename".into(),
            start_path_arg(default_name, start_dir),
        ];
        if !extensions.is_empty() {
            let patterns: Vec<String> = extensions.iter().map(|e| format!("*.{e}")).collect();
            args.push(format!("{}|{filter_name}", patterns.join(" ")).into());
        }
        args
    }

    fn yad_save_args(
        default_name: &str,
        filter_name: &str,
        extensions: &[&str],
        start_dir: Option<&Path>,
    ) -> Vec<OsString> {
        let mut args: Vec<OsString> = vec![
            "--file".into(),
            "--save".into(),
            "--confirm-overwrite".into(),
            "--title=Save Screenshot".into(),
            option_arg("--filename", start_path_arg(default_name, start_dir)),
        ];
        if !extensions.is_empty() {
            let patterns: Vec<String> = extensions.iter().map(|e| format!("*.{e}")).collect();
            let filter_val = format!("{filter_name} | {}", patterns.join(" "));
            args.push(option_arg("--file-filter", filter_val));
        }
        args
    }

    fn parse_cli_output_path(stdout: &[u8]) -> Option<PathBuf> {
        let line = stdout.split(|&b| b == b'\n').find(|l| !l.is_empty())?;
        #[cfg(unix)]
        {
            use std::os::unix::ffi::OsStrExt;
            Some(PathBuf::from(OsStr::from_bytes(line)))
        }
        #[cfg(not(unix))]
        {
            Some(PathBuf::from(String::from_utf8_lossy(line).into_owned()))
        }
    }

    #[cfg(target_os = "linux")]
    fn try_cli_dialogs(
        default_name: &str,
        filter_name: &str,
        extensions: &[&str],
        start_dir: Option<&Path>,
    ) -> NativeDialogOutcome {
        use std::process::Command;

        let is_kde = std::env::var("XDG_CURRENT_DESKTOP")
            .is_ok_and(|d| d.to_ascii_lowercase().contains("kde"));
        let zenity_args = zenity_save_args(default_name, filter_name, extensions, start_dir);
        let kdialog_args = kdialog_save_args(default_name, filter_name, extensions, start_dir);
        let yad_args = yad_save_args(default_name, filter_name, extensions, start_dir);
        let qarma_args = zenity_args.clone();

        let candidates: Vec<(&str, Vec<OsString>)> = if is_kde {
            vec![
                ("kdialog", kdialog_args),
                ("zenity", zenity_args),
                ("yad", yad_args),
                ("qarma", qarma_args),
            ]
        } else {
            vec![
                ("zenity", zenity_args),
                ("kdialog", kdialog_args),
                ("yad", yad_args),
                ("qarma", qarma_args),
            ]
        };

        let in_appimage = std::env::var_os("APPIMAGE").is_some();
        for (program, args) in candidates {
            let mut cmd = Command::new(program);
            cmd.args(&args);
            if in_appimage {
                // Prevent AppImage-bundled libraries from breaking host zenity/kdialog/yad.
                for var in [
                    "LD_LIBRARY_PATH",
                    "GTK_PATH",
                    "GIO_MODULE_DIR",
                    "GSETTINGS_SCHEMA_DIR",
                    "QT_PLUGIN_PATH",
                ] {
                    cmd.env_remove(var);
                }
            }
            match cmd.output() {
                Ok(out) if out.status.success() => {
                    return match parse_cli_output_path(&out.stdout) {
                        Some(p) => NativeDialogOutcome::Chosen(p),
                        None => NativeDialogOutcome::Cancelled,
                    };
                }
                Ok(out) if out.status.code() == Some(1) => {
                    // Zenity/kdialog exit with code 1 on user Cancel, but some CLI tools also
                    // exit with code 1 when an option is invalid; only treat as Cancel when stderr
                    // does not look like an option/display failure.
                    let stderr = String::from_utf8_lossy(&out.stderr).to_ascii_lowercase();
                    if !stderr.contains("option") && !stderr.contains("cannot open display") {
                        return NativeDialogOutcome::Cancelled;
                    }
                }
                _ => {}
            }
        }
        NativeDialogOutcome::Unavailable
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use crate::dbus_portal::{Kind, Message};

        #[test]
        fn zenity_args_omit_removed_confirm_overwrite_flag() {
            let args = zenity_save_args(
                "shot.png",
                "PNG",
                &["png"],
                Some(Path::new("/home/user/Pictures")),
            );
            let strs: Vec<String> = args
                .iter()
                .map(|a| a.to_string_lossy().into_owned())
                .collect();
            assert!(strs.contains(&"--file-selection".to_owned()));
            assert!(strs.contains(&"--save".to_owned()));
            assert!(!strs.iter().any(|s| s.contains("confirm-overwrite")));
            assert!(strs.contains(&"--filename=/home/user/Pictures/shot.png".to_owned()));
            assert!(strs.contains(&"--file-filter=PNG | *.png".to_owned()));
        }

        #[test]
        fn parses_portal_save_responses() {
            let make_response = |code: u32, uris: &[&str]| {
                let mut w = Writer::default();
                w.u32(code);
                w.array(8, |dict| {
                    if !uris.is_empty() {
                        dict.entry("uris", "as", |v| {
                            v.array(4, |arr| {
                                for u in uris {
                                    arr.string(u);
                                }
                            });
                        });
                    }
                });
                Message {
                    kind: Kind::Signal,
                    big: false,
                    reply_to: None,
                    path: None,
                    interface: None,
                    member: Some("Response".into()),
                    sender: None,
                    body: w.into_bytes(),
                }
            };

            let chosen = parse_portal_response(&make_response(
                0,
                &["file:///home/user/My%20Shots/%E6%88%AA%E5%9B%BE.png"],
            ));
            assert_eq!(
                chosen,
                NativeDialogOutcome::Chosen(PathBuf::from("/home/user/My Shots/截图.png"))
            );
            assert_eq!(
                parse_portal_response(&make_response(1, &[])),
                NativeDialogOutcome::Cancelled
            );
            assert_eq!(
                parse_portal_response(&make_response(2, &[])),
                NativeDialogOutcome::Unavailable
            );
        }

        #[test]
        fn builds_valid_portal_save_body() {
            let body = build_portal_save_body(
                "seepui_save_1",
                "SeePUI-2026.png",
                "PNG Image",
                &["png"],
                Some(Path::new("/tmp")),
            );
            let bytes = body.into_bytes();
            let mut reader = Body::new(&bytes, false);
            assert_eq!(reader.string(), Some(""));
            assert_eq!(reader.string(), Some("Save Screenshot"));
            let mut seen_name = None;
            reader
                .entries(|b, k, sig| {
                    if k == "current_name" && sig == "s" {
                        seen_name = b.string().map(str::to_owned);
                        Some(())
                    } else {
                        b.skip(sig)
                    }
                })
                .expect("valid options dict");
            assert_eq!(seen_name.as_deref(), Some("SeePUI-2026.png"));
        }
    }
}
