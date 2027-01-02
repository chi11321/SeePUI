app-title = SeePUI
app-subtitle = 截图、标注、OCR与钉住

# 系统菜单与状态栏托盘
menu-capture = 开始截图
menu-pin-clipboard = 钉住剪贴板
menu-code-image = 剪贴板生成代码图片
menu-settings = 设置…
menu-about = 关于SeePUI
menu-quit = 退出SeePUI
menu-edit = 编辑

# 关于窗口
about-title = 关于SeePUI
about-version = 版本{ $version }

# 操作
action-capture = 开始截图
capture-permission-warning = 需授予录屏权限才能截取桌面窗口
action-open-permission-settings = 前往授权
capture-accessibility-warning = 授予辅助功能权限可精准识别网页元素
action-open-accessibility-settings = 前往授权
action-close = 关闭
action-cancel = 取消
action-reset = 恢复默认
action-undo = 撤销
action-redo = 重做
action-ocr = OCR识字
action-ocr-copy-all = 复制全部
action-ocr-copy-selected = 复制选中
action-ocr-panel = 文本面板
action-ocr-exit = 退出OCR
action-scroll = 滚动截图
action-scroll-next = 捕获下一屏
action-scroll-finish = 完成拼接
action-scroll-auto-up = 自动向上滚动
action-scroll-auto-down = 自动向下滚动
action-scroll-auto-stop = 停止自动滚动
action-scroll-preview = 实时预览
action-scroll-reset = 重置长图
action-scroll-edit = 完成并编辑
action-copy = 复制
action-save = 保存
action-confirm = 确认
action-pin = 钉住

# OCR结果面板
ocr-panel-title = 识别结果
ocr-lines-count = { $count }行
ocr-empty = 选区内未识别到文字
ocr-recognizing = 正在识别中…
ocr-downloading = 正在自动下载模型…
ocr-copied = 已复制
ocr-panel-hint = 点击单行复制，或在图中拖选文字

# 窗口控制（Windows/Linux自绘标题栏）
window-minimize = 最小化
window-maximize = 最大化
window-restore = 还原

# 标注工具（用于图标提示与无障碍）
tool-line = 横线
tool-ellipse = 圆圈
tool-rect = 矩形
tool-arrow = 箭头
tool-brush = 画笔
tool-brush-mosaic = 马赛克画笔
tool-mosaic = 马赛克
tool-text = 文字
toolbar-drag-handle = 拖动工具栏
toolbar-color = 颜色
toolbar-color-custom = 自定义颜色
toolbar-thickness = 粗细
scroll-status = 已拼接{ $frames }帧({ $width }×{ $height })
scroll-live-status = 滚动中·{ $frames }帧({ $width }×{ $height })
scroll-slow-down = 请放慢滚动速度
scroll-preview-title = 滚动长图预览
scroll-frame-title = 滚动区域

# 快捷键录制
hotkey-change = 修改
hotkey-recording = 请按下快捷键

# 摘要
launcher-pins-count = 钉住：{ $count }

# 状态提示
status-no-monitors = 未检测到显示器
status-capture-started = 截图中
status-capture-permission-denied = 请在系统设置→隐私与安全性→录屏与系统录音中允许SeePUI录屏
status-capture-failed = 截图失败：{ $error }
status-hotkey-error = 快捷键注册异常：{ $error }
status-autostart-error = 开机自启设置失败：{ $error }
status-scroll-stitched = 滚动拼接完成({ $frames }帧)
status-scroll-failed = 滚动拼接失败：{ $error }
status-ocr-done = 识别完成({ $backend })：{ $count }行
status-ocr-failed = 识别失败：{ $error }
status-copied-image = 已复制到剪贴板
status-copied-text = 已复制识别文字
status-saved-image = 已保存到{ $path }
status-save-failed = 保存图片失败：{ $error }
status-pinned = 已钉住#{ $id }
status-settings-save-failed = 保存失败：{ $error }
status-settings-reset = 已恢复默认设置

# 钉住窗口
pin-title = 钉住#{ $id }
pin-image-alt = 钉住图片
pin-menu-copy = 复制图片
pin-menu-reset-zoom = 原始大小
pin-menu-opacity = 不透明度
pin-copied = 已复制

# 截图画布
canvas-aria-label = 截图画布

# 设置页签与选项
settings-tab-capture = 截图
settings-tab-general = 通用
settings-tab-hotkeys = 快捷键
settings-tab-ocr = OCR

settings-language = 界面语言
settings-language-system = 跟随系统
settings-launch-at-login = 开机自启
settings-show-on-launch = 启动时显示设置窗口
settings-save-dir = 保存目录
settings-save-dir-placeholder = 留空则每次询问
settings-pick-dir = 选择

settings-hotkey-capture = 截图
settings-hotkey-pin = 钉住剪贴板
settings-hotkey-code-image = 剪贴板生成代码图片

settings-ocr-backend = 识别引擎
settings-ocr-backend-auto = 自动
settings-ocr-backend-apple = AppleVision
settings-ocr-backend-windows = Windows OCR
settings-ocr-backend-rust = 纯Rust模型(ONNX)
settings-ocr-backend-franken = FrankenOCR(VLM)
settings-ocr-model-dir = 模型目录
settings-ocr-model-dir-placeholder = 默认模型目录
settings-ocr-download = 下载
settings-ocr-downloading = 正在下载({ $step }/{ $total })：{ $label }
settings-ocr-download-done = 模型下载完成
settings-ocr-download-failed = 下载失败：{ $error }
settings-ocr-status-ready = 已就绪
settings-ocr-status-missing = 未下载模型

# 设置页分组与说明
settings-capture-section = 快捷截图
settings-capture-tips = 截图时按Tab切换选区，按F截取全屏，回车直接复制，按Esc退出
settings-general-section = 基础设置
settings-save-section = 文件保存
settings-launch-at-login-desc = 登录系统时静默启动后台截图服务与状态栏图标，不弹出主窗口
settings-show-on-launch-desc = 手动启动 SeePUI 时打开本窗口；开机自启时始终只在状态栏后台运行
settings-save-dir-desc = 留空则在每次保存时弹出系统文件对话框
settings-hotkeys-global-section = 全局快捷键
settings-hotkeys-tools-section = 截图工具快捷键
settings-ocr-engine-section = 识别引擎
settings-ocr-model-section = 本地模型
settings-ocr-model-desc = 下载后的离线模型文件将保存在此目录中

settings-dir-button-hint = 左键选择目录，右键打开目录

# 荧光笔、水印与历史记录
menu-history = 历史记录
tool-highlighter = 荧光笔
tool-watermark = 水印
tool-watermark-placeholder = 水印文字
tool-watermark-tiled = 平铺
tool-watermark-single = 单个
tool-watermark-opacity = 不透明度
settings-tab-history = 历史记录
history-section-title = 截图历史
history-count = { $count }条
history-empty = 暂无截图记录
history-open-folder = 打开目录
history-clear = 清空
history-delete = 删除
history-action-copy = 复制
history-action-save = 保存
history-action-pin = 钉住
history-action-scroll = 滚动截图

# 快捷键输入与静默OCR
hotkey-unassigned = 未设置
hotkey-edit-hint = 左键编辑，右键移除
settings-ocr-silent = 静默OCR
settings-ocr-silent-desc = 截图选区完成后自动在后台识别文字，双击图中文字即可直接选中

# 保存格式、HDR与异步历史加载
settings-save-format = 图片格式
settings-jpeg-quality = JPEG质量
settings-capture-hdr = HDR截图
settings-capture-hdr-desc = 在支持HDR的显示器上保存16位HDRPNG以保留高光动态范围
history-loading = 加载中…

# Updates
settings-update-section = 更新
settings-update-current = 当前版本 { $version }
settings-update-check = 检查更新
settings-update-checking = 正在检查…
settings-update-up-to-date = 已是最新版本
settings-update-available = 发现新版本 { $version }
settings-update-download = 前往下载
settings-update-failed = 检查更新失败：{ $error }
settings-update-install = 更新并重启
settings-update-release-page = 发布页
settings-update-downloading = 正在下载…
settings-update-installing = 正在校验并安装更新…
settings-update-restarting = 更新完成，正在重启…
settings-update-cancel = 取消
settings-update-retry = 重试
settings-update-install-failed = 更新失败：{ $error }

# Toolbar settings tab
settings-tab-toolbar = 工具栏
settings-toolbar-enabled-section = 已启用工具
settings-toolbar-available-section = 所有工具
settings-toolbar-hint = 在两个区域之间拖动图标即可启用、禁用或调整顺序，点击图标可快速切换。
settings-toolbar-placeholder-enable = 将工具拖动到此处以启用
settings-toolbar-placeholder-disable = 将工具拖动到此处以禁用
settings-toolbar-icon-size = 图标大小
settings-toolbar-drop-remove = 拖到此处移除
# Code Image
code-image-language-title = 选择语言
code-image-language-desc = 未能自动识别代码语言，请手动选择后生成代码图片。
code-image-language-field = 语言
code-image-language-confirm = 生成图片
code-image-clipboard-empty = 剪贴板中没有可转换的文本
code-image-failed = 生成代码图片失败：{ $error }
status-code-image-created = 代码图片：{ $language }

# Code Image settings tab
settings-tab-code-image = 代码图片
settings-code-image-font-section = 字体与排版
settings-code-image-font = 字体
settings-code-image-font-default = Geist Mono（内置）
settings-code-image-line-numbers = 行号
settings-code-image-line-numbers-desc = 在代码旁显示行号栏
settings-code-image-style-section = 样式与预览
settings-code-image-background = 背景
settings-code-image-background-gradient = 渐变
settings-code-image-background-solid = 纯色
settings-code-image-background-transparent = 透明
settings-code-image-preview-loading = 正在生成预览…
settings-code-image-preview-alt = 代码图片预览
settings-code-image-theme = 主题
settings-code-image-colors-section = 自定义颜色
settings-code-image-colors-desc = 保持某个颜色不变即继承当前主题的颜色
settings-code-image-colors-reset = 重置颜色
settings-code-image-color-background = 卡片背景
settings-code-image-color-title-bar = 标题栏
settings-code-image-color-text = 文本
settings-code-image-color-keyword = 关键字
settings-code-image-color-type = 类型
settings-code-image-color-constant = 常量
settings-code-image-color-string = 字符串
settings-code-image-color-number = 数字
settings-code-image-color-comment = 注释
settings-code-image-color-function = 函数
settings-code-image-color-property = 属性
settings-code-image-color-operator = 运算符
settings-code-image-color-attribute = 特性 / 注解
settings-code-image-reset = 重置代码图片设置

# 橡皮擦与静默OCR通知
tool-eraser = 橡皮擦
ocr-silent-recognizing = 正在识别文字…
ocr-silent-no-text = 未识别到文字


# 托盘行为
settings-tray-section = 托盘行为
settings-tray-left-click = 左键点击托盘
settings-tray-right-click = 右键点击托盘
settings-tray-action-menu = 打开菜单

settings-hotkey-capture-fullscreen = 立即截图全屏
