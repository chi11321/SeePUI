use std::ffi::c_void;
use std::io::{Read, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use objc2::encode::{Encoding, RefEncode};
use objc2::rc::{Retained, autoreleasepool};
use objc2::runtime::{AnyClass, AnyObject, Bool};
use objc2::{msg_send, sel};
use objc2_foundation::{NSArray, NSRect, NSString};
use seepui_core::{NormalizedRect, RgbaImage};
use serde::{Deserialize, Serialize};

use crate::engine::{OcrBackendKind, OcrEngine, OcrError, OcrOptions, Result};
use crate::model::{OcrLine, OcrResult};

/// CLI flag passed when self-spawning the short-lived headless Apple Vision OCR helper process.
///
/// Running `VNRecognizeTextRequest` out-of-process guarantees that Apple's `Vision.framework` /
/// `Espresso` / `ANE` / `Metal` neural-engine singletons (~60-160 MB of permanent RSS and purgeable
/// `IOSurface` allocations that macOS never unloads from a live process) are completely reclaimed by
/// the kernel as soon as the helper exits.
pub const APPLE_VISION_WORKER_ARG: &str = "--apple-vision-ocr-worker";

/// Idle timeout after which the headless Vision worker exits automatically so background RSS drops to 0.
const WORKER_IDLE_TIMEOUT_MS: i32 = 20_000;
/// Maximum JSON header size accepted by the worker protocol (64 KiB).
const MAX_PROTOCOL_HEADER_BYTES: usize = 64 * 1024;
/// Maximum response JSON size accepted by the parent (16 MiB).
const MAX_PROTOCOL_RESPONSE_BYTES: usize = 16 * 1024 * 1024;
/// Maximum RGBA payload accepted by the worker (256 MiB, ~67 MP).
const MAX_PROTOCOL_IMAGE_BYTES: usize = 256 * 1024 * 1024;

const K_CG_IMAGE_ALPHA_NONE_SKIP_LAST: u32 = 5;
const K_CG_RENDERING_INTENT_DEFAULT: i32 = 0;
const VN_RECOGNITION_LEVEL_ACCURATE: isize = 0;
const VN_RECOGNITION_LEVEL_FAST: isize = 1;

const POLLIN: i16 = 0x0001;
const POLLERR: i16 = 0x0008;
const POLLHUP: i16 = 0x0010;
const POLLNVAL: i16 = 0x0020;

#[repr(C)]
struct PollFd {
    fd: i32,
    events: i16,
    revents: i16,
}

unsafe extern "C" {
    fn poll(fds: *mut PollFd, nfds: u32, timeout: i32) -> i32;
}

/// Opaque CoreGraphics `CGImage` struct carrying the exact Objective-C type encoding `^{CGImage=}`
/// expected by `-[VNImageRequestHandler initWithCGImage:options:]`.
#[repr(C)]
struct CGImage {
    _private: [u8; 0],
}

unsafe impl RefEncode for CGImage {
    const ENCODING_REF: Encoding = Encoding::Pointer(&Encoding::Struct("CGImage", &[]));
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFDataCreate(allocator: *const c_void, bytes: *const u8, length: isize) -> *const c_void;
    fn CFRelease(cf: *const c_void);
}

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGColorSpaceCreateDeviceRGB() -> *mut c_void;
    fn CGColorSpaceRelease(space: *mut c_void);
    fn CGDataProviderCreateWithCFData(data: *const c_void) -> *mut c_void;
    fn CGDataProviderRelease(provider: *mut c_void);
    fn CGImageCreate(
        width: usize,
        height: usize,
        bits_per_component: usize,
        bits_per_pixel: usize,
        bytes_per_row: usize,
        space: *mut c_void,
        bitmap_info: u32,
        provider: *mut c_void,
        decode: *const f64,
        should_interpolate: bool,
        intent: i32,
    ) -> *mut CGImage;
    fn CGImageRelease(image: *mut CGImage);
}

#[link(name = "Vision", kind = "framework")]
unsafe extern "C" {}

struct OwnedCgImage(*mut CGImage);

impl Drop for OwnedCgImage {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { CGImageRelease(self.0) };
        }
    }
}

fn create_cg_image(image: &RgbaImage) -> Result<OwnedCgImage> {
    let w = image.width() as usize;
    let h = image.height() as usize;
    if w == 0 || h == 0 {
        return Err(OcrError::InferenceFailed("empty image for OCR".into()));
    }
    let bytes = image.as_bytes();
    let expected = w.saturating_mul(h).saturating_mul(4);
    if bytes.len() < expected {
        return Err(OcrError::InferenceFailed(
            "invalid RGBA buffer length for OCR".into(),
        ));
    }

    unsafe {
        let cf_data = CFDataCreate(std::ptr::null(), bytes.as_ptr(), expected as isize);
        if cf_data.is_null() {
            return Err(OcrError::InferenceFailed(
                "CFDataCreate failed for OCR image".into(),
            ));
        }
        let provider = CGDataProviderCreateWithCFData(cf_data);
        CFRelease(cf_data);
        if provider.is_null() {
            return Err(OcrError::InferenceFailed(
                "CGDataProviderCreateWithCFData failed".into(),
            ));
        }
        let color_space = CGColorSpaceCreateDeviceRGB();
        if color_space.is_null() {
            CGDataProviderRelease(provider);
            return Err(OcrError::InferenceFailed(
                "CGColorSpaceCreateDeviceRGB failed".into(),
            ));
        }

        let cg_img = CGImageCreate(
            w,
            h,
            8,
            32,
            w * 4,
            color_space,
            K_CG_IMAGE_ALPHA_NONE_SKIP_LAST,
            provider,
            std::ptr::null(),
            true,
            K_CG_RENDERING_INTENT_DEFAULT,
        );
        CGColorSpaceRelease(color_space);
        CGDataProviderRelease(provider);

        if cg_img.is_null() {
            return Err(OcrError::InferenceFailed("CGImageCreate failed".into()));
        }
        Ok(OwnedCgImage(cg_img))
    }
}

/// Runs Apple Vision `VNRecognizeTextRequest` directly inside the current process.
pub fn recognize_in_process(image: &RgbaImage, options: &OcrOptions) -> Result<OcrResult> {
    let w = image.width();
    let h = image.height();
    if w == 0 || h == 0 {
        return Ok(OcrResult {
            image_width: w,
            image_height: h,
            backend: OcrBackendKind::AppleVision,
            lines: Vec::new(),
        });
    }

    let cg_image = create_cg_image(image)?;

    autoreleasepool(|_| {
        let req_cls = AnyClass::get(c"VNRecognizeTextRequest").ok_or_else(|| {
            OcrError::BackendUnavailable(
                "Vision.framework VNRecognizeTextRequest unavailable".into(),
            )
        })?;
        let handler_cls = AnyClass::get(c"VNImageRequestHandler").ok_or_else(|| {
            OcrError::BackendUnavailable(
                "Vision.framework VNImageRequestHandler unavailable".into(),
            )
        })?;
        let dict_cls = AnyClass::get(c"NSDictionary").ok_or_else(|| {
            OcrError::BackendUnavailable("Foundation NSDictionary unavailable".into())
        })?;

        let req: Retained<AnyObject> = unsafe {
            let alloc: *mut AnyObject = msg_send![req_cls, alloc];
            let raw: *mut AnyObject = msg_send![alloc, init];
            Retained::from_raw(raw).ok_or_else(|| {
                OcrError::InferenceFailed("failed to initialize VNRecognizeTextRequest".into())
            })?
        };

        unsafe {
            let level = if options.accurate {
                VN_RECOGNITION_LEVEL_ACCURATE
            } else {
                VN_RECOGNITION_LEVEL_FAST
            };
            let _: () = msg_send![&*req, setRecognitionLevel: level];
            let _: () = msg_send![&*req, setUsesLanguageCorrection: Bool::YES];

            let supports_auto_lang: Bool =
                msg_send![&*req, respondsToSelector: sel!(setAutomaticallyDetectsLanguage:)];
            if supports_auto_lang.as_bool() {
                let _: () = msg_send![&*req, setAutomaticallyDetectsLanguage: Bool::YES];
            }

            if !options.languages.is_empty() {
                let ns_langs: Vec<Retained<NSString>> = options
                    .languages
                    .iter()
                    .map(|s| s.trim())
                    .filter(|s| !s.is_empty())
                    .map(NSString::from_str)
                    .collect();
                if !ns_langs.is_empty() {
                    let refs: Vec<&NSString> = ns_langs.iter().map(|s| &**s).collect();
                    let arr = NSArray::from_slice(&refs);
                    let _: () = msg_send![&*req, setRecognitionLanguages: &*arr];
                }
            }
        }

        let handler: Retained<AnyObject> = unsafe {
            let empty_opts: Retained<AnyObject> = msg_send![dict_cls, dictionary];
            let alloc: *mut AnyObject = msg_send![handler_cls, alloc];
            let raw: *mut AnyObject = msg_send![alloc, initWithCGImage: cg_image.0 as *const CGImage, options: &*empty_opts];
            Retained::from_raw(raw).ok_or_else(|| {
                OcrError::InferenceFailed("failed to initialize VNImageRequestHandler".into())
            })?
        };

        let req_arr = NSArray::from_slice(&[&*req]);
        let mut err_ptr: *mut AnyObject = std::ptr::null_mut();
        let performed: Bool =
            unsafe { msg_send![&*handler, performRequests: &*req_arr, error: &mut err_ptr] };
        if !performed.as_bool() {
            let msg = if !err_ptr.is_null() {
                let desc: Option<Retained<NSString>> =
                    unsafe { msg_send![err_ptr, localizedDescription] };
                desc.map(|s| s.to_string())
                    .unwrap_or_else(|| "VNImageRequestHandler failed".into())
            } else {
                "VNImageRequestHandler failed".into()
            };
            return Err(OcrError::InferenceFailed(msg));
        }

        let mut lines = Vec::new();
        let results: Option<Retained<NSArray<AnyObject>>> =
            unsafe { msg_send![&*req, results] };
        if let Some(obs_array) = results {
            let count = obs_array.len();
            lines.reserve(count);
            for idx in 0..count {
                let obs = obs_array.objectAtIndex(idx);
                let candidates: Option<Retained<NSArray<AnyObject>>> =
                    unsafe { msg_send![&*obs, topCandidates: 1usize] };
                let Some(cands) = candidates else {
                    continue;
                };
                if cands.is_empty() {
                    continue;
                }
                let top = cands.objectAtIndex(0);
                let text_ns: Option<Retained<NSString>> = unsafe { msg_send![&*top, string] };
                let Some(text_str) = text_ns.map(|s| s.to_string()) else {
                    continue;
                };
                let trimmed = text_str.trim();
                if trimmed.is_empty() {
                    continue;
                }
                let confidence: f32 = unsafe { msg_send![&*top, confidence] };
                let bbox: NSRect = unsafe { msg_send![&*obs, boundingBox] };
                let rect = NormalizedRect::from_bottom_left(
                    bbox.origin.x as f32,
                    bbox.origin.y as f32,
                    bbox.size.width as f32,
                    bbox.size.height as f32,
                )
                .to_pixel_rect(w, h);
                lines.push(OcrLine::from_rect(trimmed.to_owned(), rect, confidence));
            }
        }

        crate::model::sort_lines_reading_order(&mut lines);

        Ok(OcrResult {
            image_width: w,
            image_height: h,
            backend: OcrBackendKind::AppleVision,
            lines,
        })
    })
}

#[derive(Debug, Serialize, Deserialize)]
struct WorkerRequestHeader {
    width: u32,
    height: u32,
    accurate: bool,
    languages: Vec<String>,
}

#[derive(Debug, Serialize, Deserialize)]
struct WorkerResponse {
    ok: Option<OcrResult>,
    err: Option<String>,
}

fn write_worker_request(
    writer: &mut impl Write,
    image: &RgbaImage,
    options: &OcrOptions,
) -> std::io::Result<()> {
    let header = WorkerRequestHeader {
        width: image.width(),
        height: image.height(),
        accurate: options.accurate,
        languages: options.languages.clone(),
    };
    let header_bytes = serde_json::to_vec(&header)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    let header_len = u32::try_from(header_bytes.len())
        .map_err(|_| std::io::Error::new(std::io::ErrorKind::InvalidData, "header too large"))?;
    writer.write_all(&header_len.to_le_bytes())?;
    writer.write_all(&header_bytes)?;
    writer.write_all(image.as_bytes())?;
    writer.flush()
}

fn read_worker_request(reader: &mut impl Read) -> std::io::Result<Option<(RgbaImage, OcrOptions)>> {
    let mut len_buf = [0u8; 4];
    match reader.read_exact(&mut len_buf) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => return Ok(None),
        Err(e) => return Err(e),
    }
    let header_len = u32::from_le_bytes(len_buf) as usize;
    if header_len == 0 {
        return Ok(None);
    }
    if header_len > MAX_PROTOCOL_HEADER_BYTES {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "OCR worker header exceeds limit",
        ));
    }
    let mut header_bytes = vec![0u8; header_len];
    reader.read_exact(&mut header_bytes)?;
    let header: WorkerRequestHeader = serde_json::from_slice(&header_bytes)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;

    let pixel_len = (header.width as usize)
        .checked_mul(header.height as usize)
        .and_then(|n| n.checked_mul(4))
        .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::InvalidData, "image overflow"))?;
    if pixel_len > MAX_PROTOCOL_IMAGE_BYTES {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "OCR worker image exceeds limit",
        ));
    }
    let mut pixels = vec![0u8; pixel_len];
    reader.read_exact(&mut pixels)?;
    let image = RgbaImage::from_raw(header.width, header.height, pixels)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e.to_string()))?;
    let options = OcrOptions {
        languages: header.languages,
        accurate: header.accurate,
        model_dir: None,
    };
    Ok(Some((image, options)))
}

fn write_worker_response(writer: &mut impl Write, resp: &WorkerResponse) -> std::io::Result<()> {
    let body = serde_json::to_vec(resp)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    let len = u32::try_from(body.len())
        .map_err(|_| std::io::Error::new(std::io::ErrorKind::InvalidData, "response too large"))?;
    writer.write_all(&len.to_le_bytes())?;
    writer.write_all(&body)?;
    writer.flush()
}

fn read_worker_response(reader: &mut impl Read) -> std::io::Result<WorkerResponse> {
    let mut len_buf = [0u8; 4];
    reader.read_exact(&mut len_buf)?;
    let len = u32::from_le_bytes(len_buf) as usize;
    if len == 0 || len > MAX_PROTOCOL_RESPONSE_BYTES {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "invalid OCR worker response length",
        ));
    }
    let mut body = vec![0u8; len];
    reader.read_exact(&mut body)?;
    serde_json::from_slice(&body)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))
}

/// Waits up to `timeout_ms` for stdin (fd 0) to become readable. Returns `true` if data is ready,
/// or `false` on idle timeout / EOF / fatal error.
fn wait_stdin_ready(timeout_ms: i32) -> bool {
    loop {
        let mut pfd = PollFd {
            fd: 0,
            events: POLLIN,
            revents: 0,
        };
        let rc = unsafe { poll(&mut pfd, 1, timeout_ms) };
        if rc == 0 {
            return false;
        }
        if rc < 0 {
            if std::io::Error::last_os_error().kind() == std::io::ErrorKind::Interrupted {
                continue;
            }
            return false;
        }
        if (pfd.revents & POLLIN) != 0 {
            return true;
        }
        if (pfd.revents & (POLLHUP | POLLERR | POLLNVAL)) != 0 {
            return false;
        }
        return false;
    }
}

/// Entry point for the headless `--apple-vision-ocr-worker` helper subprocess.
///
/// Serves binary-framed OCR requests on stdin/stdout and exits cleanly on shutdown sentinel,
/// parent EOF, or after 20 seconds of inactivity so macOS reclaims all Vision/Espresso/Metal RAM.
pub fn run_apple_vision_ocr_worker() {
    let stdin = std::io::stdin();
    let stdout = std::io::stdout();
    let mut reader = stdin.lock();
    let mut writer = stdout.lock();

    loop {
        if !wait_stdin_ready(WORKER_IDLE_TIMEOUT_MS) {
            break;
        }
        let req = match read_worker_request(&mut reader) {
            Ok(Some(req)) => req,
            Ok(None) | Err(_) => break,
        };
        let (image, options) = req;
        let resp = match recognize_in_process(&image, &options) {
            Ok(result) => WorkerResponse {
                ok: Some(result),
                err: None,
            },
            Err(e) => WorkerResponse {
                ok: None,
                err: Some(e.to_string()),
            },
        };
        drop(image);
        if write_worker_response(&mut writer, &resp).is_err() {
            break;
        }
    }
}

struct AppleVisionWorkerChild {
    child: Child,
    stdin: Option<ChildStdin>,
    stdout: ChildStdout,
}

impl std::fmt::Debug for AppleVisionWorkerChild {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AppleVisionWorkerChild")
            .field("pid", &self.child.id())
            .finish()
    }
}

impl AppleVisionWorkerChild {
    fn spawn() -> std::io::Result<Self> {
        let exe = std::env::current_exe()?;
        let mut child = Command::new(exe)
            .arg(APPLE_VISION_WORKER_ARG)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let stdin = child.stdin.take().ok_or_else(|| {
            std::io::Error::new(std::io::ErrorKind::BrokenPipe, "missing worker stdin")
        })?;
        let stdout = child.stdout.take().ok_or_else(|| {
            std::io::Error::new(std::io::ErrorKind::BrokenPipe, "missing worker stdout")
        })?;
        Ok(Self {
            child,
            stdin: Some(stdin),
            stdout,
        })
    }

    fn recognize(&mut self, image: &RgbaImage, options: &OcrOptions) -> std::io::Result<WorkerResponse> {
        let stdin = self.stdin.as_mut().ok_or_else(|| {
            std::io::Error::new(std::io::ErrorKind::BrokenPipe, "worker stdin closed")
        })?;
        write_worker_request(stdin, image, options)?;
        read_worker_response(&mut self.stdout)
    }

    fn shutdown(&mut self) {
        if let Some(mut stdin) = self.stdin.take() {
            let _ = stdin.write_all(&0u32.to_le_bytes());
            let _ = stdin.flush();
            drop(stdin);
        }
        // Reap quickly so no zombie helper remains; force-kill if stuck.
        for _ in 0..20 {
            match self.child.try_wait() {
                Ok(Some(_)) => return,
                Ok(None) => std::thread::sleep(std::time::Duration::from_millis(5)),
                Err(_) => break,
            }
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Drop for AppleVisionWorkerChild {
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// macOS native OCR backend using Apple Vision (`VNRecognizeTextRequest` + `VNImageRequestHandler`).
///
/// Runs entirely offline using Apple's built-in Neural Engine / GPU / CPU text recognizer,
/// supporting Chinese (`zh-Hans`, `zh-Hant`), English (`en-US`), Japanese, Korean, and more.
///
/// When constructed with [`Self::new_subprocess`], isolates `Vision.framework` inside a short-lived
/// self-spawned helper process so the main GUI app never retains Apple's ~60-160 MB permanent
/// `Espresso`/`Metal`/`IOSurface` singletons after OCR completes.
#[derive(Debug)]
pub struct AppleVisionOcr {
    use_subprocess: bool,
    worker: Mutex<Option<AppleVisionWorkerChild>>,
    shutdown_after_current: AtomicBool,
}

impl Default for AppleVisionOcr {
    fn default() -> Self {
        Self::new_in_process()
    }
}

impl AppleVisionOcr {
    /// Runs Apple Vision directly in-process (used by unit tests and inside the helper worker).
    pub fn new_in_process() -> Self {
        Self {
            use_subprocess: false,
            worker: Mutex::new(None),
            shutdown_after_current: AtomicBool::new(false),
        }
    }

    /// Runs Apple Vision inside an isolated self-spawned `--apple-vision-ocr-worker` subprocess
    /// that exits on shutdown or 20s idle so the main process stays lean.
    pub fn new_subprocess() -> Self {
        Self {
            use_subprocess: true,
            worker: Mutex::new(None),
            shutdown_after_current: AtomicBool::new(false),
        }
    }

    /// Terminates the cached Apple Vision helper subprocess immediately (if idle) or marks it to
    /// exit the moment any in-flight OCR request finishes, never blocking the UI thread.
    pub fn shutdown_worker(&self) {
        if !self.use_subprocess {
            return;
        }
        match self.worker.try_lock() {
            Ok(mut guard) => {
                self.shutdown_after_current.store(false, Ordering::Release);
                if let Some(child) = guard.take() {
                    drop(child);
                }
            }
            Err(_) => {
                self.shutdown_after_current.store(true, Ordering::Release);
            }
        }
    }

    fn recognize_via_subprocess(
        &self,
        image: &RgbaImage,
        options: &OcrOptions,
    ) -> std::result::Result<OcrResult, Option<OcrError>> {
        let Ok(mut guard) = self.worker.lock() else {
            return Err(None);
        };
        // Clear any stale deferred shutdown flag from an earlier session before running a fresh request.
        self.shutdown_after_current.store(false, Ordering::Release);

        for attempt in 0..2 {
            if guard.is_none() {
                match AppleVisionWorkerChild::spawn() {
                    Ok(child) => *guard = Some(child),
                    Err(_) => return Err(None),
                }
            }
            let call = guard.as_mut().unwrap().recognize(image, options);
            match call {
                Ok(resp) => {
                    if self.shutdown_after_current.swap(false, Ordering::AcqRel) {
                        *guard = None;
                    }
                    if let Some(result) = resp.ok {
                        return Ok(result);
                    }
                    return Err(Some(OcrError::InferenceFailed(
                        resp.err
                            .unwrap_or_else(|| "Apple Vision worker returned empty response".into()),
                    )));
                }
                Err(_) => {
                    // Worker likely auto-exited on idle timeout; drop and respawn once.
                    *guard = None;
                    if attempt == 1 {
                        break;
                    }
                }
            }
        }
        if self.shutdown_after_current.swap(false, Ordering::AcqRel) {
            *guard = None;
        }
        Err(None)
    }
}

impl OcrEngine for AppleVisionOcr {
    fn backend_kind(&self) -> OcrBackendKind {
        OcrBackendKind::AppleVision
    }

    fn recognize(&self, image: &RgbaImage, options: &OcrOptions) -> Result<OcrResult> {
        let w = image.width();
        let h = image.height();
        if w == 0 || h == 0 {
            return Ok(OcrResult {
                image_width: w,
                image_height: h,
                backend: OcrBackendKind::AppleVision,
                lines: Vec::new(),
            });
        }

        if self.use_subprocess {
            match self.recognize_via_subprocess(image, options) {
                Ok(res) => return Ok(res),
                Err(Some(err)) => return Err(err),
                Err(None) => {
                    // Fallback to in-process if subprocess spawning is unavailable.
                }
            }
        }

        recognize_in_process(image, options)
    }
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use seepui_core::RgbaColor;

    use super::*;

    fn draw_block(img: &mut RgbaImage, x: u32, y: u32, w: u32, h: u32, color: RgbaColor) {
        for py in y..(y + h).min(img.height()) {
            for px in x..(x + w).min(img.width()) {
                img.set_pixel(px, py, color);
            }
        }
    }

    fn draw_5x7(img: &mut RgbaImage, ox: u32, oy: u32, scale: u32, glyph: [&str; 7]) {
        let black = RgbaColor::rgb(15, 23, 42);
        for (r, row) in glyph.iter().enumerate() {
            for (c, ch) in row.bytes().enumerate() {
                if ch == b'#' {
                    draw_block(
                        img,
                        ox + c as u32 * scale,
                        oy + r as u32 * scale,
                        scale,
                        scale,
                        black,
                    );
                }
            }
        }
    }

    #[test]
    fn apple_vision_handles_blank_image_cleanly() {
        let blank = RgbaImage::filled(240, 80, RgbaColor::rgb(255, 255, 255));
        let engine = AppleVisionOcr::default();
        let result = engine
            .recognize(&blank, &OcrOptions::default())
            .expect("Apple Vision OCR should succeed on a valid blank image");
        assert_eq!(result.backend, OcrBackendKind::AppleVision);
        assert!(result.lines.is_empty());
    }

    #[test]
    fn apple_vision_recognizes_rendered_text() {
        let mut img = RgbaImage::filled(420, 120, RgbaColor::rgb(255, 255, 255));
        let g_h = [
            "#...#", "#...#", "#...#", "#####", "#...#", "#...#", "#...#",
        ];
        let g_e = [
            "#####", "#....", "#....", "####.", "#....", "#....", "#####",
        ];
        let g_l = [
            "#....", "#....", "#....", "#....", "#....", "#....", "#####",
        ];
        let g_o = [
            ".###.", "#...#", "#...#", "#...#", "#...#", "#...#", ".###.",
        ];
        let glyphs = [g_h, g_e, g_l, g_l, g_o];
        for (i, g) in glyphs.into_iter().enumerate() {
            draw_5x7(&mut img, 40 + i as u32 * 64, 30, 8, g);
        }

        let engine = AppleVisionOcr::default();
        let result = engine
            .recognize(&img, &OcrOptions::default())
            .expect("Apple Vision OCR should recognize crisp text");
        let full = result.full_text().to_ascii_uppercase();
        assert!(
            full.contains("HELLO"),
            "expected HELLO in Vision OCR output, got: {full:?}"
        );
    }

    #[test]
    fn worker_protocol_roundtrips_request_and_response() {
        let img = RgbaImage::filled(16, 12, RgbaColor::rgb(10, 20, 30));
        let opts = OcrOptions {
            languages: vec!["zh-Hans".into(), "en-US".into()],
            accurate: true,
            model_dir: None,
        };
        let mut buf = Vec::new();
        write_worker_request(&mut buf, &img, &opts).unwrap();
        // Append shutdown sentinel (0u32)
        buf.extend_from_slice(&0u32.to_le_bytes());

        let mut cursor = Cursor::new(buf);
        let (decoded_img, decoded_opts) = read_worker_request(&mut cursor).unwrap().unwrap();
        assert_eq!(decoded_img, img);
        assert_eq!(decoded_opts.languages, opts.languages);
        assert!(decoded_opts.accurate);
        assert!(read_worker_request(&mut cursor).unwrap().is_none());

        let resp = WorkerResponse {
            ok: Some(OcrResult {
                image_width: 16,
                image_height: 12,
                backend: OcrBackendKind::AppleVision,
                lines: Vec::new(),
            }),
            err: None,
        };
        let mut rbuf = Vec::new();
        write_worker_response(&mut rbuf, &resp).unwrap();
        let decoded_resp = read_worker_response(&mut Cursor::new(rbuf)).unwrap();
        assert!(decoded_resp.err.is_none());
        assert_eq!(decoded_resp.ok.unwrap().image_width, 16);
    }
}
