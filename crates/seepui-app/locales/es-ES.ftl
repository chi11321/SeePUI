app-title = SeePUI
app-subtitle = Captura, anotación, OCR y fijación

# Menú del sistema y bandeja
menu-capture = Capturar
menu-pin-clipboard = Fijar portapapeles
menu-code-image = Imagen de código desde el portapapeles
menu-settings = Configuración…
menu-about = Acerca de SeePUI
menu-quit = Salir de SeePUI
menu-edit = Editar

# Ventana Acerca de
about-title = Acerca de SeePUI
about-version = Versión { $version }

# Acciones
action-capture = Iniciar captura
capture-permission-warning = Se requiere permiso de grabación de pantalla para capturar ventanas
action-open-permission-settings = Conceder acceso
capture-accessibility-warning = El permiso de accesibilidad permite ajustar con precisión a elementos web
action-open-accessibility-settings = Conceder acceso
action-close = Cerrar
action-cancel = Cancelar
action-reset = Restablecer
action-undo = Deshacer
action-redo = Rehacer
action-ocr = OCR
action-ocr-copy-all = Copiar todo
action-ocr-copy-selected = Copiar selección
action-ocr-panel = Panel de texto
action-ocr-exit = Salir de OCR
action-scroll = Captura con desplazamiento
action-scroll-next = Capturar siguiente pantalla
action-scroll-finish = Finalizar unión
action-scroll-auto-up = Desplazamiento automático hacia arriba
action-scroll-auto-down = Desplazamiento automático
action-scroll-auto-stop = Detener desplazamiento
action-scroll-preview = Vista previa
action-scroll-reset = Reiniciar
action-scroll-edit = Finalizar y editar
action-copy = Copiar
action-save = Guardar
action-confirm = Confirmar
action-pin = Fijar

# Panel OCR
ocr-panel-title = Texto reconocido
ocr-lines-count = { $count } líneas
ocr-empty = No se encontró texto en la selección
ocr-recognizing = Reconociendo…
ocr-downloading = Descargando modelos OCR…
ocr-copied = Copiado
ocr-panel-hint = Haz clic en una línea para copiar o arrastra sobre el texto en la imagen

# Controles de ventana
window-minimize = Minimizar
window-maximize = Maximizar
window-restore = Restaurar

# Herramientas de anotación
tool-line = Línea
tool-ellipse = Círculo
tool-rect = Rectángulo
tool-arrow = Flecha
tool-brush = Pincel
tool-brush-mosaic = Pincel mosaico
tool-mosaic = Mosaico
tool-text = Texto
toolbar-drag-handle = Arrastrar barra
toolbar-color = Color
toolbar-color-custom = Color personalizado
toolbar-thickness = Grosor
scroll-status = { $frames } fotogramas ({ $width }×{ $height })
scroll-live-status = Desplazando · { $frames } fotogramas ({ $width }×{ $height })
scroll-slow-down = Desplaza más despacio
scroll-preview-title = Vista previa de desplazamiento
scroll-frame-title = Área de desplazamiento

# Grabación de atajos
hotkey-change = Cambiar
hotkey-recording = Pulsa teclas…

# Resumen
launcher-pins-count = Fijados: { $count }

# Mensajes de estado
status-no-monitors = No se detectó ningún monitor
status-capture-started = Capturando
status-capture-permission-denied = Permite a SeePUI en Ajustes del Sistema > Privacidad y seguridad > Grabación de pantalla
status-capture-failed = Error de captura: { $error }
status-hotkey-error = Aviso de atajo: { $error }
status-autostart-error = Error al configurar inicio automático: { $error }
status-scroll-stitched = { $frames } fotogramas unidos
status-scroll-failed = Error al unir captura: { $error }
status-ocr-done = OCR completado ({ $backend }): { $count }
status-ocr-failed = Error de OCR: { $error }
status-copied-image = Copiado al portapapeles
status-copied-text = Texto reconocido copiado
status-saved-image = Guardado en { $path }
status-save-failed = Error al guardar: { $error }
status-pinned = Fijado #{ $id }
status-settings-save-failed = Error al guardar: { $error }
status-settings-reset = Valores predeterminados restaurados

# Ventana fijada
pin-title = Fijado #{ $id }
pin-image-alt = Imagen fijada
pin-menu-copy = Copiar imagen
pin-menu-reset-zoom = Tamaño real (100%)
pin-menu-opacity = Opacidad
pin-copied = Copiado

# Lienzo de captura
canvas-aria-label = Lienzo de captura

# Pestañas y opciones
settings-tab-capture = Captura
settings-tab-general = General
settings-tab-hotkeys = Atajos
settings-tab-ocr = OCR

settings-language = Idioma
settings-language-system = Sistema
settings-launch-at-login = Iniciar al iniciar sesión
settings-show-on-launch = Mostrar ajustes al iniciar
settings-save-dir = Carpeta de guardado
settings-save-dir-placeholder = Preguntar cada vez
settings-pick-dir = Examinar

settings-hotkey-capture = Captura
settings-hotkey-pin = Fijar portapapeles
settings-hotkey-code-image = Imagen de código desde el portapapeles

settings-ocr-backend = Motor
settings-ocr-backend-auto = Automático
settings-ocr-backend-apple = Apple Vision
settings-ocr-backend-windows = Windows OCR
settings-ocr-backend-rust = Modelo Pure-Rust (ONNX)
settings-ocr-backend-franken = FrankenOCR (VLM)
settings-ocr-model-dir = Carpeta de modelos
settings-ocr-model-dir-placeholder = Carpeta predeterminada
settings-ocr-download = Descargar
settings-ocr-downloading = Descargando ({ $step }/{ $total }): { $label }
settings-ocr-download-done = Modelos descargados
settings-ocr-download-failed = Error de descarga: { $error }
settings-ocr-status-ready = Listo
settings-ocr-status-missing = Faltan modelos

# Secciones y descripciones
settings-capture-section = Captura rápida
settings-capture-tips = Tab cambia región, F pantalla completa, Enter copia, Esc cancela
settings-general-section = General
settings-save-section = Guardado de archivos
settings-launch-at-login-desc = Inicia en silencio en la barra de estado al iniciar sesión sin abrir la ventana principal
settings-show-on-launch-desc = Abre esta ventana cuando inicias SeePUI tú mismo. Al iniciar sesión siempre arranca solo en la barra de estado
settings-save-dir-desc = Deja vacío para elegir ubicación cada vez que guardes
settings-hotkeys-global-section = Atajos globales
settings-hotkeys-tools-section = Atajos de herramientas
settings-ocr-engine-section = Motor de reconocimiento
settings-ocr-model-section = Modelos locales
settings-ocr-model-desc = Los modelos OCR sin conexión descargados se guardan en esta carpeta

settings-dir-button-hint = Clic izquierdo para elegir, clic derecho para abrir

# Resaltador, marca de agua e historial
menu-history = Historial
tool-highlighter = Resaltador
tool-watermark = Marca de agua
tool-watermark-placeholder = Texto de marca de agua
tool-watermark-tiled = Mosaico
tool-watermark-single = Único
tool-watermark-opacity = Opacidad
settings-tab-history = Historial
history-section-title = Historial de capturas
history-count = { $count } elementos
history-empty = Aún no hay capturas guardadas
history-open-folder = Abrir carpeta
history-clear = Borrar todo
history-delete = Eliminar
history-action-copy = Copiado
history-action-save = Guardado
history-action-pin = Fijado
history-action-scroll = Desplazamiento

# Entrada de atajos y OCR silencioso
hotkey-unassigned = Sin asignar
hotkey-edit-hint = Clic izquierdo para editar, clic derecho para quitar
settings-ocr-silent = OCR silencioso
settings-ocr-silent-desc = Reconoce texto en segundo plano tras seleccionar el área; haz doble clic en el texto de la imagen para seleccionarlo

# Formato de imagen, HDR e historial asíncrono
settings-save-format = Formato de imagen
settings-jpeg-quality = Calidad JPEG
settings-capture-hdr = Captura HDR
settings-capture-hdr-desc = Guardar PNG HDR de 16 bits en pantallas HDR para conservar el rango dinámico
history-loading = Cargando…

# Updates
settings-update-section = Actualizaciones
settings-update-current = Versión actual { $version }
settings-update-check = Buscar actualizaciones
settings-update-checking = Comprobando…
settings-update-up-to-date = Tienes la última versión
settings-update-available = Nueva versión { $version } disponible
settings-update-download = Descargar
settings-update-failed = Error al buscar actualizaciones: { $error }
settings-update-install = Actualizar y reiniciar
settings-update-release-page = Notas de la versión
settings-update-downloading = Descargando…
settings-update-installing = Verificando e instalando la actualización…
settings-update-restarting = Actualización lista, reiniciando…
settings-update-cancel = Cancelar
settings-update-retry = Reintentar
settings-update-install-failed = Error al actualizar: { $error }

# Toolbar settings tab
settings-tab-toolbar = Barra de herramientas
settings-toolbar-enabled-section = Herramientas activas
settings-toolbar-available-section = Todas las herramientas
settings-toolbar-hint = Arrastra los iconos entre ambas áreas para activarlos, desactivarlos o reordenarlos. Haz clic para alternar.
settings-toolbar-placeholder-enable = Arrastra herramientas aquí para activar
settings-toolbar-placeholder-disable = Arrastra herramientas aquí para desactivar
settings-toolbar-icon-size = Tamaño del icono
settings-toolbar-drop-remove = Arrastra aquí para quitar
# Code Image
code-image-language-title = Elegir lenguaje
code-image-language-desc = No se pudo detectar el lenguaje automáticamente. Elige uno para generar la imagen de código.
code-image-language-field = Lenguaje
code-image-language-confirm = Crear imagen
code-image-clipboard-empty = El portapapeles no tiene texto que convertir
code-image-failed = Error al crear la imagen de código: { $error }
status-code-image-created = Imagen de código: { $language }

# Code Image settings tab
settings-tab-code-image = Imagen de código
settings-code-image-font-section = Tipografía y diseño
settings-code-image-font = Fuente
settings-code-image-font-default = Geist Mono (integrada)
settings-code-image-line-numbers = Números de línea
settings-code-image-line-numbers-desc = Mostrar una columna de números junto al código
settings-code-image-style-section = Estilo y vista previa
settings-code-image-background = Fondo
settings-code-image-background-gradient = Degradado
settings-code-image-background-solid = Sólido
settings-code-image-background-transparent = Transparente
settings-code-image-preview-loading = Generando vista previa…
settings-code-image-preview-alt = Vista previa de la imagen de código
settings-code-image-theme = Tema
settings-code-image-colors-section = Colores personalizados
settings-code-image-colors-desc = Un color sin cambiar hereda el del tema
settings-code-image-colors-reset = Restablecer colores
settings-code-image-color-background = Fondo de la tarjeta
settings-code-image-color-title-bar = Barra de título
settings-code-image-color-text = Texto
settings-code-image-color-keyword = Palabra clave
settings-code-image-color-type = Tipo
settings-code-image-color-constant = Constante
settings-code-image-color-string = Cadena
settings-code-image-color-number = Número
settings-code-image-color-comment = Comentario
settings-code-image-color-function = Función
settings-code-image-color-property = Propiedad
settings-code-image-color-operator = Operador
settings-code-image-color-attribute = Atributo / anotación
settings-code-image-reset = Restablecer ajustes de imagen de código

# Borrador y avisos de OCR silencioso
tool-eraser = Borrador
ocr-silent-recognizing = Reconociendo texto…
ocr-silent-no-text = No se detectó texto


# Comportamiento de la bandeja
settings-tray-section = Comportamiento de la bandeja
settings-tray-left-click = Clic izquierdo en la bandeja
settings-tray-right-click = Clic derecho en la bandeja
settings-tray-action-menu = Abrir menú

settings-hotkey-capture-fullscreen = Captura instantánea de pantalla completa
