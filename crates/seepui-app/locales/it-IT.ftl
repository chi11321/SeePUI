app-title = SeePUI
app-subtitle = Cattura schermo, annotazioni, OCR e fissaggio

# Menu di sistema e barra di stato
menu-capture = Cattura
menu-pin-clipboard = Fissa appunti
menu-code-image = Immagine di codice dagli appunti
menu-settings = Impostazioni…
menu-about = Informazioni su SeePUI
menu-quit = Esci da SeePUI
menu-edit = Modifica

# Finestra Informazioni
about-title = Informazioni su SeePUI
about-version = Versione { $version }

# Azioni
action-capture = Avvia cattura
capture-permission-warning = È necessaria l’autorizzazione di registrazione schermo per catturare le finestre
action-open-permission-settings = Concedi accesso
capture-accessibility-warning = L’autorizzazione di accessibilità consente l’aggancio preciso agli elementi web
action-open-accessibility-settings = Concedi accesso
action-close = Chiudi
action-cancel = Annulla
action-reset = Ripristina
action-undo = Annulla
action-redo = Ripeti
action-ocr = OCR
action-ocr-copy-all = Copia tutto
action-ocr-copy-selected = Copia selezione
action-ocr-panel = Pannello testo
action-ocr-exit = Esci da OCR
action-scroll = Cattura a scorrimento
action-scroll-next = Cattura schermata successiva
action-scroll-finish = Completa unione
action-scroll-auto-up = Scorrimento automatico verso l'alto
action-scroll-auto-down = Scorrimento automatico
action-scroll-auto-stop = Ferma scorrimento automatico
action-scroll-preview = Anteprima dal vivo
action-scroll-reset = Azzera
action-scroll-edit = Completa e modifica
action-copy = Copia
action-save = Salva
action-confirm = Conferma
action-pin = Fissa

# Pannello OCR
ocr-panel-title = Testo riconosciuto
ocr-lines-count = { $count } righe
ocr-empty = Nessun testo riconosciuto nella selezione
ocr-recognizing = Riconoscimento in corso…
ocr-downloading = Download modelli OCR…
ocr-copied = Copiato
ocr-panel-hint = Fai clic su una riga per copiare o trascina sul testo nell’immagine

# Controlli finestra
window-minimize = Riduci a icona
window-maximize = Ingrandisci
window-restore = Ripristina

# Strumenti di annotazione
tool-line = Linea
tool-ellipse = Cerchio
tool-rect = Rettangolo
tool-arrow = Freccia
tool-brush = Pennello
tool-brush-mosaic = Pennello mosaico
tool-mosaic = Mosaico
tool-text = Testo
toolbar-drag-handle = Trascina barra
toolbar-color = Colore
toolbar-color-custom = Colore personalizzato
toolbar-thickness = Spessore
scroll-status = { $frames } fotogrammi ({ $width }×{ $height })
scroll-live-status = Scorrimento · { $frames } fotogrammi ({ $width }×{ $height })
scroll-slow-down = Scorri più lentamente
scroll-preview-title = Anteprima scorrimento
scroll-frame-title = Area di scorrimento

# Registrazione scorciatoie
hotkey-change = Cambia
hotkey-recording = Premi i tasti…

# Riepilogo
launcher-pins-count = Fissati: { $count }

# Messaggi di stato
status-no-monitors = Nessun monitor rilevato
status-capture-started = Cattura in corso
status-capture-permission-denied = Consenti SeePUI in Impostazioni di Sistema > Privacy e sicurezza > Registrazione schermo
status-capture-failed = Cattura non riuscita: { $error }
status-hotkey-error = Avviso scorciatoia: { $error }
status-autostart-error = Errore avvio automatico: { $error }
status-scroll-stitched = { $frames } fotogrammi uniti
status-scroll-failed = Errore unione scorrimento: { $error }
status-ocr-done = OCR completato ({ $backend }): { $count }
status-ocr-failed = OCR non riuscito: { $error }
status-copied-image = Copiato negli appunti
status-copied-text = Testo riconosciuto copiato
status-saved-image = Salvato in { $path }
status-save-failed = Salvataggio non riuscito: { $error }
status-pinned = Fissato #{ $id }
status-settings-save-failed = Salvataggio non riuscito: { $error }
status-settings-reset = Impostazioni predefinite ripristinate

# Finestra fissata
pin-title = Fissato #{ $id }
pin-image-alt = Immagine fissata
pin-menu-copy = Copia immagine
pin-menu-reset-zoom = Dimensione reale (100%)
pin-menu-opacity = Opacità
pin-copied = Copiato

# Area di cattura
canvas-aria-label = Area di cattura

# Schede e opzioni
settings-tab-capture = Cattura
settings-tab-general = Generali
settings-tab-hotkeys = Scorciatoie
settings-tab-ocr = OCR

settings-language = Lingua
settings-language-system = Sistema
settings-launch-at-login = Avvia al login
settings-show-on-launch = Mostra impostazioni all’avvio
settings-save-dir = Cartella di salvataggio
settings-save-dir-placeholder = Chiedi ogni volta
settings-pick-dir = Sfoglia

settings-hotkey-capture = Cattura
settings-hotkey-pin = Fissa appunti
settings-hotkey-code-image = Immagine di codice dagli appunti

settings-ocr-backend = Motore
settings-ocr-backend-auto = Automatico
settings-ocr-backend-apple = Apple Vision
settings-ocr-backend-windows = Windows OCR
settings-ocr-backend-rust = Modello Pure-Rust (ONNX)
settings-ocr-backend-franken = FrankenOCR (VLM)
settings-ocr-model-dir = Cartella modelli
settings-ocr-model-dir-placeholder = Cartella predefinita
settings-ocr-download = Scarica
settings-ocr-downloading = Download ({ $step }/{ $total }): { $label }
settings-ocr-download-done = Modelli scaricati
settings-ocr-download-failed = Download non riuscito: { $error }
settings-ocr-status-ready = Pronto
settings-ocr-status-missing = Modelli mancanti

# Sezioni e descrizioni
settings-capture-section = Cattura rapida
settings-capture-tips = Tab cambia area, F schermo intero, Invio copia, Esc annulla
settings-general-section = Generali
settings-save-section = Salvataggio file
settings-launch-at-login-desc = Avvia silenziosamente nella barra di stato al login senza aprire la finestra principale
settings-show-on-launch-desc = Apre questa finestra quando avvii SeePUI manualmente. L’avvio al login resta sempre nella barra di stato
settings-save-dir-desc = Lascia vuoto per scegliere la cartella a ogni salvataggio
settings-hotkeys-global-section = Scorciatoie globali
settings-hotkeys-tools-section = Scorciatoie strumenti
settings-ocr-engine-section = Motore di riconoscimento
settings-ocr-model-section = Modelli locali
settings-ocr-model-desc = I modelli OCR offline scaricati sono salvati in questa cartella

settings-dir-button-hint = Clic sinistro per scegliere, clic destro per aprire

# Evidenziatore, filigrana e cronologia
menu-history = Cronologia
tool-highlighter = Evidenziatore
tool-watermark = Filigrana
tool-watermark-placeholder = Testo della filigrana
tool-watermark-tiled = Affiancata
tool-watermark-single = Singola
tool-watermark-opacity = Opacità
settings-tab-history = Cronologia
history-section-title = Cronologia catture
history-count = { $count } elementi
history-empty = Nessuna schermata acquisita
history-open-folder = Apri cartella
history-clear = Cancella tutto
history-delete = Elimina
history-action-copy = Copiato
history-action-save = Salvato
history-action-pin = Fissato
history-action-scroll = Scorrimento

# Inserimento scorciatoie e OCR silenzioso
hotkey-unassigned = Non assegnato
hotkey-edit-hint = Clic sinistro per modificare, clic destro per rimuovere
settings-ocr-silent = OCR silenzioso
settings-ocr-silent-desc = Riconosce il testo in background dopo la selezione; fai doppio clic sul testo nell’immagine per selezionarlo

# Formato immagine, HDR e cronologia asincrona
settings-save-format = Formato immagine
settings-jpeg-quality = Qualità JPEG
settings-capture-hdr = Cattura HDR
settings-capture-hdr-desc = Salva PNG HDR a 16 bit su schermi HDR per preservare la gamma dinamica
history-loading = Caricamento…

# Updates
settings-update-section = Aggiornamenti
settings-update-current = Versione attuale { $version }
settings-update-check = Controlla aggiornamenti
settings-update-checking = Controllo in corso…
settings-update-up-to-date = Hai l'ultima versione
settings-update-available = Nuova versione { $version } disponibile
settings-update-download = Scarica
settings-update-failed = Controllo aggiornamenti non riuscito: { $error }
settings-update-install = Aggiorna e riavvia
settings-update-release-page = Note di rilascio
settings-update-downloading = Download in corso…
settings-update-installing = Verifica e installazione dell'aggiornamento…
settings-update-restarting = Aggiornamento pronto, riavvio…
settings-update-cancel = Annulla
settings-update-retry = Riprova
settings-update-install-failed = Aggiornamento non riuscito: { $error }

# Toolbar settings tab
settings-tab-toolbar = Barra degli strumenti
settings-toolbar-enabled-section = Strumenti attivi
settings-toolbar-available-section = Tutti gli strumenti
settings-toolbar-hint = Trascina le icone tra le due aree per attivarle, disattivarle o riordinarle. Clicca per alternare.
settings-toolbar-placeholder-enable = Trascina gli strumenti qui per attivare
settings-toolbar-placeholder-disable = Trascina gli strumenti qui per disattivare
settings-toolbar-icon-size = Dimensione icona
settings-toolbar-drop-remove = Trascina qui per rimuovere
# Code Image
code-image-language-title = Scegli linguaggio
code-image-language-desc = Impossibile rilevare automaticamente il linguaggio. Scegline uno per generare l'immagine di codice.
code-image-language-field = Linguaggio
code-image-language-confirm = Crea immagine
code-image-clipboard-empty = Gli appunti non contengono testo da convertire
code-image-failed = Creazione immagine di codice non riuscita: { $error }
status-code-image-created = Immagine di codice: { $language }

# Code Image settings tab
settings-tab-code-image = Immagine di codice
settings-code-image-font-section = Tipografia e layout
settings-code-image-font = Carattere
settings-code-image-font-default = Geist Mono (integrato)
settings-code-image-line-numbers = Numeri di riga
settings-code-image-line-numbers-desc = Mostra una colonna di numeri accanto al codice
settings-code-image-style-section = Stile e anteprima
settings-code-image-background = Sfondo
settings-code-image-background-gradient = Sfumatura
settings-code-image-background-solid = Tinta unita
settings-code-image-background-transparent = Trasparente
settings-code-image-preview-loading = Generazione anteprima…
settings-code-image-preview-alt = Anteprima dell'immagine del codice
settings-code-image-theme = Tema
settings-code-image-colors-section = Colori personalizzati
settings-code-image-colors-desc = Un colore non modificato eredita quello del tema
settings-code-image-colors-reset = Reimposta colori
settings-code-image-color-background = Sfondo della scheda
settings-code-image-color-title-bar = Barra del titolo
settings-code-image-color-text = Testo
settings-code-image-color-keyword = Parola chiave
settings-code-image-color-type = Tipo
settings-code-image-color-constant = Costante
settings-code-image-color-string = Stringa
settings-code-image-color-number = Numero
settings-code-image-color-comment = Commento
settings-code-image-color-function = Funzione
settings-code-image-color-property = Proprietà
settings-code-image-color-operator = Operatore
settings-code-image-color-attribute = Attributo / annotazione
settings-code-image-reset = Reimposta impostazioni immagine di codice

# Gomma e notifiche OCR silenzioso
tool-eraser = Gomma
ocr-silent-recognizing = Riconoscimento testo in corso…
ocr-silent-no-text = Nessun testo rilevato


# Comportamento dell'area di notifica
settings-tray-section = Area di notifica
settings-tray-left-click = Clic sinistro sull'icona
settings-tray-right-click = Clic destro sull'icona
settings-tray-action-menu = Apri menu

settings-hotkey-capture-fullscreen = Cattura immediata a schermo intero
