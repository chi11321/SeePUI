app-title = SeePUI
app-subtitle = 截圖、標註、OCR與釘住

# 系統選單與狀態列托盤
menu-capture = 開始截圖
menu-pin-clipboard = 釘住剪貼簿
menu-code-image = 剪貼簿產生程式碼圖片
menu-settings = 設定…
menu-about = 關於SeePUI
menu-quit = 結束SeePUI
menu-edit = 編輯

# 關於視窗
about-title = 關於SeePUI
about-version = 版本{ $version }

# 操作
action-capture = 開始截圖
capture-permission-warning = 需授予螢幕錄製權限才能擷取桌面視窗
action-open-permission-settings = 前往授權
capture-accessibility-warning = 授予輔助使用權限可精準辨識網頁元素
action-open-accessibility-settings = 前往授權
action-close = 關閉
action-cancel = 取消
action-reset = 恢復預設
action-undo = 復原
action-redo = 重做
action-ocr = OCR辨識
action-ocr-copy-all = 複製全部
action-ocr-copy-selected = 複製選取
action-ocr-panel = 文字面板
action-ocr-exit = 離開OCR
action-scroll = 捲動截圖
action-scroll-next = 擷取下一頁
action-scroll-finish = 完成拼接
action-scroll-auto-up = 自動向上捲動
action-scroll-auto-down = 自動向下捲動
action-scroll-auto-stop = 停止自動捲動
action-scroll-preview = 即時預覽
action-scroll-reset = 重設長圖
action-scroll-edit = 完成並編輯
action-copy = 複製
action-save = 儲存
action-confirm = 確認
action-pin = 釘住

# OCR結果面板
ocr-panel-title = 辨識結果
ocr-lines-count = { $count }行
ocr-empty = 選區內未辨識到文字
ocr-recognizing = 正在辨識中…
ocr-downloading = 正在下載模型…
ocr-copied = 已複製
ocr-panel-hint = 點擊單行複製，或在圖中拖選文字

# 視窗控制
window-minimize = 最小化
window-maximize = 最大化
window-restore = 還原

# 標註工具
tool-line = 直線
tool-ellipse = 圓圈
tool-rect = 矩形
tool-arrow = 箭頭
tool-brush = 畫筆
tool-brush-mosaic = 馬賽克畫筆
tool-mosaic = 馬賽克
tool-text = 文字
toolbar-drag-handle = 拖曳工具列
toolbar-color = 顏色
toolbar-color-custom = 自訂顏色
toolbar-thickness = 粗細
scroll-status = 已拼接{ $frames }幀({ $width }×{ $height })
scroll-live-status = 捲動中·{ $frames }幀({ $width }×{ $height })
scroll-slow-down = 請放慢捲動速度
scroll-preview-title = 捲動長圖預覽
scroll-frame-title = 捲動區域

# 快速鍵錄製
hotkey-change = 修改
hotkey-recording = 請按下快速鍵

# 摘要
launcher-pins-count = 釘住：{ $count }

# 狀態提示
status-no-monitors = 未偵測到顯示器
status-capture-started = 截圖中
status-capture-permission-denied = 請在系統設定→隱私權與安全性→螢幕錄製中允許SeePUI
status-capture-failed = 截圖失敗：{ $error }
status-hotkey-error = 快速鍵註冊異常：{ $error }
status-autostart-error = 開機自啟設定失敗：{ $error }
status-scroll-stitched = 捲動拼接完成({ $frames }幀)
status-scroll-failed = 捲動拼接失敗：{ $error }
status-ocr-done = 辨識完成({ $backend })：{ $count }行
status-ocr-failed = 辨識失敗：{ $error }
status-copied-image = 已複製到剪貼簿
status-copied-text = 已複製辨識文字
status-saved-image = 已儲存到{ $path }
status-save-failed = 儲存圖片失敗：{ $error }
status-pinned = 已釘住#{ $id }
status-settings-save-failed = 儲存失敗：{ $error }
status-settings-reset = 已恢復預設設定

# 釘住視窗
pin-title = 釘住#{ $id }
pin-image-alt = 釘住圖片
pin-menu-copy = 複製圖片
pin-menu-reset-zoom = 原始大小
pin-menu-opacity = 不透明度
pin-copied = 已複製

# 截圖畫布
canvas-aria-label = 截圖畫布

# 設定分頁與選項
settings-tab-capture = 截圖
settings-tab-general = 一般
settings-tab-hotkeys = 快速鍵
settings-tab-ocr = OCR

settings-language = 介面語言
settings-language-system = 跟隨系統
settings-launch-at-login = 開機自動啟動
settings-show-on-launch = 啟動時顯示設定視窗
settings-save-dir = 儲存目錄
settings-save-dir-placeholder = 留空則每次詢問
settings-pick-dir = 選擇

settings-hotkey-capture = 截圖
settings-hotkey-pin = 釘住剪貼簿
settings-hotkey-code-image = 剪貼簿產生程式碼圖片

settings-ocr-backend = 辨識引擎
settings-ocr-backend-auto = 自動
settings-ocr-backend-apple = AppleVision
settings-ocr-backend-windows = Windows OCR
settings-ocr-backend-rust = 純Rust模型(ONNX)
settings-ocr-backend-franken = FrankenOCR(VLM)
settings-ocr-model-dir = 模型目錄
settings-ocr-model-dir-placeholder = 預設模型目錄
settings-ocr-download = 下載
settings-ocr-downloading = 正在下載({ $step }/{ $total })：{ $label }
settings-ocr-download-done = 模型下載完成
settings-ocr-download-failed = 下載失敗：{ $error }
settings-ocr-status-ready = 已就緒
settings-ocr-status-missing = 未下載模型

# 設定分組與說明
settings-capture-section = 快速截圖
settings-capture-tips = 截圖時按Tab切換選區，按F擷取全螢幕，按Enter直接複製，按Esc離開
settings-general-section = 基本設定
settings-save-section = 檔案儲存
settings-launch-at-login-desc = 登入系統時靜默啟動背景截圖服務與狀態列圖示，不彈出主視窗
settings-show-on-launch-desc = 手動啟動 SeePUI 時開啟本視窗；開機自動啟動時一律只在狀態列背景執行
settings-save-dir-desc = 留空則在每次儲存時彈出系統檔案對話框
settings-hotkeys-global-section = 全域快速鍵
settings-hotkeys-tools-section = 截圖工具快速鍵
settings-ocr-engine-section = 辨識引擎
settings-ocr-model-section = 本地模型
settings-ocr-model-desc = 下載後的離線模型檔案將儲存在此目錄中

settings-dir-button-hint = 左鍵選擇目錄，右鍵開啟目錄

# 螢光筆、浮水印與歷史紀錄
menu-history = 歷史紀錄
tool-highlighter = 螢光筆
tool-watermark = 浮水印
tool-watermark-placeholder = 浮水印文字
tool-watermark-tiled = 平鋪
tool-watermark-single = 單個
tool-watermark-opacity = 不透明度
settings-tab-history = 歷史紀錄
history-section-title = 截圖歷史
history-count = { $count }筆
history-empty = 尚無截圖紀錄
history-open-folder = 開啟目錄
history-clear = 清空
history-delete = 刪除
history-action-copy = 複製
history-action-save = 儲存
history-action-pin = 釘住
history-action-scroll = 捲動截圖

# 快捷鍵輸入與靜默OCR
hotkey-unassigned = 未設定
hotkey-edit-hint = 左鍵編輯，右鍵移除
settings-ocr-silent = 靜默OCR
settings-ocr-silent-desc = 截圖選區完成後自動在背景辨識文字，連按兩下圖中文字即可直接選取

# 儲存格式、HDR與非同步歷史載入
settings-save-format = 圖片格式
settings-jpeg-quality = JPEG品質
settings-capture-hdr = HDR截圖
settings-capture-hdr-desc = 在支援HDR的顯示器上儲存16位元HDRPNG以保留高光動態範圍
history-loading = 載入中…

# Updates
settings-update-section = 更新
settings-update-current = 目前版本 { $version }
settings-update-check = 檢查更新
settings-update-checking = 正在檢查…
settings-update-up-to-date = 已是最新版本
settings-update-available = 發現新版本 { $version }
settings-update-download = 前往下載
settings-update-failed = 檢查更新失敗：{ $error }
settings-update-install = 更新並重新啟動
settings-update-release-page = 發布頁面
settings-update-downloading = 正在下載…
settings-update-installing = 正在驗證並安裝更新…
settings-update-restarting = 更新完成，正在重新啟動…
settings-update-cancel = 取消
settings-update-retry = 重試
settings-update-install-failed = 更新失敗：{ $error }

# Toolbar settings tab
settings-tab-toolbar = 工具列
settings-toolbar-enabled-section = 已啟用工具
settings-toolbar-available-section = 所有工具
settings-toolbar-hint = 在兩個區域之間拖曳圖示即可啟用、停用或調整順序，點擊圖示可快速切換。
settings-toolbar-placeholder-enable = 將工具拖曳到此處以啟用
settings-toolbar-placeholder-disable = 將工具拖曳到此處以停用
settings-toolbar-icon-size = 圖示大小
settings-toolbar-drop-remove = 拖到此處移除
# Code Image
code-image-language-title = 選擇語言
code-image-language-desc = 無法自動辨識程式碼語言，請手動選擇後產生程式碼圖片。
code-image-language-field = 語言
code-image-language-confirm = 產生圖片
code-image-clipboard-empty = 剪貼簿中沒有可轉換的文字
code-image-failed = 產生程式碼圖片失敗：{ $error }
status-code-image-created = 程式碼圖片：{ $language }

# Code Image settings tab
settings-tab-code-image = 程式碼圖片
settings-code-image-font-section = 字型與排版
settings-code-image-font = 字型
settings-code-image-font-default = Geist Mono（內建）
settings-code-image-line-numbers = 行號
settings-code-image-line-numbers-desc = 在程式碼旁顯示行號欄
settings-code-image-style-section = 樣式與預覽
settings-code-image-background = 背景
settings-code-image-background-gradient = 漸層
settings-code-image-background-solid = 純色
settings-code-image-background-transparent = 透明
settings-code-image-preview-loading = 正在產生預覽…
settings-code-image-preview-alt = 程式碼圖片預覽
settings-code-image-theme = 主題
settings-code-image-colors-section = 自訂顏色
settings-code-image-colors-desc = 保持某個顏色不變即繼承目前主題的顏色
settings-code-image-colors-reset = 重設顏色
settings-code-image-color-background = 卡片背景
settings-code-image-color-title-bar = 標題列
settings-code-image-color-text = 文字
settings-code-image-color-keyword = 關鍵字
settings-code-image-color-type = 型別
settings-code-image-color-constant = 常數
settings-code-image-color-string = 字串
settings-code-image-color-number = 數字
settings-code-image-color-comment = 註解
settings-code-image-color-function = 函式
settings-code-image-color-property = 屬性
settings-code-image-color-operator = 運算子
settings-code-image-color-attribute = 特性 / 標註
settings-code-image-reset = 重設程式碼圖片設定

# 橡皮擦與靜默OCR通知
tool-eraser = 橡皮擦
ocr-silent-recognizing = 正在辨識文字…
ocr-silent-no-text = 未辨識到文字


# 系統列行為
settings-tray-section = 系統列行為
settings-tray-left-click = 左鍵點擊系統列
settings-tray-right-click = 右鍵點擊系統列
settings-tray-action-menu = 開啟選單

settings-hotkey-capture-fullscreen = 立即擷取全螢幕
