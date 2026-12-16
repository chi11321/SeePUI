<p align="center">
  <img src="./assets/readme/hero.svg" width="100%"
       alt="SeePUI — Cross-platform desktop screenshot, scrolling capture, annotation, offline OCR, and screen-pinning tool built with Rust and CPUI">
</p>

<p align="center">
  <a href="https://github.com/chi11321/SeePUI/actions/workflows/dev.yml"><img alt="CI" src="https://github.com/chi11321/SeePUI/actions/workflows/dev.yml/badge.svg?branch=dev"></a>
  <a href="LICENSE"><img alt="License" src="https://img.shields.io/badge/license-Apache--2.0-blue.svg"></a>
  <img alt="Platform" src="https://img.shields.io/badge/platform-macOS%20%7C%20Linux%20%7C%20Windows-lightgrey.svg">
  <img alt="Rust" src="https://img.shields.io/badge/rust-1.89%2B-orange.svg">
</p>

<p align="center">
  <a href="README.md">English</a> · <a href="README_zh-CN.md">简体中文</a>
</p>

---

**SeePUI** (pronounced the same as **CPUI**) is a lightweight, cross-platform desktop screenshot, scrolling capture, annotation, offline OCR, and screen-pinning tool built with **Rust** and **[CPUI](https://crates.io/crates/cpui)**.

## Features

<p align="center">
  <img src="./assets/readme/features.svg" width="100%"
       alt="SeePUI core features: smart capture, bidirectional scrolling capture, annotation tools, offline OCR, pin to screen, and flexible export with HDR and async history">
</p>

- **Smart Region & Window Capture** — Multi-monitor screenshot overlay with automatic window/UI element snapping and color picker.
- **Bidirectional Scrolling Screenshot** — Up & down long-screenshot stitching with manual scrolling or hands-free auto-scroll and live preview.
- **Annotation & Editing** — Rectangle, ellipse, arrow, line, pen, highlighter, mosaic/blur, step counter, text, and watermark tools with undo/redo.
- **Built-in Offline OCR** — Recognize text directly on captured regions, including silent background OCR and quick text selection/copy.
- **Pin to Screen** — Float any screenshot or clipboard image always on top with zoom, opacity adjustment, and quick copy/save.
- **Multi-Format Export & HDR** — Copy to clipboard or save as PNG, JPEG, WebP, BMP, or TIFF, with optional HDR capture support.
- **Async History & System Tray** — Browse capture history without blocking the UI, customize global hotkeys, and run quietly in the menu bar / tray.
- **Multi-language & Themes** — English, 简体中文, 繁體中文, and 日本語 with Light, Dark, and System themes.

## Download

Grab the latest build from the [Releases](https://github.com/chi11321/SeePUI/releases) page:

| Platform | Download | Notes |
| --- | --- | --- |
| macOS (Apple Silicon) | `SeePUI-v*-macos-aarch64.dmg` | Open the `.dmg` and drag `SeePUI.app` to `/Applications` |
| macOS (Intel) | `SeePUI-v*-macos-x86_64.dmg` | Open the `.dmg` and drag `SeePUI.app` to `/Applications` |
| Linux (x64) | `SeePUI-v*-linux-x86_64.AppImage` | `chmod +x` and run; runtime libraries are bundled |
| Linux (arm64) | `SeePUI-v*-linux-aarch64.AppImage` | `chmod +x` and run; runtime libraries are bundled |
| Windows (x64) | `SeePUI-v*-windows-x86_64.zip` | Extract and run `SeePUI.exe` |
| Windows (arm64) | `SeePUI-v*-windows-aarch64.zip` | Extract and run `SeePUI.exe` |

### Standard vs. `-without-ocr` Builds

Each release provides both a **standard** build and a smaller **`-without-ocr`** build (built with `--no-default-features`, omitting the bundled local ONNX / FrankenOCR runtimes):

| Variant | Included OCR Engines | macOS | Windows | Linux |
| --- | --- | --- | --- | --- |
| **Standard** (`SeePUI-v*-<os>-<arch>.*`) | OS-native OCR + Pure-Rust ONNX (`tract`, PP-OCRv5/v6) + FrankenOCR | Apple Vision + downloadable local models | Windows OCR (WinRT) + downloadable local models | Downloadable local models |
| **Lightweight** (`SeePUI-v*-<os>-<arch>-without-ocr.*`) | OS-native OCR only (smaller binary) | Apple Vision (built-in) | Windows OCR (WinRT, built-in) | OCR disabled |

> **Recommendation:** On **macOS** and **Windows**, `-without-ocr` still gives you built-in system OCR with a much smaller binary size—pick the standard build only if you want local ONNX / FrankenOCR models. On **Linux**, choose the standard build if you need OCR.

> **macOS note:** Grant **Screen Recording** for capturing screens, and **Accessibility** for UI element snapping, global shortcuts, and auto-scroll. If macOS shows a "cannot verify developer" warning on first launch, run:
>
> ```bash
> xattr -cr /Applications/SeePUI.app
> ```

## Build from Source

Requires **Rust 1.89+**:

```bash
git clone https://github.com/chi11321/SeePUI.git
cd SeePUI

# Run with the settings window visible
cargo run -- --show

# Build release binary (standard, with local ONNX / FrankenOCR engines)
cargo build --release --bin SeePUI

# Build lightweight release binary (`-without-ocr`, OS-native OCR only)
cargo build --release --no-default-features --bin SeePUI
```

### Package Installers

Install [cargo-bundle](https://github.com/burtonageo/cargo-bundle) (`0.12+`):

```bash
cargo install cargo-bundle --locked
```

| Platform | Command | Output |
| --- | --- | --- |
| macOS | `cargo bundle -p seepui-app --release --format dmg` | `.dmg` |
| Linux | `cargo bundle -p seepui-app --release --format appimage` | `.AppImage` |
| Windows | `cargo build --release --bin SeePUI` | `SeePUI.exe` (icon embedded) |

## Credits

- Built with **[CPUI](https://crates.io/crates/cpui)**.
- Interface icons are provided by **[Lucide](https://lucide.dev/)**, licensed under the **[ISC License](https://lucide.dev/license)**.

## License

[Apache License 2.0](LICENSE) · Copyright © 2026 ch1ll321
