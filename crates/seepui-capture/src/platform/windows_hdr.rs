//! Native Windows HDR screenshot capture via DXGI Desktop Duplication (`IDXGIOutput5::DuplicateOutput1`
//! requesting `DXGI_FORMAT_R16G16B16A16_FLOAT`) + Windows DisplayConfig SDR white-level query.
//!
//! When Windows HDR ("Use HDR") is enabled on a display, DWM composites the desktop in extended
//! linear scRGB (`DXGI_COLOR_SPACE_RGB_FULL_G10_NONE_P709`, where `1.0` = 80 nits) and reports
//! `DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020` on `IDXGIOutput6::GetDesc1()`. Traditional Win32
//! GDI `BitBlt` only reads an 8-bit SDR-clipped surface (which loses all HDR highlights and often
//! appears washed out).
//!
//! This module:
//! 1. Detects active per-monitor HDR via `IDXGIOutput6::GetDesc1()` (`monitor_supports_hdr`), so
//!    SDR displays skip DXGI/D3D11 overhead completely.
//! 2. Captures the desktop surface in 16-bit half-float scRGB via `IDXGIOutput5::DuplicateOutput1`
//!    on the exact `IDXGIAdapter1` owning the display (compatible with hybrid/Optimus multi-GPU).
//! 3. Queries the monitor's Windows "SDR content brightness" white level via
//!    `DisplayConfigGetDeviceInfo(DISPLAYCONFIG_DEVICE_INFO_GET_SDR_WHITE_LEVEL)` so SDR desktop
//!    white normalizes accurately to `1.0` (203 nits BT.2408) while preserving true super-white
//!    HDR highlights and wide-gamut Rec.2020 / Display-P3 colors.

use std::mem::size_of;
use std::sync::OnceLock;
use std::time::Duration;

use seepui_core::{HdrImage, RgbaImage};
use windows::Win32::Devices::Display::{
    DISPLAYCONFIG_DEVICE_INFO_GET_SDR_WHITE_LEVEL, DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME,
    DISPLAYCONFIG_DEVICE_INFO_HEADER, DISPLAYCONFIG_MODE_INFO, DISPLAYCONFIG_PATH_INFO,
    DISPLAYCONFIG_SDR_WHITE_LEVEL, DISPLAYCONFIG_SOURCE_DEVICE_NAME, DisplayConfigGetDeviceInfo,
    GetDisplayConfigBufferSizes, QDC_ONLY_ACTIVE_PATHS, QueryDisplayConfig,
};
use windows::Win32::Foundation::{ERROR_SUCCESS, HMODULE};
use windows::Win32::Graphics::Direct3D::{
    D3D_DRIVER_TYPE_UNKNOWN, D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_11_1,
};
use windows::Win32::Graphics::Direct3D11::{
    D3D11_CPU_ACCESS_READ, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_MAP_READ,
    D3D11_MAPPED_SUBRESOURCE, D3D11_SDK_VERSION, D3D11_TEXTURE2D_DESC, D3D11_USAGE_STAGING,
    D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Texture2D,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020, DXGI_FORMAT_B8G8R8A8_UNORM,
    DXGI_FORMAT_R16G16B16A16_FLOAT, DXGI_MODE_ROTATION, DXGI_MODE_ROTATION_IDENTITY,
    DXGI_MODE_ROTATION_ROTATE90, DXGI_MODE_ROTATION_ROTATE180, DXGI_MODE_ROTATION_ROTATE270,
    DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, DXGI_ERROR_NOT_FOUND, DXGI_ERROR_WAIT_TIMEOUT, DXGI_OUTDUPL_FRAME_INFO,
    DXGI_OUTPUT_DESC1, IDXGIAdapter, IDXGIAdapter1, IDXGIFactory1, IDXGIOutput5, IDXGIOutput6,
    IDXGIOutputDuplication,
};
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
    SetThreadDpiAwarenessContext,
};
use windows::core::Interface;

use crate::backend::Result;

/// Default SDR diffuse white (ITU-R BT.2408) used if `DisplayConfigGetDeviceInfo` fails.
const DEFAULT_SDR_WHITE_NITS: f32 = 203.0;
/// Windows scRGB reference white luminance (`1.0` in scRGB == `80` nits).
const SCRGB_UNIT_NITS: f32 = 80.0;

struct ThreadDpiGuard(DPI_AWARENESS_CONTEXT);

impl ThreadDpiGuard {
    fn enter_per_monitor_v2() -> Self {
        let prev = unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
        Self(prev)
    }
}

impl Drop for ThreadDpiGuard {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            unsafe {
                let _ = SetThreadDpiAwarenessContext(self.0);
            }
        }
    }
}

struct AcquiredFrameGuard<'a>(&'a IDXGIOutputDuplication);

impl Drop for AcquiredFrameGuard<'_> {
    fn drop(&mut self) {
        unsafe {
            let _ = self.0.ReleaseFrame();
        }
    }
}

struct MappedTextureGuard<'a> {
    context: &'a ID3D11DeviceContext,
    texture: &'a ID3D11Texture2D,
}

impl Drop for MappedTextureGuard<'_> {
    fn drop(&mut self) {
        unsafe {
            self.context.Unmap(self.texture, 0);
        }
    }
}

/// Returns `true` if `monitor_id` (matching `xcap::Monitor::id()`, i.e. `HMONITOR as u32`)
/// currently has Windows HDR enabled (`DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020`).
pub fn monitor_supports_hdr(monitor_id: u32) -> bool {
    let _dpi = ThreadDpiGuard::enter_per_monitor_v2();
    let Some((_, _, desc)) = find_dxgi_output(monitor_id) else {
        return false;
    };
    desc.ColorSpace == DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020
}

/// Attempts a native 16-bit FP16 HDR capture on Windows via DXGI Desktop Duplication.
///
/// Returns:
/// - `Ok(Some(img))` with an attached [`HdrImage`] when the captured frame contains super-white
///   HDR highlights (`peak > 1.02`), or a color-accurate tone-mapped SDR [`RgbaImage`] when the
///   display is in HDR mode with only SDR pixels currently visible.
/// - `Ok(None)` when the display is not in HDR mode or DXGI Desktop Duplication is unavailable
///   (e.g. RDP, UAC secure desktop, or slot exhaustion), allowing seamless fallback to GDI capture.
pub fn try_capture_monitor_hdr(monitor_id: u32) -> Result<Option<RgbaImage>> {
    let _dpi = ThreadDpiGuard::enter_per_monitor_v2();

    let Some((adapter, output6, desc)) = find_dxgi_output(monitor_id) else {
        return Ok(None);
    };
    if desc.ColorSpace != DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020 {
        return Ok(None);
    }

    let Ok(output5) = output6.cast::<IDXGIOutput5>() else {
        return Ok(None);
    };
    let Ok(base_adapter) = adapter.cast::<IDXGIAdapter>() else {
        return Ok(None);
    };

    let feature_levels = [D3D_FEATURE_LEVEL_11_1, D3D_FEATURE_LEVEL_11_0];
    let mut device: Option<ID3D11Device> = None;
    let mut context: Option<ID3D11DeviceContext> = None;
    let hr = unsafe {
        D3D11CreateDevice(
            &base_adapter,
            D3D_DRIVER_TYPE_UNKNOWN,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            Some(&feature_levels),
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            Some(&mut context),
        )
    };
    if hr.is_err() {
        return Ok(None);
    }
    let (Some(device), Some(context)) = (device, context) else {
        return Ok(None);
    };

    let supported_formats = [DXGI_FORMAT_R16G16B16A16_FLOAT, DXGI_FORMAT_B8G8R8A8_UNORM];
    let Ok(dupl) = (unsafe { output5.DuplicateOutput1(&device, 0, &supported_formats) }) else {
        return Ok(None);
    };

    let dupl_desc = unsafe { dupl.GetDesc() };

    let desktop_w = (desc.DesktopCoordinates.right - desc.DesktopCoordinates.left).max(0) as u32;
    let desktop_h = (desc.DesktopCoordinates.bottom - desc.DesktopCoordinates.top).max(0) as u32;

    let Some((raw_bytes, tex_w, tex_h, format)) = acquire_desktop_frame(&device, &context, &dupl)
    else {
        return Ok(None);
    };

    // Determine whether the captured texture still needs rotation into upright desktop orientation.
    let rotation = resolve_rotation(dupl_desc.Rotation, tex_w, tex_h, desktop_w, desktop_h);

    if format == DXGI_FORMAT_R16G16B16A16_FLOAT {
        let sdr_white_nits =
            query_sdr_white_level_nits(&desc.DeviceName).unwrap_or(DEFAULT_SDR_WHITE_NITS);
        let img = decode_scrgb_fp16_to_image(&raw_bytes, tex_w, tex_h, rotation, sdr_white_nits)?;
        return Ok(Some(img));
    }

    if format == DXGI_FORMAT_B8G8R8A8_UNORM {
        let img = decode_bgra8_to_image(&raw_bytes, tex_w, tex_h, rotation)?;
        return Ok(Some(img));
    }

    Ok(None)
}

fn find_dxgi_output(monitor_id: u32) -> Option<(IDXGIAdapter1, IDXGIOutput6, DXGI_OUTPUT_DESC1)> {
    let factory: IDXGIFactory1 = unsafe { CreateDXGIFactory1().ok()? };
    let mut adapter_idx = 0u32;
    loop {
        let adapter = match unsafe { factory.EnumAdapters1(adapter_idx) } {
            Ok(a) => a,
            Err(err) if err.code() == DXGI_ERROR_NOT_FOUND => break,
            Err(_) => break,
        };
        adapter_idx += 1;

        let mut output_idx = 0u32;
        loop {
            let output = match unsafe { adapter.EnumOutputs(output_idx) } {
                Ok(o) => o,
                Err(err) if err.code() == DXGI_ERROR_NOT_FOUND => break,
                Err(_) => break,
            };
            output_idx += 1;

            let Ok(output6) = output.cast::<IDXGIOutput6>() else {
                continue;
            };
            let Ok(desc) = (unsafe { output6.GetDesc1() }) else {
                continue;
            };
            if !desc.AttachedToDesktop.as_bool() {
                continue;
            }
            if (desc.Monitor.0 as usize) as u32 == monitor_id {
                return Some((adapter, output6, desc));
            }
        }
    }
    None
}

/// Acquires a single desktop frame via `IDXGIOutputDuplication` and copies it into tightly packed
/// CPU memory `(bytes, width, height, dxgi_format)`.
fn acquire_desktop_frame(
    device: &ID3D11Device,
    context: &ID3D11DeviceContext,
    dupl: &IDXGIOutputDuplication,
) -> Option<(Vec<u8>, u32, u32, windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT)> {
    let mut staging: Option<(ID3D11Texture2D, u32, u32, windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT)> = None;
    let mut fallback_zero_frame = None;

    for attempt in 0..6 {
        let mut frame_info = DXGI_OUTDUPL_FRAME_INFO::default();
        let mut resource = None;
        let timeout_ms = if attempt == 0 { 200 } else { 100 };
        match unsafe { dupl.AcquireNextFrame(timeout_ms, &mut frame_info, &mut resource) } {
            Ok(()) => {
                let _frame_guard = AcquiredFrameGuard(dupl);
                let Some(res) = resource else {
                    continue;
                };
                let Ok(tex) = res.cast::<ID3D11Texture2D>() else {
                    return None;
                };
                let mut tex_desc = D3D11_TEXTURE2D_DESC::default();
                unsafe { tex.GetDesc(&mut tex_desc) };
                let bpp = match tex_desc.Format {
                    DXGI_FORMAT_R16G16B16A16_FLOAT => 8usize,
                    DXGI_FORMAT_B8G8R8A8_UNORM => 4usize,
                    _ => return None,
                };
                if tex_desc.Width == 0 || tex_desc.Height == 0 {
                    return None;
                }

                let need_new_staging = match &staging {
                    Some((_, sw, sh, sf)) => {
                        *sw != tex_desc.Width || *sh != tex_desc.Height || *sf != tex_desc.Format
                    }
                    None => true,
                };
                if need_new_staging {
                    let staging_desc = D3D11_TEXTURE2D_DESC {
                        Width: tex_desc.Width,
                        Height: tex_desc.Height,
                        MipLevels: 1,
                        ArraySize: 1,
                        Format: tex_desc.Format,
                        SampleDesc: DXGI_SAMPLE_DESC {
                            Count: 1,
                            Quality: 0,
                        },
                        Usage: D3D11_USAGE_STAGING,
                        BindFlags: 0,
                        CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
                        MiscFlags: 0,
                    };
                    let mut st = None;
                    if unsafe { device.CreateTexture2D(&staging_desc, None, Some(&mut st)) }.is_err()
                    {
                        return None;
                    }
                    staging = Some((st?, tex_desc.Width, tex_desc.Height, tex_desc.Format));
                }

                let (staging_tex, w, h, fmt) = staging.as_ref()?;
                unsafe { context.CopyResource(staging_tex, &tex) };

                let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
                if unsafe { context.Map(staging_tex, 0, D3D11_MAP_READ, 0, Some(&mut mapped)) }
                    .is_err()
                {
                    return None;
                }
                let _map_guard = MappedTextureGuard {
                    context,
                    texture: staging_tex,
                };
                if mapped.pData.is_null() {
                    return None;
                }

                let row_bytes = (*w as usize).checked_mul(bpp)?;
                let total_bytes = row_bytes.checked_mul(*h as usize)?;
                let row_pitch = mapped.RowPitch as usize;
                if row_pitch < row_bytes {
                    return None;
                }

                let mut out = vec![0u8; total_bytes];
                let src_base = mapped.pData.cast::<u8>();
                for row in 0..(*h as usize) {
                    unsafe {
                        let src = src_base.add(row * row_pitch);
                        let dst = out.as_mut_ptr().add(row * row_bytes);
                        std::ptr::copy_nonoverlapping(src, dst, row_bytes);
                    }
                }
                drop(_map_guard);
                drop(_frame_guard);

                // Some GPU drivers hand back an all-zero initial surface with `LastPresentTime == 0`
                // on the very first `AcquireNextFrame` call. If the frame has a present timestamp or
                // contains any non-zero pixel data, use it immediately; otherwise retry once more.
                let has_content =
                    frame_info.LastPresentTime != 0 || sample_frame_has_nonzero(&out);
                if has_content {
                    return Some((out, *w, *h, *fmt));
                }
                fallback_zero_frame = Some((out, *w, *h, *fmt));
                std::thread::sleep(Duration::from_millis(16));
            }
            Err(err) if err.code() == DXGI_ERROR_WAIT_TIMEOUT => {
                // Static desktop after an initial all-zero frame or brief startup lag.
                if attempt >= 2 {
                    break;
                }
            }
            Err(_) => return None,
        }
    }

    fallback_zero_frame
}

/// Samples a strided subset of bytes to quickly detect whether a frame is completely all-zero.
fn sample_frame_has_nonzero(bytes: &[u8]) -> bool {
    if bytes.is_empty() {
        return false;
    }
    let step = (bytes.len() / 4096).max(1);
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] != 0 {
            return true;
        }
        i += step;
    }
    false
}

fn resolve_rotation(
    rotation: DXGI_MODE_ROTATION,
    tex_w: u32,
    tex_h: u32,
    desktop_w: u32,
    desktop_h: u32,
) -> DXGI_MODE_ROTATION {
    if (rotation == DXGI_MODE_ROTATION_ROTATE90 || rotation == DXGI_MODE_ROTATION_ROTATE270)
        && tex_w != tex_h
        && tex_w == desktop_w
        && tex_h == desktop_h
    {
        // Compositor/driver already returned the surface in upright desktop dimensions.
        return DXGI_MODE_ROTATION_IDENTITY;
    }
    rotation
}

/// Queries Windows' per-monitor "SDR content brightness" white level in nits via
/// `DisplayConfigGetDeviceInfo(DISPLAYCONFIG_DEVICE_INFO_GET_SDR_WHITE_LEVEL)`.
fn query_sdr_white_level_nits(gdi_device_name: &[u16; 32]) -> Option<f32> {
    let mut path_count = 0u32;
    let mut mode_count = 0u32;
    let status = unsafe {
        GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut path_count, &mut mode_count)
    };
    if status != ERROR_SUCCESS || path_count == 0 {
        return None;
    }

    let mut paths = vec![DISPLAYCONFIG_PATH_INFO::default(); path_count as usize];
    let mut modes = vec![DISPLAYCONFIG_MODE_INFO::default(); mode_count as usize];
    let status = unsafe {
        QueryDisplayConfig(
            QDC_ONLY_ACTIVE_PATHS,
            &mut path_count,
            paths.as_mut_ptr(),
            &mut mode_count,
            modes.as_mut_ptr(),
            None,
        )
    };
    if status != ERROR_SUCCESS {
        return None;
    }
    paths.truncate(path_count as usize);

    for path in &paths {
        let mut source_name = DISPLAYCONFIG_SOURCE_DEVICE_NAME {
            header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
                r#type: DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME,
                size: size_of::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>() as u32,
                adapterId: path.sourceInfo.adapterId,
                id: path.sourceInfo.id,
            },
            ..Default::default()
        };
        if unsafe { DisplayConfigGetDeviceInfo(&mut source_name.header) } != ERROR_SUCCESS.0 as i32
        {
            continue;
        }
        if !utf16_cstr_eq(&source_name.viewGdiDeviceName, gdi_device_name) {
            continue;
        }

        let mut sdr_white = DISPLAYCONFIG_SDR_WHITE_LEVEL {
            header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
                r#type: DISPLAYCONFIG_DEVICE_INFO_GET_SDR_WHITE_LEVEL,
                size: size_of::<DISPLAYCONFIG_SDR_WHITE_LEVEL>() as u32,
                adapterId: path.targetInfo.adapterId,
                id: path.targetInfo.id,
            },
            SDRWhiteLevel: 0,
        };
        if unsafe { DisplayConfigGetDeviceInfo(&mut sdr_white.header) } == ERROR_SUCCESS.0 as i32
            && sdr_white.SDRWhiteLevel > 0
        {
            let nits = (sdr_white.SDRWhiteLevel as f32 / 1000.0) * SCRGB_UNIT_NITS;
            return Some(nits.clamp(SCRGB_UNIT_NITS, 1000.0));
        }
    }

    None
}

fn utf16_cstr_eq(a: &[u16], b: &[u16]) -> bool {
    let a_len = a.iter().position(|&c| c == 0).unwrap_or(a.len());
    let b_len = b.iter().position(|&c| c == 0).unwrap_or(b.len());
    a[..a_len] == b[..b_len]
}

/// Converts tightly packed `DXGI_FORMAT_R16G16B16A16_FLOAT` scRGB pixels (where `1.0` = 80 nits)
/// into either an HDR [`RgbaImage`] with attached 16-bit Rec.2020 PQ [`HdrImage`] (when any pixel
/// exceeds SDR diffuse white `> 1.02`) or a color-accurate SDR [`RgbaImage`].
fn decode_scrgb_fp16_to_image(
    raw_bytes: &[u8],
    tex_w: u32,
    tex_h: u32,
    rotation: DXGI_MODE_ROTATION,
    sdr_white_nits: f32,
) -> Result<RgbaImage> {
    let (out_w, out_h) = match rotation {
        DXGI_MODE_ROTATION_ROTATE90 | DXGI_MODE_ROTATION_ROTATE270 => (tex_h, tex_w),
        _ => (tex_w, tex_h),
    };
    let scale = SCRGB_UNIT_NITS / sdr_white_nits.max(SCRGB_UNIT_NITS);
    let lut = f16_to_f32_lut();
    let pixel_count = (out_w as usize) * (out_h as usize);
    let mut linear_rec2020 = vec![0.0_f32; pixel_count * 4];

    let peak = if rotation == DXGI_MODE_ROTATION_IDENTITY
        || (rotation != DXGI_MODE_ROTATION_ROTATE90
            && rotation != DXGI_MODE_ROTATION_ROTATE180
            && rotation != DXGI_MODE_ROTATION_ROTATE270)
    {
        convert_scrgb_fp16_identity(raw_bytes, &mut linear_rec2020, scale, lut)
    } else {
        convert_scrgb_fp16_rotated(
            raw_bytes,
            tex_w as usize,
            tex_h as usize,
            out_w as usize,
            out_h as usize,
            rotation,
            &mut linear_rec2020,
            scale,
            lut,
        )
    };

    if peak <= 1.02 {
        return Ok(HdrImage::sdr_from_linear_rec2020_f32(
            out_w,
            out_h,
            &linear_rec2020,
            false,
        )?);
    }

    let detected_headroom = peak.clamp(1.0, 16.0);
    Ok(HdrImage::from_linear_rec2020_f32(
        out_w,
        out_h,
        &linear_rec2020,
        detected_headroom,
        false,
    )?)
}

fn convert_scrgb_fp16_identity(
    raw_bytes: &[u8],
    dst_linear: &mut [f32],
    scale: f32,
    lut: &[f32; 65536],
) -> f32 {
    let pixel_count = dst_linear.len() / 4;
    let process_chunk = |src: &[u8], dst: &mut [f32]| -> f32 {
        let mut local_peak = 0.0_f32;
        for (px, out) in src
            .as_chunks::<8>()
            .0
            .iter()
            .zip(dst.as_chunks_mut::<4>().0.iter_mut())
        {
            let r_sc = lut[u16::from_le_bytes([px[0], px[1]]) as usize] * scale;
            let g_sc = lut[u16::from_le_bytes([px[2], px[3]]) as usize] * scale;
            let b_sc = lut[u16::from_le_bytes([px[4], px[5]]) as usize] * scale;
            // Convert unclamped scRGB (which uses negative channels for wide-gamut P3/Rec.2020
            // colors) directly into linear Rec.2020 before clamping out-of-Rec.2020 negatives.
            let (r2020, g2020, b2020) =
                seepui_core::hdr::srgb_to_rec2020_linear(r_sc, g_sc, b_sc);
            out[0] = r2020;
            out[1] = g2020;
            out[2] = b2020;
            out[3] = 1.0;
            local_peak = local_peak.max(r2020).max(g2020).max(b2020);
        }
        local_peak
    };

    let threads = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1)
        .min(12);
    if threads > 1 && pixel_count >= 16_384 {
        let pixels_per_chunk = pixel_count.div_ceil(threads);
        std::thread::scope(|scope| {
            let handles: Vec<_> = raw_bytes
                .chunks(pixels_per_chunk * 8)
                .zip(dst_linear.chunks_mut(pixels_per_chunk * 4))
                .map(|(src_chunk, dst_chunk)| {
                    scope.spawn(move || process_chunk(src_chunk, dst_chunk))
                })
                .collect();
            let mut peak = 0.0_f32;
            for h in handles {
                if let Ok(p) = h.join() {
                    peak = peak.max(p);
                }
            }
            peak
        })
    } else {
        process_chunk(raw_bytes, dst_linear)
    }
}

#[allow(clippy::too_many_arguments)]
fn convert_scrgb_fp16_rotated(
    raw_bytes: &[u8],
    tex_w: usize,
    tex_h: usize,
    out_w: usize,
    out_h: usize,
    rotation: DXGI_MODE_ROTATION,
    dst_linear: &mut [f32],
    scale: f32,
    lut: &[f32; 65536],
) -> f32 {
    let mut peak = 0.0_f32;
    for dy in 0..out_h {
        for dx in 0..out_w {
            let (sx, sy) = map_rotated_coords(dx, dy, tex_w, tex_h, rotation);
            let src_off = (sy * tex_w + sx) * 8;
            let r_sc = lut[u16::from_le_bytes([raw_bytes[src_off], raw_bytes[src_off + 1]]) as usize]
                * scale;
            let g_sc =
                lut[u16::from_le_bytes([raw_bytes[src_off + 2], raw_bytes[src_off + 3]]) as usize]
                    * scale;
            let b_sc =
                lut[u16::from_le_bytes([raw_bytes[src_off + 4], raw_bytes[src_off + 5]]) as usize]
                    * scale;
            let (r2020, g2020, b2020) =
                seepui_core::hdr::srgb_to_rec2020_linear(r_sc, g_sc, b_sc);
            let dst_off = (dy * out_w + dx) * 4;
            dst_linear[dst_off] = r2020;
            dst_linear[dst_off + 1] = g2020;
            dst_linear[dst_off + 2] = b2020;
            dst_linear[dst_off + 3] = 1.0;
            peak = peak.max(r2020).max(g2020).max(b2020);
        }
    }
    peak
}

fn decode_bgra8_to_image(
    raw_bytes: &[u8],
    tex_w: u32,
    tex_h: u32,
    rotation: DXGI_MODE_ROTATION,
) -> Result<RgbaImage> {
    let (out_w, out_h) = match rotation {
        DXGI_MODE_ROTATION_ROTATE90 | DXGI_MODE_ROTATION_ROTATE270 => (tex_h, tex_w),
        _ => (tex_w, tex_h),
    };
    let mut rgba = vec![0u8; (out_w as usize) * (out_h as usize) * 4];
    for dy in 0..(out_h as usize) {
        for dx in 0..(out_w as usize) {
            let (sx, sy) = map_rotated_coords(dx, dy, tex_w as usize, tex_h as usize, rotation);
            let src_off = (sy * (tex_w as usize) + sx) * 4;
            let dst_off = (dy * (out_w as usize) + dx) * 4;
            rgba[dst_off] = raw_bytes[src_off + 2];
            rgba[dst_off + 1] = raw_bytes[src_off + 1];
            rgba[dst_off + 2] = raw_bytes[src_off];
            rgba[dst_off + 3] = 255;
        }
    }
    Ok(RgbaImage::from_raw(out_w, out_h, rgba)?)
}

#[inline]
fn map_rotated_coords(
    dx: usize,
    dy: usize,
    tex_w: usize,
    tex_h: usize,
    rotation: DXGI_MODE_ROTATION,
) -> (usize, usize) {
    match rotation {
        DXGI_MODE_ROTATION_ROTATE90 => (dy, tex_h - 1 - dx),
        DXGI_MODE_ROTATION_ROTATE180 => (tex_w - 1 - dx, tex_h - 1 - dy),
        DXGI_MODE_ROTATION_ROTATE270 => (tex_w - 1 - dy, dx),
        _ => (dx, dy),
    }
}

/// 256 KB lookup table converting every IEEE-754 binary16 (`f16`) bit pattern to `f32`
/// (clamping NaN and +/-Infinity to `0.0` so corrupt pixels never poison HDR peak detection).
fn f16_to_f32_lut() -> &'static [f32; 65536] {
    static LUT: OnceLock<Box<[f32; 65536]>> = OnceLock::new();
    LUT.get_or_init(|| {
        let mut table = vec![0.0_f32; 65536].into_boxed_slice();
        for (bits, slot) in table.iter_mut().enumerate() {
            *slot = f16_bits_to_f32(bits as u16);
        }
        table
            .try_into()
            .expect("f16 LUT always has exactly 65536 entries")
    })
}

/// Exact IEEE-754 binary16 (`f16`) to `f32` conversion (sanitizing NaN/Inf to `0.0`).
#[inline]
fn f16_bits_to_f32(bits: u16) -> f32 {
    let sign = u32::from(bits & 0x8000) << 16;
    let exp = u32::from((bits >> 10) & 0x1F);
    let mant = u32::from(bits & 0x03FF);

    if exp == 0 {
        if mant == 0 {
            return f32::from_bits(sign);
        }
        // Subnormal binary16: value = (-1)^sign * 2^-14 * (mant / 1024).
        let val = (mant as f32) * (1.0 / 16_777_216.0); // 2^-24
        return if sign != 0 { -val } else { val };
    }
    if exp == 31 {
        // Inf or NaN -> clamp to 0.0 to keep HDR peak detection finite.
        return 0.0;
    }

    let f32_exp = (exp + (127 - 15)) << 23;
    let f32_mant = mant << 13;
    f32::from_bits(sign | f32_exp | f32_mant)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn f32_to_f16_bits(val: f32) -> u16 {
        let bits = val.to_bits();
        let sign = ((bits >> 16) & 0x8000) as u16;
        let exp = ((bits >> 23) & 0xFF) as i32 - 127 + 15;
        let mant = (bits >> 13) & 0x03FF;
        if exp <= 0 {
            sign
        } else if exp >= 31 {
            sign | 0x7C00
        } else {
            sign | ((exp as u16) << 10) | (mant as u16)
        }
    }

    #[test]
    fn f16_decoding_matches_ieee754_values() {
        assert_eq!(f16_bits_to_f32(0x0000), 0.0);
        assert_eq!(f16_bits_to_f32(0x3C00), 1.0);
        assert_eq!(f16_bits_to_f32(0xBC00), -1.0);
        assert_eq!(f16_bits_to_f32(0x3800), 0.5);
        assert_eq!(f16_bits_to_f32(0x4200), 3.0);
        assert_eq!(f16_bits_to_f32(0x7BFF), 65504.0);
        // Subnormal smallest positive half-float: 2^-24.
        assert!((f16_bits_to_f32(0x0001) - 2.0_f32.powi(-24)).abs() < 1e-12);
        // Inf & NaN sanitize cleanly to 0.0.
        assert_eq!(f16_bits_to_f32(0x7C00), 0.0);
        assert_eq!(f16_bits_to_f32(0xFC00), 0.0);
        assert_eq!(f16_bits_to_f32(0x7E00), 0.0);
    }

    #[test]
    fn scrgb_fp16_with_hdr_highlights_produces_hdr_image() {
        // Suppose Windows SDR slider is at 240 nits (scRGB white = 3.0).
        // Pixel 0: SDR white (3.0 -> normalized 1.0 -> sRGB 255).
        // Pixel 1: 960-nit HDR highlight (12.0 -> normalized 4.0 -> super-white HDR).
        let mut raw = Vec::new();
        for &(r, g, b, a) in &[(3.0_f32, 3.0, 3.0, 1.0), (12.0, 12.0, 12.0, 1.0)] {
            raw.extend_from_slice(&f32_to_f16_bits(r).to_le_bytes());
            raw.extend_from_slice(&f32_to_f16_bits(g).to_le_bytes());
            raw.extend_from_slice(&f32_to_f16_bits(b).to_le_bytes());
            raw.extend_from_slice(&f32_to_f16_bits(a).to_le_bytes());
        }

        let img =
            decode_scrgb_fp16_to_image(&raw, 2, 1, DXGI_MODE_ROTATION_IDENTITY, 240.0).unwrap();
        assert!(img.is_hdr(), "expected HDR payload for 4x super-white pixel");
        let hdr = img.hdr().unwrap();
        assert!(
            (hdr.headroom() - 4.0).abs() < 0.05,
            "expected ~4.0x headroom, got {}",
            hdr.headroom()
        );
        // Pixel 1 PQ value must be substantially brighter than Pixel 0 (SDR diffuse white).
        assert!(hdr.as_u16_slice()[4] > hdr.as_u16_slice()[0] + 7_000);
    }

    #[test]
    fn scrgb_fp16_sdr_only_frame_omits_hdr_payload_and_keeps_white() {
        // Windows SDR slider at 240 nits (scRGB 3.0 = SDR white).
        let mut raw = Vec::new();
        for _ in 0..2 {
            for &ch in &[3.0_f32, 3.0, 3.0, 1.0] {
                raw.extend_from_slice(&f32_to_f16_bits(ch).to_le_bytes());
            }
        }

        let img =
            decode_scrgb_fp16_to_image(&raw, 2, 1, DXGI_MODE_ROTATION_IDENTITY, 240.0).unwrap();
        assert!(!img.is_hdr());
        assert_eq!(&img.as_bytes()[0..4], &[255, 255, 255, 255]);
    }
}
