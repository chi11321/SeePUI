app-title = SeePUI
app-subtitle = Скриншоты, аннотации, OCR и закрепление

# Системное меню и трей
menu-capture = Сделать снимок
menu-pin-clipboard = Закрепить из буфера
menu-code-image = Изображение кода из буфера обмена
menu-settings = Настройки…
menu-about = О SeePUI
menu-quit = Выйти из SeePUI
menu-edit = Правка

# О программе
about-title = О SeePUI
about-version = Версия { $version }

# Действия
action-capture = Сделать снимок
capture-permission-warning = Для захвата окон требуется разрешение на запись экрана
action-open-permission-settings = Разрешить
capture-accessibility-warning = Разрешение универсального доступа обеспечивает точный выбор веб-элементов
action-open-accessibility-settings = Разрешить
action-close = Закрыть
action-cancel = Отмена
action-reset = Сбросить
action-undo = Отменить
action-redo = Повторить
action-ocr = Распознать текст
action-ocr-copy-all = Копировать всё
action-ocr-copy-selected = Копировать выделенное
action-ocr-panel = Панель текста
action-ocr-exit = Выйти из OCR
action-scroll = Снимок с прокруткой
action-scroll-next = Захватить следующий экран
action-scroll-finish = Завершить склейку
action-scroll-auto-up = Автопрокрутка вверх
action-scroll-auto-down = Автопрокрутка вниз
action-scroll-auto-stop = Остановить автопрокрутку
action-scroll-preview = Предпросмотр
action-scroll-reset = Сбросить
action-scroll-edit = Готово и редактировать
action-copy = Копировать
action-save = Сохранить
action-confirm = Подтвердить
action-pin = Закрепить

# Панель OCR
ocr-panel-title = Распознанный текст
ocr-lines-count = Строк: { $count }
ocr-empty = В выделенной области текст не найден
ocr-recognizing = Распознавание…
ocr-downloading = Загрузка моделей OCR…
ocr-copied = Скопировано
ocr-panel-hint = Нажмите строку для копирования или выделите текст на снимке

# Управление окном
window-minimize = Свернуть
window-maximize = Развернуть
window-restore = Восстановить

# Инструменты аннотации
tool-line = Линия
tool-ellipse = Круг
tool-rect = Прямоугольник
tool-arrow = Стрелка
tool-brush = Кисть
tool-brush-mosaic = Мозаичная кисть
tool-mosaic = Мозаика
tool-text = Текст
toolbar-drag-handle = Переместить панель
toolbar-color = Цвет
toolbar-color-custom = Свой цвет
toolbar-thickness = Толщина
scroll-status = Кадров: { $frames } ({ $width }×{ $height })
scroll-live-status = Прокрутка · кадров: { $frames } ({ $width }×{ $height })
scroll-slow-down = Прокручивайте медленнее
scroll-preview-title = Предпросмотр прокрутки
scroll-frame-title = Область прокрутки

# Запись горячих клавиш
hotkey-change = Изменить
hotkey-recording = Нажмите клавиши…

# Сводка
launcher-pins-count = Закреплено: { $count }

# Статус
status-no-monitors = Мониторы не обнаружены
status-capture-started = Захват экрана
status-capture-permission-denied = Разрешите SeePUI в Системных настройках > Конфиденциальность и безопасность > Запись экрана
status-capture-failed = Ошибка захвата: { $error }
status-hotkey-error = Ошибка горячих клавиш: { $error }
status-autostart-error = Ошибка автозапуска: { $error }
status-scroll-stitched = Склеено кадров: { $frames }
status-scroll-failed = Ошибка склейки: { $error }
status-ocr-done = OCR завершён ({ $backend }): { $count }
status-ocr-failed = Ошибка OCR: { $error }
status-copied-image = Скопировано в буфер обмена
status-copied-text = Распознанный текст скопирован
status-saved-image = Сохранено в { $path }
status-save-failed = Ошибка сохранения: { $error }
status-pinned = Закреплено #{ $id }
status-settings-save-failed = Ошибка сохранения: { $error }
status-settings-reset = Настройки сброшены

# Закреплённое окно
pin-title = Закреплено #{ $id }
pin-image-alt = Закреплённое изображение
pin-menu-copy = Копировать изображение
pin-menu-reset-zoom = Исходный размер (100%)
pin-menu-opacity = Непрозрачность
pin-copied = Скопировано

# Холст
canvas-aria-label = Холст захвата

# Вкладки и настройки
settings-tab-capture = Захват
settings-tab-general = Основные
settings-tab-hotkeys = Горячие клавиши
settings-tab-ocr = OCR

settings-language = Язык интерфейса
settings-language-system = Системный
settings-launch-at-login = Запускать при входе
settings-show-on-launch = Показывать настройки при запуске
settings-save-dir = Папка сохранения
settings-save-dir-placeholder = Спрашивать каждый раз
settings-pick-dir = Выбрать

settings-hotkey-capture = Снимок экрана
settings-hotkey-pin = Закрепить из буфера
settings-hotkey-code-image = Изображение кода из буфера обмена

settings-ocr-backend = Движок
settings-ocr-backend-auto = Авто
settings-ocr-backend-apple = Apple Vision
settings-ocr-backend-windows = Windows OCR
settings-ocr-backend-rust = Pure-Rust модель (ONNX)
settings-ocr-backend-franken = FrankenOCR (VLM)
settings-ocr-model-dir = Папка моделей
settings-ocr-model-dir-placeholder = Папка по умолчанию
settings-ocr-download = Скачать
settings-ocr-downloading = Загрузка ({ $step }/{ $total }): { $label }
settings-ocr-download-done = Модели загружены
settings-ocr-download-failed = Ошибка загрузки: { $error }
settings-ocr-status-ready = Готово
settings-ocr-status-missing = Модели не загружены

# Разделы и описания
settings-capture-section = Быстрый захват
settings-capture-tips = Tab переключает область, F — весь экран, Enter копирует, Esc закрывает
settings-general-section = Основные
settings-save-section = Сохранение файлов
settings-launch-at-login-desc = Тихий запуск в строке состояния при входе без открытия главного окна
settings-show-on-launch-desc = Открывает это окно при ручном запуске SeePUI. При входе в систему приложение всегда запускается только в строке состояния
settings-save-dir-desc = Оставьте пустым, чтобы выбирать папку при каждом сохранении
settings-hotkeys-global-section = Глобальные клавиши
settings-hotkeys-tools-section = Клавиши инструментов
settings-ocr-engine-section = Движок распознавания
settings-ocr-model-section = Локальные модели
settings-ocr-model-desc = Загруженные офлайн-модели OCR сохраняются в этой папке

settings-dir-button-hint = ЛКМ — выбрать папку, ПКМ — открыть

# Маркер, водяной знак и история
menu-history = История
tool-highlighter = Маркер
tool-watermark = Водяной знак
tool-watermark-placeholder = Текст водяного знака
tool-watermark-tiled = Плиткой
tool-watermark-single = Один
tool-watermark-opacity = Непрозрачность
settings-tab-history = История
history-section-title = История снимков
history-count = { $count } шт.
history-empty = Снимков пока нет
history-open-folder = Открыть папку
history-clear = Очистить всё
history-delete = Удалить
history-action-copy = Скопировано
history-action-save = Сохранено
history-action-pin = Закреплено
history-action-scroll = Прокрутка

# Ввод горячих клавиш и фоновое OCR
hotkey-unassigned = Не назначено
hotkey-edit-hint = ЛКМ — изменить, ПКМ — удалить
settings-ocr-silent = Фоновое OCR
settings-ocr-silent-desc = Автоматически распознаёт текст в фоне после выделения области; двойной клик по тексту на снимке сразу выделяет его

# Формат изображения, HDR и асинхронная история
settings-save-format = Формат изображения
settings-jpeg-quality = Качество JPEG
settings-capture-hdr = HDR-съёмка
settings-capture-hdr-desc = Сохранять 16-битный HDR PNG на HDR-экранах для сохранения динамического диапазона
history-loading = Загрузка…

# Updates
settings-update-section = Обновления
settings-update-current = Текущая версия { $version }
settings-update-check = Проверить обновления
settings-update-checking = Проверка…
settings-update-up-to-date = У вас последняя версия
settings-update-available = Доступна новая версия { $version }
settings-update-download = Скачать
settings-update-failed = Не удалось проверить обновления: { $error }
settings-update-install = Обновить и перезапустить
settings-update-release-page = Примечания к выпуску
settings-update-downloading = Загрузка…
settings-update-installing = Проверка и установка обновления…
settings-update-restarting = Обновление готово, перезапуск…
settings-update-cancel = Отмена
settings-update-retry = Повторить
settings-update-install-failed = Ошибка обновления: { $error }

# Toolbar settings tab
settings-tab-toolbar = Панель инструментов
settings-toolbar-enabled-section = Включённые инструменты
settings-toolbar-available-section = Все инструменты
settings-toolbar-hint = Перетаскивайте значки между областями, чтобы включить, отключить или изменить их порядок. Щелчок переключает состояние.
settings-toolbar-placeholder-enable = Перетащите инструменты сюда, чтобы включить
settings-toolbar-placeholder-disable = Перетащите инструменты сюда, чтобы отключить
settings-toolbar-icon-size = Размер значка
settings-toolbar-drop-remove = Перетащите сюда, чтобы удалить
# Code Image
code-image-language-title = Выберите язык
code-image-language-desc = Не удалось определить язык автоматически. Выберите язык, чтобы создать изображение кода.
code-image-language-field = Язык
code-image-language-confirm = Создать изображение
code-image-clipboard-empty = В буфере обмена нет текста для преобразования
code-image-failed = Не удалось создать изображение кода: { $error }
status-code-image-created = Изображение кода: { $language }

# Code Image settings tab
settings-tab-code-image = Изображение кода
settings-code-image-font-section = Шрифт и компоновка
settings-code-image-font = Шрифт
settings-code-image-font-default = Geist Mono (встроенный)
settings-code-image-line-numbers = Номера строк
settings-code-image-line-numbers-desc = Показывать колонку номеров рядом с кодом
settings-code-image-style-section = Стиль и предпросмотр
settings-code-image-background = Фон
settings-code-image-background-gradient = Градиент
settings-code-image-background-solid = Сплошной
settings-code-image-background-transparent = Прозрачный
settings-code-image-preview-loading = Создание предпросмотра…
settings-code-image-preview-alt = Предпросмотр изображения кода
settings-code-image-theme = Тема
settings-code-image-colors-section = Свои цвета
settings-code-image-colors-desc = Неизменённый цвет наследуется от темы
settings-code-image-colors-reset = Сбросить цвета
settings-code-image-color-background = Фон карточки
settings-code-image-color-title-bar = Заголовок
settings-code-image-color-text = Текст
settings-code-image-color-keyword = Ключевое слово
settings-code-image-color-type = Тип
settings-code-image-color-constant = Константа
settings-code-image-color-string = Строка
settings-code-image-color-number = Число
settings-code-image-color-comment = Комментарий
settings-code-image-color-function = Функция
settings-code-image-color-property = Свойство
settings-code-image-color-operator = Оператор
settings-code-image-color-attribute = Атрибут / аннотация
settings-code-image-reset = Сбросить настройки изображения кода

# Ластик и уведомления тихого OCR
tool-eraser = Ластик
ocr-silent-recognizing = Распознавание текста…
ocr-silent-no-text = Текст не обнаружен


# Поведение значка в трее
settings-tray-section = Поведение в трее
settings-tray-left-click = Левый клик по значку
settings-tray-right-click = Правый клик по значку
settings-tray-action-menu = Открыть меню

settings-hotkey-capture-fullscreen = Мгновенный снимок всего экрана
