app-title = SeePUI
app-subtitle = Screenshot, annotate, OCR, and pin

# System menu & tray
menu-capture = Capture
menu-pin-clipboard = Pin Clipboard
menu-code-image = Code Image from Clipboard
menu-settings = Settings…
menu-about = About SeePUI
menu-quit = Quit SeePUI
menu-edit = Edit

# About window
about-title = About SeePUI
about-version = Version { $version }

# Actions
action-capture = Start Capture
capture-permission-warning = Screen Recording permission is required to capture windows
action-open-permission-settings = Grant Access
capture-accessibility-warning = Accessibility permission enables exact webpage element snapping
action-open-accessibility-settings = Grant Access
action-close = Close
action-cancel = Cancel
action-reset = Reset
action-undo = Undo
action-redo = Redo
action-ocr = OCR
action-ocr-copy-all = Copy All
action-ocr-copy-selected = Copy Selected
action-ocr-panel = Text Panel
action-ocr-exit = Exit OCR
action-scroll = Scrolling Capture
action-scroll-next = Capture Next Frame
action-scroll-finish = Finish Stitch
action-scroll-auto-up = Auto Scroll Up
action-scroll-auto-down = Auto Scroll Down
action-scroll-auto-stop = Stop Auto Scroll
action-scroll-preview = Live Preview
action-scroll-reset = Reset
action-scroll-edit = Finish & Edit
action-copy = Copy
action-save = Save
action-confirm = Confirm
action-pin = Pin

# OCR results panel
ocr-panel-title = Recognized Text
ocr-lines-count = { $count } lines
ocr-empty = No text recognized in selection
ocr-recognizing = Recognizing…
ocr-downloading = Downloading OCR models…
ocr-copied = Copied
ocr-panel-hint = Click a line to copy, or drag across text on the image

# Window chrome (Win/Linux)
window-minimize = Minimize
window-maximize = Maximize
window-restore = Restore

# Annotation tools (tooltips & accessibility)
tool-line = Line
tool-ellipse = Circle
tool-rect = Rectangle
tool-arrow = Arrow
tool-brush = Brush
tool-brush-mosaic = Mosaic Brush
tool-mosaic = Mosaic
tool-text = Text
toolbar-drag-handle = Drag toolbar
toolbar-color = Color
toolbar-color-custom = Custom Color
toolbar-thickness = Thickness
scroll-status = { $frames } frames ({ $width }×{ $height })
scroll-live-status = Scrolling · { $frames } frames ({ $width }×{ $height })
scroll-slow-down = Slow down scrolling
scroll-preview-title = Scroll Preview
scroll-frame-title = Scroll Region

# Hotkey recorder
hotkey-change = Record
hotkey-recording = Press keys...

# Summary
launcher-pins-count = Pins: { $count }

# Status messages
status-no-monitors = No monitor found
status-capture-started = Capturing
status-capture-permission-denied = Grant Screen Recording permission in System Settings > Privacy & Security.
status-capture-failed = Capture failed: { $error }
status-hotkey-error = Global hotkey warning: { $error }
status-autostart-error = Autostart update failed: { $error }
status-scroll-stitched = Stitched { $frames } frames
status-scroll-failed = Scroll stitch failed: { $error }
status-ocr-done = OCR done ({ $backend }): { $count }
status-ocr-failed = OCR failed: { $error }
status-copied-image = Copied to clipboard
status-copied-text = Copied recognized text
status-saved-image = Saved to { $path }
status-save-failed = Save image failed: { $error }
status-pinned = Pinned #{ $id }
status-settings-save-failed = Save failed: { $error }
status-settings-reset = Defaults restored

# Pin window
pin-title = Pin#{ $id }
pin-image-alt = Pinned image
pin-menu-copy = Copy Image
pin-menu-reset-zoom = Actual Size (100%)
pin-menu-opacity = Opacity
pin-copied = Copied

# Capture canvas
canvas-aria-label = Canvas

# Settings tabs & fields
settings-tab-capture = Capture
settings-tab-general = General
settings-tab-hotkeys = Hotkeys
settings-tab-ocr = OCR

settings-language = Language
settings-language-system = System
settings-launch-at-login = Launch at login
settings-show-on-launch = Show Settings on launch
settings-save-dir = Save folder
settings-save-dir-placeholder = Ask every time
settings-pick-dir = Browse

settings-hotkey-capture = Capture
settings-hotkey-pin = Pin Clipboard
settings-hotkey-code-image = Code Image from Clipboard

settings-ocr-backend = Engine
settings-ocr-backend-auto = Auto
settings-ocr-backend-apple = Apple Vision
settings-ocr-backend-windows = Windows OCR
settings-ocr-backend-rust = Pure-Rust Model (ONNX)
settings-ocr-backend-franken = FrankenOCR (VLM)
settings-ocr-model-dir = Model folder
settings-ocr-model-dir-placeholder = Default model folder
settings-ocr-download = Download
settings-ocr-downloading = Downloading ({ $step }/{ $total }): { $label }
settings-ocr-download-done = Models downloaded
settings-ocr-download-failed = Download failed: { $error }
settings-ocr-status-ready = Ready
settings-ocr-status-missing = Models missing

# Settings section headings & concise descriptions
settings-capture-section = Quick Capture
settings-capture-tips = Press Tab to switch regions, F for full screen, Enter to copy, or Esc to cancel
settings-general-section = General
settings-save-section = File Saving
settings-launch-at-login-desc = Start silently in the status bar at login without opening the main window
settings-show-on-launch-desc = Open this window when you start SeePUI yourself. Starting at login always stays in the status bar
settings-save-dir-desc = Leave blank to choose a save location each time
settings-hotkeys-global-section = Global Shortcuts
settings-hotkeys-tools-section = Capture Tool Shortcuts
settings-ocr-engine-section = Recognition Engine
settings-ocr-model-section = Local Models
settings-ocr-model-desc = Downloaded offline OCR model weights are stored in this directory

settings-dir-button-hint = Left-click to choose folder, right-click to open

# Highlighter, Watermark & History
menu-history = History
tool-highlighter = Highlighter
tool-watermark = Watermark
tool-watermark-placeholder = Watermark text
tool-watermark-tiled = Tiled
tool-watermark-single = Single
tool-watermark-opacity = Opacity
settings-tab-history = History
history-section-title = Capture History
history-count = { $count } items
history-empty = No screenshots captured yet
history-open-folder = Open Folder
history-clear = Clear All
history-delete = Delete
history-action-copy = Copied
history-action-save = Saved
history-action-pin = Pinned
history-action-scroll = Scroll

# Shortcut recorder & Silent OCR
hotkey-unassigned = Unassigned
hotkey-edit-hint = Left-click to edit, right-click to remove
settings-ocr-silent = Silent OCR
settings-ocr-silent-desc = Recognize text silently in the background after selecting a region; double-click text on the image to select it

# Image format, HDR & async history loading
settings-save-format = Image format
settings-jpeg-quality = JPEG quality
settings-capture-hdr = HDR capture
settings-capture-hdr-desc = Save 16-bit HDR PNG on HDR displays to preserve highlight dynamic range
history-loading = Loading…

# Updates
settings-update-section = Updates
settings-update-current = Current version { $version }
settings-update-check = Check for updates
settings-update-checking = Checking…
settings-update-up-to-date = You're on the latest version
settings-update-available = New version { $version } is available
settings-update-download = Download
settings-update-failed = Update check failed: { $error }
settings-update-install = Update & Restart
settings-update-release-page = Release notes
settings-update-downloading = Downloading…
settings-update-installing = Verifying and installing update…
settings-update-restarting = Update ready, restarting…
settings-update-cancel = Cancel
settings-update-retry = Retry
settings-update-install-failed = Update failed: { $error }

# Toolbar settings tab
settings-tab-toolbar = Toolbar
settings-toolbar-enabled-section = Enabled Tools
settings-toolbar-available-section = Available Tools
settings-toolbar-hint = Drag icons between the two areas to enable, disable, or reorder them. Click an icon to toggle it.
settings-toolbar-placeholder-enable = Drag tools here to enable
settings-toolbar-placeholder-disable = Drag tools here to disable
settings-toolbar-icon-size = Icon size
settings-toolbar-drop-remove = Drag here to remove
# Code Image
code-image-language-title = Choose Language
code-image-language-desc = Could not detect the language automatically. Pick one to render the code image.
code-image-language-field = Language
code-image-language-confirm = Create Image
code-image-clipboard-empty = Clipboard has no text to convert
code-image-failed = Code image failed: { $error }
status-code-image-created = Code image: { $language }

# Code Image settings tab
settings-tab-code-image = Code Image
settings-code-image-font-section = Typography & Layout
settings-code-image-font = Font
settings-code-image-font-default = Geist Mono (built-in)
settings-code-image-line-numbers = Line numbers
settings-code-image-line-numbers-desc = Show a line-number gutter beside the code
settings-code-image-style-section = Style & Preview
settings-code-image-background = Background
settings-code-image-background-gradient = Gradient
settings-code-image-background-solid = Solid
settings-code-image-background-transparent = Transparent
settings-code-image-preview-loading = Rendering preview…
settings-code-image-preview-alt = Code image preview
settings-code-image-theme = Theme
settings-code-image-colors-section = Custom Colors
settings-code-image-colors-desc = Leave a color untouched to inherit it from the theme
settings-code-image-colors-reset = Reset colors
settings-code-image-color-background = Card background
settings-code-image-color-title-bar = Title bar
settings-code-image-color-text = Text
settings-code-image-color-keyword = Keyword
settings-code-image-color-type = Type
settings-code-image-color-constant = Constant
settings-code-image-color-string = String
settings-code-image-color-number = Number
settings-code-image-color-comment = Comment
settings-code-image-color-function = Function
settings-code-image-color-property = Property
settings-code-image-color-operator = Operator
settings-code-image-color-attribute = Attribute
settings-code-image-reset = Reset Code Image settings

# Eraser & Silent OCR notices
tool-eraser = Eraser
ocr-silent-recognizing = Recognizing text…
ocr-silent-no-text = No text detected


# Tray behavior
settings-tray-section = Tray Behavior
settings-tray-left-click = Left-click tray
settings-tray-right-click = Right-click tray
settings-tray-action-menu = Open Menu

settings-hotkey-capture-fullscreen = Instant Fullscreen Capture
