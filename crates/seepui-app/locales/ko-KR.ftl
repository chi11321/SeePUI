app-title = SeePUI
app-subtitle = 스크린샷, 주석, OCR 및 화면 고정

# 시스템 메뉴 및 트레이
menu-capture = 캡처 시작
menu-pin-clipboard = 클립보드 고정
menu-code-image = 클립보드에서 코드 이미지
menu-settings = 설정…
menu-about = SeePUI 정보
menu-quit = SeePUI 종료
menu-edit = 편집

# 정보 창
about-title = SeePUI 정보
about-version = 버전 { $version }

# 동작
action-capture = 캡처 시작
capture-permission-warning = 창을 캡처하려면 화면 기록 권한이 필요합니다
action-open-permission-settings = 권한 허용
capture-accessibility-warning = 손쉬운 사용 권한으로 웹 요소를 정확히 선택할 수 있습니다
action-open-accessibility-settings = 권한 허용
action-close = 닫기
action-cancel = 취소
action-reset = 기본값 복원
action-undo = 실행 취소
action-redo = 다시 실행
action-ocr = OCR 텍스트 인식
action-ocr-copy-all = 모두 복사
action-ocr-copy-selected = 선택 복사
action-ocr-panel = 텍스트 패널
action-ocr-exit = OCR 종료
action-scroll = 스크롤 캡처
action-scroll-next = 다음 화면 캡처
action-scroll-finish = 이어붙이기 완료
action-scroll-auto-up = 자동 위 스크롤
action-scroll-auto-down = 자동 아래 스크롤
action-scroll-auto-stop = 자동 스크롤 중지
action-scroll-preview = 실시간 미리보기
action-scroll-reset = 초기화
action-scroll-edit = 완료 후 편집
action-copy = 복사
action-save = 저장
action-confirm = 확인
action-pin = 고정

# OCR 결과 패널
ocr-panel-title = 인식 결과
ocr-lines-count = { $count }줄
ocr-empty = 선택 영역에서 텍스트를 찾지 못했습니다
ocr-recognizing = 인식 중…
ocr-downloading = 모델 다운로드 중…
ocr-copied = 복사됨
ocr-panel-hint = 줄을 클릭해 복사하거나 이미지에서 드래그하여 선택하세요

# 창 제어
window-minimize = 최소화
window-maximize = 최대화
window-restore = 복원

# 주석 도구
tool-line = 직선
tool-ellipse = 원
tool-rect = 사각형
tool-arrow = 화살표
tool-brush = 브러시
tool-brush-mosaic = 모자이크 브러시
tool-mosaic = 모자이크
tool-text = 텍스트
toolbar-drag-handle = 도구 모음 이동
toolbar-color = 색상
toolbar-color-custom = 사용자 지정 색상
toolbar-thickness = 두께
scroll-status = { $frames }프레임 병합 ({ $width }×{ $height })
scroll-live-status = 스크롤 중 · { $frames }프레임 ({ $width }×{ $height })
scroll-slow-down = 스크롤 속도를 늦춰 주세요
scroll-preview-title = 스크롤 미리보기
scroll-frame-title = 스크롤 영역

# 단축키 녹화
hotkey-change = 변경
hotkey-recording = 단축키를 누르세요…

# 요약
launcher-pins-count = 고정됨: { $count }

# 상태 메시지
status-no-monitors = 모니터를 찾을 수 없습니다
status-capture-started = 캡처 중
status-capture-permission-denied = 시스템 설정 > 개인정보 보호 및 보안 > 화면 기록에서 SeePUI를 허용하세요
status-capture-failed = 캡처 실패: { $error }
status-hotkey-error = 단축키 등록 오류: { $error }
status-autostart-error = 자동 실행 설정 실패: { $error }
status-scroll-stitched = 스크롤 병합 완료 ({ $frames }프레임)
status-scroll-failed = 스크롤 병합 실패: { $error }
status-ocr-done = OCR 완료 ({ $backend }): { $count }줄
status-ocr-failed = OCR 실패: { $error }
status-copied-image = 클립보드에 복사됨
status-copied-text = 인식된 텍스트를 복사했습니다
status-saved-image = { $path }에 저장됨
status-save-failed = 이미지 저장 실패: { $error }
status-pinned = 고정됨 #{ $id }
status-settings-save-failed = 저장 실패: { $error }
status-settings-reset = 기본 설정으로 복원됨

# 고정 창
pin-title = 고정 #{ $id }
pin-image-alt = 고정된 이미지
pin-menu-copy = 이미지 복사
pin-menu-reset-zoom = 원래 크기 (100%)
pin-menu-opacity = 불투명도
pin-copied = 복사됨

# 캡처 캔버스
canvas-aria-label = 캡처 캔버스

# 설정 탭 및 항목
settings-tab-capture = 캡처
settings-tab-general = 일반
settings-tab-hotkeys = 단축키
settings-tab-ocr = OCR

settings-language = 언어
settings-language-system = 시스템 기본값
settings-launch-at-login = 로그인 시 자동 실행
settings-show-on-launch = 실행 시 설정 창 표시
settings-save-dir = 저장 폴더
settings-save-dir-placeholder = 비워 두면 매번 묻기
settings-pick-dir = 선택

settings-hotkey-capture = 캡처
settings-hotkey-pin = 클립보드 고정
settings-hotkey-code-image = 클립보드에서 코드 이미지

settings-ocr-backend = 인식 엔진
settings-ocr-backend-auto = 자동
settings-ocr-backend-apple = Apple Vision
settings-ocr-backend-windows = Windows OCR
settings-ocr-backend-rust = Pure-Rust 모델 (ONNX)
settings-ocr-backend-franken = FrankenOCR (VLM)
settings-ocr-model-dir = 모델 폴더
settings-ocr-model-dir-placeholder = 기본 모델 폴더
settings-ocr-download = 다운로드
settings-ocr-downloading = 다운로드 중 ({ $step }/{ $total }): { $label }
settings-ocr-download-done = 모델 다운로드 완료
settings-ocr-download-failed = 다운로드 실패: { $error }
settings-ocr-status-ready = 준비됨
settings-ocr-status-missing = 모델 없음

# 설정 섹션 및 설명
settings-capture-section = 빠른 캡처
settings-capture-tips = Tab으로 영역 전환, F로 전체 화면, Enter로 복사, Esc로 취소
settings-general-section = 기본 설정
settings-save-section = 파일 저장
settings-launch-at-login-desc = 로그인 시 메인 창 없이 상태 표시줄에서 조용히 실행합니다
settings-show-on-launch-desc = SeePUI를 직접 실행하면 이 창을 엽니다. 로그인 시 자동 실행은 항상 상태 표시줄에서만 동작합니다
settings-save-dir-desc = 비워 두면 저장할 때마다 시스템 파일 대화상자가 열립니다
settings-hotkeys-global-section = 전역 단축키
settings-hotkeys-tools-section = 캡처 도구 단축키
settings-ocr-engine-section = 인식 엔진
settings-ocr-model-section = 로컬 모델
settings-ocr-model-desc = 다운로드한 오프라인 OCR 모델 파일이 이 폴더에 저장됩니다

settings-dir-button-hint = 왼쪽 클릭으로 폴더 선택, 오른쪽 클릭으로 열기

# 형광펜, 워터마크 및 기록
menu-history = 기록
tool-highlighter = 형광펜
tool-watermark = 워터마크
tool-watermark-placeholder = 워터마크 텍스트
tool-watermark-tiled = 바둑판
tool-watermark-single = 단일
tool-watermark-opacity = 불투명도
settings-tab-history = 기록
history-section-title = 캡처 기록
history-count = { $count }개
history-empty = 저장된 스크린샷 기록이 없습니다
history-open-folder = 폴더 열기
history-clear = 모두 지우기
history-delete = 삭제
history-action-copy = 복사
history-action-save = 저장
history-action-pin = 고정
history-action-scroll = 스크롤

# 단축키 입력 및 무음 OCR
hotkey-unassigned = 지정 안 됨
hotkey-edit-hint = 좌클릭으로 편집, 우클릭으로 제거
settings-ocr-silent = 무음 OCR
settings-ocr-silent-desc = 영역 선택 후 백그라운드에서 자동으로 텍스트를 인식하며, 이미지의 텍스트를 더블클릭해 바로 선택할 수 있습니다

# 이미지 형식, HDR 및 비동기 기록 로드
settings-save-format = 이미지 형식
settings-jpeg-quality = JPEG 품질
settings-capture-hdr = HDR 캡처
settings-capture-hdr-desc = HDR 디스플레이에서 16비트 HDR PNG로 하이라이트 다이내믹 레인지를 유지합니다
history-loading = 불러오는 중…

# Updates
settings-update-section = 업데이트
settings-update-current = 현재 버전 { $version }
settings-update-check = 업데이트 확인
settings-update-checking = 확인 중…
settings-update-up-to-date = 최신 버전입니다
settings-update-available = 새 버전 { $version }을(를) 사용할 수 있습니다
settings-update-download = 다운로드
settings-update-failed = 업데이트 확인 실패: { $error }
settings-update-install = 업데이트 후 재시작
settings-update-release-page = 릴리스 노트
settings-update-downloading = 다운로드 중…
settings-update-installing = 업데이트 검증 및 설치 중…
settings-update-restarting = 업데이트 완료, 재시작하는 중…
settings-update-cancel = 취소
settings-update-retry = 다시 시도
settings-update-install-failed = 업데이트 실패: { $error }

# Toolbar settings tab
settings-tab-toolbar = 툴바
settings-toolbar-enabled-section = 활성화된 도구
settings-toolbar-available-section = 모든 도구
settings-toolbar-hint = 두 영역 사이에서 아이콘을 드래그하여 활성화, 비활성화 또는 순서를 변경하세요. 클릭으로도 전환할 수 있습니다.
settings-toolbar-placeholder-enable = 도구를 여기로 드래그하여 활성화
settings-toolbar-placeholder-disable = 도구를 여기로 드래그하여 비활성화
settings-toolbar-icon-size = 아이콘 크기
settings-toolbar-drop-remove = 여기로 드래그하여 제거
# Code Image
code-image-language-title = 언어 선택
code-image-language-desc = 언어를 자동으로 감지하지 못했습니다. 언어를 선택하여 코드 이미지를 생성하세요.
code-image-language-field = 언어
code-image-language-confirm = 이미지 생성
code-image-clipboard-empty = 변환할 텍스트가 클립보드에 없습니다
code-image-failed = 코드 이미지 생성 실패: { $error }
status-code-image-created = 코드 이미지: { $language }

# Code Image settings tab
settings-tab-code-image = 코드 이미지
settings-code-image-font-section = 글꼴 및 레이아웃
settings-code-image-font = 글꼴
settings-code-image-font-default = Geist Mono (내장)
settings-code-image-line-numbers = 줄 번호
settings-code-image-line-numbers-desc = 코드 옆에 줄 번호를 표시합니다
settings-code-image-style-section = 스타일 및 미리 보기
settings-code-image-background = 배경
settings-code-image-background-gradient = 그라데이션
settings-code-image-background-solid = 단색
settings-code-image-background-transparent = 투명
settings-code-image-preview-loading = 미리 보기 생성 중…
settings-code-image-preview-alt = 코드 이미지 미리 보기
settings-code-image-theme = 테마
settings-code-image-colors-section = 사용자 지정 색상
settings-code-image-colors-desc = 색상을 변경하지 않으면 테마 색상을 그대로 사용합니다
settings-code-image-colors-reset = 색상 초기화
settings-code-image-color-background = 카드 배경
settings-code-image-color-title-bar = 제목 표시줄
settings-code-image-color-text = 텍스트
settings-code-image-color-keyword = 키워드
settings-code-image-color-type = 타입
settings-code-image-color-constant = 상수
settings-code-image-color-string = 문자열
settings-code-image-color-number = 숫자
settings-code-image-color-comment = 주석
settings-code-image-color-function = 함수
settings-code-image-color-property = 속성
settings-code-image-color-operator = 연산자
settings-code-image-color-attribute = 속성 / 주석
settings-code-image-reset = 코드 이미지 설정 초기화

# 지우개 및 무음 OCR 알림
tool-eraser = 지우개
ocr-silent-recognizing = 텍스트 인식 중…
ocr-silent-no-text = 인식된 텍스트가 없습니다


# 트레이 동작
settings-tray-section = 트레이 동작
settings-tray-left-click = 트레이 왼쪽 클릭
settings-tray-right-click = 트레이 오른쪽 클릭
settings-tray-action-menu = 메뉴 열기

settings-hotkey-capture-fullscreen = 전체 화면 즉시 캡처
