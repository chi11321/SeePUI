# SeePUI Architecture & Platform Notes

## 1. Workspace Crates & Module Convention

> **Module Layout Convention**: Do **not** use `mod.rs`. Use Rust 2018+ module layout (`<module>.rs` alongside a `<module>/` directory, e.g., `platform.rs` + `platform/{macos.rs, generic.rs}`).

```
SeePUI/
├── Cargo.toml                        # Workspace manifest + tuned dev/release profiles
├── README.md / README_zh-CN.md       # English & Chinese user documentation
├── docs/ARCHITECTURE.md              # Architecture & platform internals
├── .github/workflows/
│   ├── ci.yml                        # PR / push check & test across Linux, macOS, Windows
│   └── release.yml                   # 6-target release builds (win/mac/linux × amd64/arm64)
└── crates/
    ├── seepui-core/                  # RgbaImage, multi-format encoder (PNG/JPEG/WebP/BMP/TIFF),
    │                                 # HDR PQ/CICP encoding, TOML AppConfig, HistoryStore
    ├── seepui-capture/               # Fast macOS CGDisplay capture, HDR ScreenCaptureKit capture,
    │                                 # SmartSelector (AX/UIA/X11 + visual blocks),
    │                                 # PagedRows disk-backed canvas & bidirectional ScrollStitcher
    ├── seepui-editor/                # Vector/Mosaic/Highlighter/Watermark/Text annotations,
    │                                 # secondary editing, Undo/Redo, CPU rasterizer
    ├── seepui-ocr/                   # Apple Vision (macOS), pure-Rust ONNX PaddleOCR + downloader,
    │                                 # OcrSelection for on-image word/drag selection
    ├── seepui-platform/              # Clipboard, global hotkeys, system tray, autostart,
    │                                 # native overlay promotion, cursor warp, wheel injection,
    │                                 # OS heap release (`malloc_zone_pressure_relief` / `malloc_trim`)
    └── seepui-app/                   # CPUI multi-window background-resident desktop application
        ├── assets/brand/             # Embedded brand SVG icon (`seepui-icon.svg`)
        ├── assets/icons/             # Lucide SVG icon set rasterized via `resvg`
        ├── locales/                  # 11 Fluent (.ftl) translation bundles
        └── src/
            ├── main.rs               # Background entry (`cpui::run_in_background`), Windows GUI subsystem
            ├── app.rs                # Multi-window coordinator, async workers (scroll/OCR/history/AX)
            ├── i18n.rs               # Fluent catalog install & runtime language switching
            ├── icons.rs              # Lucide & brand SVG rasterizer + themed Bitmap cache
            ├── shortcut_ui.rs        # Winc-style visual keycap recorder (LMB record / RMB clear)
            ├── state.rs              # AppState, CaptureSession (scrim fade), LiveScrollSession, PinWindowState
            ├── text_raster.rs        # On-image text & watermark rasterization
            ├── windows.rs            # Window module index
            └── windows/              # settings.rs, about.rs, capture_overlay.rs (+ paint/toolbar),
                                      # scroll_capture.rs, pin.rs
```

## 2. Capture Pipeline & Memory Architecture

1. **Parallel Freeze-Frame Startup**:
   - `prepare_capture_session` runs window enumeration and per-monitor captures concurrently via `std::thread::scope`.
   - On macOS, `macos_fast_capture_monitor` grabs `CGDisplayCreateImage` (falling back to `CGWindowListCreateImage` for rotated displays) inside an `autoreleasepool` and converts BGRA→RGBA in parallel across CPU cores.
   - Optional HDR mode inspects display headroom (`NSScreen.maximumExtendedDynamicRangeColorComponentValue`) before invoking ScreenCaptureKit `16F` capture and PQ/CICP encoding.
2. **Smooth Background Scrim Transitions**:
   - `CaptureSession` tracks `entered_at` and `closing` timestamps with cubic ease-out curves (140 ms fade-in `0 → 0.45`, 120 ms fade-out `0.45 → 0`).
   - On Cancel or Confirm/Copy, the clipboard/history action runs immediately, the floating toolbar hides instantly, and the overlay fades out seamlessly before closing.
3. **Zero-Waste Memory Lifecycle**:
   - During `Selecting`, overlays render directly from each monitor's `Arc<RgbaImage>` without cloning into `EditorDocument`.
   - Upon `lock_to_monitor()`, the active monitor's buffer moves into `EditorDocument`, unselected displays' buffers & overlays are dropped immediately, and underlay mosaic baking remains lazy (`Option<RgbaImage>`).
   - Pin windows hold only GPU `Bitmap` + compressed/clipboard handoff and invoke `seepui_platform::release_unused_memory()` on close/finish.
   - History thumbnails load asynchronously on a dedicated background worker with generation-based cancellation and clear immediately when Settings closes.

## 3. Bidirectional Scrolling Capture & Auto-Scroll

- **Disk-Backed Storage (`PagedRows`)**: Splits tall canvases into 512-row segments with a 32 MiB hot RAM budget and 48 MiB LRU read cache. Cold segments spill to `seepui-scroll-*` files in `std::env::temp_dir()` and self-delete on `Drop` (with startup sweep for crash orphans). Both downward appends and upward prepends are `O(new_rows)`.
- **Bidirectional Alignment (`ScrollStitcher`)**:
  - Symmetric signed search over `[-max_shift..=+max_shift]` via 4× coarse gradient-weighted profiles refined with 8-band fine MAD, inlier ratios, static-column trimming, and momentum disambiguation.
  - Dual-anchor commit (`committed` + `prev`) prevents micro-scroll drift, commits far apex frames on direction reversals, absorbs rubber-band bounces/revisits without duplication, places seams along minimum-difference overlap rows, and strips sticky headers/footers via multi-frame consensus voting.
- **Auto-Scroll (`ScrollInputGuard` + Continuous Pulser)**:
  - Warps the physical pointer into the capture region (essential on macOS where HID wheel events route strictly to the window under the physical cursor) and restores the cursor cleanly on stop/boundary/cancel unless the user deliberately moved the pointer (> 20 px).
  - Dedicated background pulser injects smooth pixel wheel events on macOS (60 Hz cadence) and targeted `WM_MOUSEWHEEL` (with `SendInput` fallback) on Windows / XTest on Linux, adapting speed gain dynamically on large displacements or `LowMatch` events.

## 4. OCR Strategy

| Platform | Default Backend | Technology | Notes |
| --- | --- | --- | --- |
| **macOS** | `AppleVisionOcr` | `objc2-vision` (`VNRecognizeTextRequest`) | Native Vision OCR with accurate CJK + Latin line quads; optional Silent OCR runs in the background upon region selection. |
| **Windows / Linux** | `PureRustOcr` | `pure-onnx-ocr` (PP-OCRv5/v6 on `tract`) | Pure-Rust inference with zero C++/OpenCV runtime dependency and built-in model auto-downloader. |

## 5. CI/CD Release Matrix (`.github/workflows/release.yml`)

Triggered on `v*` tags or manual `workflow_dispatch`, producing signed/packaged archives plus `SHA256SUMS.txt` across 6 targets:

- **Windows**: `x86_64-pc-windows-msvc` (`windows-latest`), `aarch64-pc-windows-msvc` (`windows-11-arm`) → `.zip`
- **macOS**: `x86_64-apple-darwin` & `aarch64-apple-darwin` (both built on `macos-14` using Apple's universal SDK) → ad-hoc signed `SeePUI.app` in `.tar.gz`
- **Linux**: `x86_64-unknown-linux-gnu` (`ubuntu-24.04`), `aarch64-unknown-linux-gnu` (`ubuntu-24.04-arm`) → `.tar.gz` with binary, `.desktop` entry, and SVG icon
