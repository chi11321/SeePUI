app-title = SeePUI
app-subtitle = スクリーンショット、注釈、OCR、ピン留め

# システムメニューとトレイ
menu-capture = キャプチャ開始
menu-pin-clipboard = クリップボードをピン留め
menu-code-image = クリップボードからコード画像
menu-settings = 設定…
menu-about = SeePUIについて
menu-quit = SeePUIを終了
menu-edit = 編集

# バージョン情報
about-title = SeePUIについて
about-version = バージョン { $version }

# アクション
action-capture = キャプチャ開始
capture-permission-warning = ウィンドウを撮影するには画面収録の権限が必要です
action-open-permission-settings = 権限を開く
capture-accessibility-warning = アクセシビリティ権限でWeb要素を正確にスナップできます
action-open-accessibility-settings = 権限を開く
action-close = 閉じる
action-cancel = キャンセル
action-reset = 既定に戻す
action-undo = 元に戻す
action-redo = やり直す
action-ocr = OCR認識
action-ocr-copy-all = すべてコピー
action-ocr-copy-selected = 選択部分をコピー
action-ocr-panel = テキストパネル
action-ocr-exit = OCRを終了
action-scroll = スクロール撮影
action-scroll-next = 次の画面を取得
action-scroll-finish = 結合を完了
action-scroll-auto-up = 自動上スクロール
action-scroll-auto-down = 自動下スクロール
action-scroll-auto-stop = 自動スクロール停止
action-scroll-preview = リアルタイムプレビュー
action-scroll-reset = リセット
action-scroll-edit = 完了して編集
action-copy = コピー
action-save = 保存
action-confirm = 確定
action-pin = ピン留め

# OCR結果パネル
ocr-panel-title = 認識結果
ocr-lines-count = { $count }行
ocr-empty = 選択範囲に文字が見つかりません
ocr-recognizing = 認識中…
ocr-downloading = モデルをダウンロード中…
ocr-copied = コピーしました
ocr-panel-hint = 行をクリックしてコピー、または画像上をドラッグ選択

# ウィンドウ制御
window-minimize = 最小化
window-maximize = 最大化
window-restore = 元に戻す

# 注釈ツール
tool-line = 直線
tool-ellipse = 円
tool-rect = 矩形
tool-arrow = 矢印
tool-brush = ブラシ
tool-brush-mosaic = モザイクブラシ
tool-mosaic = モザイク
tool-text = テキスト
toolbar-drag-handle = ツールバーを移動
toolbar-color = 色
toolbar-color-custom = カスタムカラー
toolbar-thickness = 太さ
scroll-status = { $frames }フレーム結合済み ({ $width }×{ $height })
scroll-live-status = スクロール中・{ $frames }フレーム ({ $width }×{ $height })
scroll-slow-down = スクロールをゆっくりにしてください
scroll-preview-title = スクロールプレビュー
scroll-frame-title = スクロール範囲

# ショートカット設定
hotkey-change = 変更
hotkey-recording = キーを押してください…

# 概要
launcher-pins-count = ピン留め: { $count }

# ステータス
status-no-monitors = モニターが見つかりません
status-capture-started = キャプチャ中
status-capture-permission-denied = システム設定→プライバシーとセキュリティ→画面収録でSeePUIを許可してください
status-capture-failed = キャプチャ失敗: { $error }
status-hotkey-error = ショートカット登録エラー: { $error }
status-autostart-error = 自動起動の設定に失敗: { $error }
status-scroll-stitched = スクロール結合完了 ({ $frames }フレーム)
status-scroll-failed = スクロール結合失敗: { $error }
status-ocr-done = OCR完了 ({ $backend }): { $count }行
status-ocr-failed = OCR失敗: { $error }
status-copied-image = クリップボードにコピーしました
status-copied-text = 認識テキストをコピーしました
status-saved-image = { $path } に保存しました
status-save-failed = 画像の保存に失敗: { $error }
status-pinned = ピン留め #{ $id }
status-settings-save-failed = 保存失敗: { $error }
status-settings-reset = 既定の設定に戻しました

# ピン留めウィンドウ
pin-title = ピン #{ $id }
pin-image-alt = ピン留め画像
pin-menu-copy = 画像をコピー
pin-menu-reset-zoom = 元のサイズ (100%)
pin-menu-opacity = 不透明度
pin-copied = コピーしました

# キャプチャキャンバス
canvas-aria-label = キャプチャキャンバス

# 設定タブと項目
settings-tab-capture = キャプチャ
settings-tab-general = 一般
settings-tab-hotkeys = ショートカット
settings-tab-ocr = OCR

settings-language = 言語
settings-language-system = システムに従う
settings-launch-at-login = ログイン時に起動
settings-show-on-launch = 起動時に設定画面を表示
settings-save-dir = 保存先フォルダー
settings-save-dir-placeholder = 空欄で毎回確認
settings-pick-dir = 選択

settings-hotkey-capture = キャプチャ
settings-hotkey-pin = クリップボードをピン留め
settings-hotkey-code-image = クリップボードからコード画像

settings-ocr-backend = 認識エンジン
settings-ocr-backend-auto = 自動
settings-ocr-backend-apple = Apple Vision
settings-ocr-backend-windows = Windows OCR
settings-ocr-backend-rust = Pure-Rustモデル (ONNX)
settings-ocr-backend-franken = FrankenOCR (VLM)
settings-ocr-model-dir = モデルフォルダー
settings-ocr-model-dir-placeholder = 既定のモデルフォルダー
settings-ocr-download = ダウンロード
settings-ocr-downloading = ダウンロード中 ({ $step }/{ $total }): { $label }
settings-ocr-download-done = モデルのダウンロード完了
settings-ocr-download-failed = ダウンロード失敗: { $error }
settings-ocr-status-ready = 準備完了
settings-ocr-status-missing = モデル未ダウンロード

# 設定セクションと説明
settings-capture-section = クイックキャプチャ
settings-capture-tips = Tabで領域切替、Fで全画面、Enterでコピー、Escで終了
settings-general-section = 基本設定
settings-save-section = ファイル保存
settings-launch-at-login-desc = ログイン時にメイン画面を開かずステータスバーで静かに起動します
settings-show-on-launch-desc = SeePUI を手動で起動したときにこの画面を開きます。ログイン時の自動起動では常にステータスバーで動作します
settings-save-dir-desc = 空欄の場合は保存ごとにファイル選択ダイアログを表示します
settings-hotkeys-global-section = グローバルショートカット
settings-hotkeys-tools-section = ツールショートカット
settings-ocr-engine-section = 認識エンジン
settings-ocr-model-section = ローカルモデル
settings-ocr-model-desc = ダウンロードしたオフラインOCRモデルはこのフォルダーに保存されます

settings-dir-button-hint = 左クリックでフォルダを選択、右クリックで開く

# 蛍光ペン・透かし・履歴
menu-history = 履歴
tool-highlighter = 蛍光ペン
tool-watermark = 透かし
tool-watermark-placeholder = 透かしテキスト
tool-watermark-tiled = タイル
tool-watermark-single = 単体
tool-watermark-opacity = 不透明度
settings-tab-history = 履歴
history-section-title = キャプチャ履歴
history-count = { $count }件
history-empty = スクリーンショット履歴はまだありません
history-open-folder = フォルダを開く
history-clear = すべて削除
history-delete = 削除
history-action-copy = コピー
history-action-save = 保存
history-action-pin = ピン留め
history-action-scroll = スクロール

# ショートカット入力とサイレントOCR
hotkey-unassigned = 未設定
hotkey-edit-hint = 左クリックで編集、右クリックで削除
settings-ocr-silent = サイレントOCR
settings-ocr-silent-desc = 範囲選択後にバックグラウンドで自動文字認識を行い、画像内の文字をダブルクリックで直接選択できます

# 画像形式・HDR・非同期履歴読み込み
settings-save-format = 画像形式
settings-jpeg-quality = JPEG品質
settings-capture-hdr = HDRキャプチャ
settings-capture-hdr-desc = HDR対応ディスプレイでは16ビットHDR PNGで高輝度情報を保持して保存します
history-loading = 読み込み中…

# Updates
settings-update-section = アップデート
settings-update-current = 現在のバージョン { $version }
settings-update-check = アップデートを確認
settings-update-checking = 確認中…
settings-update-up-to-date = 最新バージョンです
settings-update-available = 新しいバージョン { $version } があります
settings-update-download = ダウンロード
settings-update-failed = アップデートの確認に失敗しました：{ $error }
settings-update-install = 更新して再起動
settings-update-release-page = リリースノート
settings-update-downloading = ダウンロード中…
settings-update-installing = 更新を検証してインストール中…
settings-update-restarting = 更新完了、再起動しています…
settings-update-cancel = キャンセル
settings-update-retry = 再試行
settings-update-install-failed = 更新に失敗しました：{ $error }

# Toolbar settings tab
settings-tab-toolbar = ツールバー
settings-toolbar-enabled-section = 有効なツール
settings-toolbar-available-section = すべてのツール
settings-toolbar-hint = 2 つの領域の間でアイコンをドラッグして有効化・無効化・並べ替えできます。クリックで切り替えも可能です。
settings-toolbar-placeholder-enable = ここにツールをドラッグして有効化
settings-toolbar-placeholder-disable = ここにツールをドラッグして無効化
settings-toolbar-icon-size = アイコンサイズ
settings-toolbar-drop-remove = ここへドラッグして削除
# Code Image
code-image-language-title = 言語を選択
code-image-language-desc = 言語を自動判別できませんでした。言語を選択してコード画像を生成してください。
code-image-language-field = 言語
code-image-language-confirm = 画像を生成
code-image-clipboard-empty = クリップボードに変換できるテキストがありません
code-image-failed = コード画像の生成に失敗しました：{ $error }
status-code-image-created = コード画像：{ $language }

# Code Image settings tab
settings-tab-code-image = コード画像
settings-code-image-font-section = フォントとレイアウト
settings-code-image-font = フォント
settings-code-image-font-default = Geist Mono（内蔵）
settings-code-image-line-numbers = 行番号
settings-code-image-line-numbers-desc = コードの横に行番号を表示する
settings-code-image-style-section = スタイルとプレビュー
settings-code-image-background = 背景
settings-code-image-background-gradient = グラデーション
settings-code-image-background-solid = 単色
settings-code-image-background-transparent = 透明
settings-code-image-preview-loading = プレビューを生成中…
settings-code-image-preview-alt = コード画像のプレビュー
settings-code-image-theme = テーマ
settings-code-image-colors-section = カスタムカラー
settings-code-image-colors-desc = 変更しない色はテーマの色を継承します
settings-code-image-colors-reset = 色をリセット
settings-code-image-color-background = カード背景
settings-code-image-color-title-bar = タイトルバー
settings-code-image-color-text = テキスト
settings-code-image-color-keyword = キーワード
settings-code-image-color-type = 型
settings-code-image-color-constant = 定数
settings-code-image-color-string = 文字列
settings-code-image-color-number = 数値
settings-code-image-color-comment = コメント
settings-code-image-color-function = 関数
settings-code-image-color-property = プロパティ
settings-code-image-color-operator = 演算子
settings-code-image-color-attribute = 属性 / アノテーション
settings-code-image-reset = コード画像設定をリセット

# 消しゴムとサイレントOCR通知
tool-eraser = 消しゴム
ocr-silent-recognizing = テキストを認識中…
ocr-silent-no-text = テキストが検出されませんでした


# トレイ動作
settings-tray-section = トレイ動作
settings-tray-left-click = トレイを左クリック
settings-tray-right-click = トレイを右クリック
settings-tray-action-menu = メニューを開く

settings-hotkey-capture-fullscreen = 全画面を即座にキャプチャ
