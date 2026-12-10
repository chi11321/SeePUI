<p align="center">
  <img src="./assets/readme/hero.zh-CN.svg" width="100%"
       alt="SeePUI — 基于 Rust 与 CPUI 构建的跨平台桌面截图、长截图、标注、离线 OCR 与贴图工具">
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

**SeePUI**（读音与 **CPUI** 相同）是基于 **Rust** 与 **[CPUI](https://crates.io/crates/cpui)** 构建的轻量级跨平台桌面截图工具，集智能截图、双向长截图、标注编辑、离线 OCR 与贴图置顶于一身。

> Gemini Neon做到了，她不是蛆

## 核心功能

<p align="center">
  <img src="./assets/readme/features.zh-CN.svg" width="100%"
       alt="SeePUI 核心功能：多屏智能截图、双向滚动长截图、标注编辑、离线 OCR、屏幕贴图置顶、多格式导出与历史记录">
</p>

- **多屏智能截图** — 支持多显示器截图，自动识别窗口与界面元素边界，内置快捷取色器。
- **双向滚动长截图** — 支持上下双向滚动拼接，提供手动滚动与自动滚动模式及实时预览。
- **丰富标注编辑** — 矩形、椭圆、箭头、直线、画笔、荧光笔、马赛克、序号标记、文字与水印，支持撤销/重做。
- **内置离线 OCR** — 直接识别截图区域中的文字，支持静默识别与快速划词复制。
- **屏幕贴图（Pin）** — 将截图或剪贴板图片置顶悬浮显示，支持滚轮缩放、透明度调节与快捷保存/复制。
- **多格式导出与 HDR** — 支持一键复制到剪贴板，或保存为 PNG、JPEG、WebP、BMP、TIFF，并支持可选 HDR 截图。
- **异步历史与托盘常驻** — 异步浏览历史截图不卡顿，支持自定义全局快捷键，静默驻留系统托盘 / 菜单栏。
- **多语言与主题** — 支持简体中文、繁體中文、English、日本語，支持浅色、深色与跟随系统主题。

## 下载安装

前往 [Releases](https://github.com/chi11321/SeePUI/releases) 页面下载对应平台的安装包：

| 平台 | 下载文件 | 说明 |
| --- | --- | --- |
| macOS (Apple Silicon) | `SeePUI-v*-macos-aarch64.dmg` | 打开 `.dmg` 将 `SeePUI.app` 拖入 `/Applications` |
| macOS (Intel) | `SeePUI-v*-macos-x86_64.dmg` | 打开 `.dmg` 将 `SeePUI.app` 拖入 `/Applications` |
| Linux (x64) | `SeePUI-v*-linux-x86_64.AppImage` | `chmod +x` 后直接运行，已打包运行库 |
| Linux (arm64) | `SeePUI-v*-linux-aarch64.AppImage` | `chmod +x` 后直接运行，已打包运行库 |
| Windows (x64) | `SeePUI-v*-windows-x86_64.zip` | 解压后运行 `SeePUI.exe` |
| Windows (arm64) | `SeePUI-v*-windows-aarch64.zip` | 解压后运行 `SeePUI.exe` |

> **macOS 提示：** 截图需要授予 **屏幕录制** 权限；如需智能元素识别、全局快捷键与自动滚动，请同时授予 **辅助功能** 权限。若首次打开提示"无法验证开发者"，可执行：
>
> ```bash
> xattr -cr /Applications/SeePUI.app
> ```

## 从源码构建

需要 **Rust 1.89+**：

```bash
git clone https://github.com/chi11321/SeePUI.git
cd SeePUI

# 运行并打开设置窗口
cargo run -- --show

# 编译 Release 版本
cargo build --release --bin SeePUI
```

### 打包各平台安装包

先安装 [cargo-bundle](https://github.com/burtonageo/cargo-bundle)（需 `0.12+`）：

```bash
cargo install cargo-bundle --locked
```

| 平台 | 命令 | 产物 |
| --- | --- | --- |
| macOS | `cargo bundle -p seepui-app --release --format dmg` | `.dmg` |
| Linux | `cargo bundle -p seepui-app --release --format appimage` | `.AppImage` |
| Windows | `cargo build --release --bin SeePUI` | `SeePUI.exe`（已内嵌图标） |

## 致谢与图标许可

- UI 框架基于 **[CPUI](https://crates.io/crates/cpui)**。
- 界面图标采用 **[Lucide](https://lucide.dev/)**，遵循 **[ISC License](https://lucide.dev/license)** 许可协议。

## 开源协议

[Apache License 2.0](LICENSE) · Copyright © 2026 ch1ll321
