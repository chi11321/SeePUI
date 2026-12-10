# SeePUI

[English](README.md) | 简体中文

基于 **Rust** 与 **[CPUI](https://crates.io/crates/cpui)** 构建的轻量级跨平台桌面截图工具，支持智能截图、长截图、标注编辑、离线 OCR 与贴图置顶。

## 核心功能

- **多屏智能截图** — 支持多显示器截图，自动识别窗口与界面元素边界，内置放大镜与取色器。
- **滚动长截图** — 支持上下双向滚动拼接，提供手动滚动与自动滚动模式及实时预览。
- **丰富标注编辑** — 矩形、椭圆、箭头、直线、画笔、荧光笔、马赛克、序号标记、文字与水印，支持撤销/重做。
- **内置离线 OCR** — 直接识别截图区域中的文字，支持静默识别与快速选词复制。
- **屏幕贴图（Pin）** — 将截图或剪贴板图片置顶悬浮显示，支持滚轮缩放、透明度调节与快捷保存/复制。
- **多格式导出与 HDR** — 支持一键复制到剪贴板，或保存为 PNG、JPEG、WebP、BMP、TIFF，并支持可选 HDR 截图。
- **截图历史与托盘常驻** — 异步浏览历史截图不卡顿，支持自定义全局快捷键，静默驻留系统托盘 / 菜单栏。
- **多语言与主题** — 支持简体中文、繁體中文、English、日本語，支持浅色、深色与跟随系统主题。

## 下载安装

前往 [Releases](https://github.com/chi11321/SeePUI/releases) 页面下载对应平台的预编译包（支持 **Windows / macOS / Linux** 的 `amd64` 与 `arm64`）：

| 平台 | 架构 | 安装包 |
| --- | --- | --- |
| Windows | `amd64`、`arm64` | `.zip` |
| macOS | `amd64`、`arm64` | `.tar.gz`（`SeePUI.app`） |
| Linux | `amd64`、`arm64` | `.tar.gz` |

> **macOS 权限说明：** 截图需要授予 **屏幕录制** 权限；如需智能元素识别、全局快捷键与自动滚动，请同时授予 **辅助功能** 权限。

## 从源码构建

需要 Rust `1.89+`：

```bash
# 运行并打开设置窗口
cargo run -- --show

# 编译 Release 版本
cargo build --release --bin SeePUI
```

如需了解项目结构，可查看 [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md)。

## 开源协议

基于 [Apache License 2.0](LICENSE) 开源。
