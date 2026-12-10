# SeePUI

English | [简体中文](README_zh-CN.md)

A lightweight, cross-platform desktop screenshot, scrolling capture, annotation, OCR, and screen-pinning utility built with **Rust** and **[CPUI](https://crates.io/crates/cpui)**.

## Features

- **Smart Region & Window Capture** — Multi-monitor screenshot overlay with automatic window/UI element snapping, pixel magnifier, and color picker.
- **Scrolling Screenshot** — Bidirectional (up & down) long screenshot stitching with manual scrolling or hands-free auto-scroll and live preview.
- **Annotation & Editing** — Rectangle, ellipse, arrow, line, freehand pen, highlighter, mosaic/blur, step counter, text, and watermark tools with undo/redo.
- **Built-in OCR** — Offline text recognition directly on captured regions, including silent background OCR and quick text selection/copy.
- **Pin to Screen** — Float any screenshot or clipboard image on top of all windows with smooth zoom, opacity adjustment, and quick copy/save.
- **Flexible Export** — Copy to clipboard or save as PNG, JPEG, WebP, BMP, or TIFF, with optional HDR capture support.
- **Capture History & Tray** — Browse recent screenshots without blocking the UI, customize global hotkeys, and keep SeePUI running quietly in the menu bar / system tray.
- **Multi-language & Themes** — English, 简体中文, 繁體中文, and 日本語 with Light, Dark, and System themes.

## Download

Prebuilt binaries for **Windows**, **macOS**, and **Linux** (`amd64` and `arm64`) are available on the [Releases](https://github.com/chi11321/SeePUI/releases) page:

| Platform | Architectures | Package |
| --- | --- | --- |
| Windows | `amd64`, `arm64` | `.zip` |
| macOS | `amd64`, `arm64` | `.tar.gz` (`SeePUI.app`) |
| Linux | `amd64`, `arm64` | `.tar.gz` |

> **macOS permissions:** Grant **Screen Recording** for capturing screens, and **Accessibility** if you want smart UI element snapping, global shortcuts, or auto-scroll.

## Build from Source

Requires Rust `1.89+`:

```bash
# Run directly with the settings window visible
cargo run -- --show

# Build release binary
cargo build --release --bin SeePUI
```

For architecture and contributor details, see [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md).

## License

Licensed under the [Apache License 2.0](LICENSE).
