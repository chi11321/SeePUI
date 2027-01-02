app-title = SeePUI
app-subtitle = Screenshots, Anmerkungen, OCR und Anheften

# Systemmenü & Tray
menu-capture = Aufnahme starten
menu-pin-clipboard = Zwischenablage anheften
menu-code-image = Code-Bild aus Zwischenablage
menu-settings = Einstellungen…
menu-about = Über SeePUI
menu-quit = SeePUI beenden
menu-edit = Bearbeiten

# Über-Fenster
about-title = Über SeePUI
about-version = Version { $version }

# Aktionen
action-capture = Aufnahme starten
capture-permission-warning = Für Fensteraufnahmen ist die Bildschirmaufnahme-Berechtigung erforderlich
action-open-permission-settings = Berechtigung erteilen
capture-accessibility-warning = Bedienungshilfen ermöglichen präzises Einrasten auf Web-Elementen
action-open-accessibility-settings = Berechtigung erteilen
action-close = Schließen
action-cancel = Abbrechen
action-reset = Zurücksetzen
action-undo = Rückgängig
action-redo = Wiederholen
action-ocr = OCR
action-ocr-copy-all = Alles kopieren
action-ocr-copy-selected = Auswahl kopieren
action-ocr-panel = Textbereich
action-ocr-exit = OCR beenden
action-scroll = Scroll-Aufnahme
action-scroll-next = Nächsten Abschnitt aufnehmen
action-scroll-finish = Zusammenfügen beenden
action-scroll-auto-up = Automatisch nach oben scrollen
action-scroll-auto-down = Automatisch nach unten scrollen
action-scroll-auto-stop = Auto-Scroll stoppen
action-scroll-preview = Live-Vorschau
action-scroll-reset = Zurücksetzen
action-scroll-edit = Fertig & Bearbeiten
action-copy = Kopieren
action-save = Speichern
action-confirm = Bestätigen
action-pin = Anheften

# OCR-Ergebnisbereich
ocr-panel-title = Erkannter Text
ocr-lines-count = { $count } Zeilen
ocr-empty = Kein Text in der Auswahl erkannt
ocr-recognizing = Erkennung läuft…
ocr-downloading = OCR-Modelle werden geladen…
ocr-copied = Kopiert
ocr-panel-hint = Zeile zum Kopieren anklicken oder Text im Bild markieren

# Fenstersteuerung
window-minimize = Minimieren
window-maximize = Maximieren
window-restore = Wiederherstellen

# Werkzeuge
tool-line = Linie
tool-ellipse = Kreis
tool-rect = Rechteck
tool-arrow = Pfeil
tool-brush = Pinsel
tool-brush-mosaic = Mosaikpinsel
tool-mosaic = Mosaik
tool-text = Text
toolbar-drag-handle = Symbolleiste verschieben
toolbar-color = Farbe
toolbar-color-custom = Benutzerdefinierte Farbe
toolbar-thickness = Stärke
scroll-status = { $frames } Bilder ({ $width }×{ $height })
scroll-live-status = Scrollen · { $frames } Bilder ({ $width }×{ $height })
scroll-slow-down = Bitte langsamer scrollen
scroll-preview-title = Scroll-Vorschau
scroll-frame-title = Scroll-Bereich

# Tastenkürzel-Aufnahme
hotkey-change = Ändern
hotkey-recording = Tasten drücken…

# Übersicht
launcher-pins-count = Angeheftet: { $count }

# Statusmeldungen
status-no-monitors = Kein Bildschirm gefunden
status-capture-started = Aufnahme läuft
status-capture-permission-denied = Erlaube SeePUI unter Systemeinstellungen > Datenschutz & Sicherheit > Bildschirmaufnahme
status-capture-failed = Aufnahme fehlgeschlagen: { $error }
status-hotkey-error = Tastenkürzel-Warnung: { $error }
status-autostart-error = Autostart-Fehler: { $error }
status-scroll-stitched = { $frames } Bilder zusammengefügt
status-scroll-failed = Scroll-Aufnahme fehlgeschlagen: { $error }
status-ocr-done = OCR abgeschlossen ({ $backend }): { $count } Zeilen
status-ocr-failed = OCR fehlgeschlagen: { $error }
status-copied-image = In die Zwischenablage kopiert
status-copied-text = Erkannten Text kopiert
status-saved-image = Gespeichert unter { $path }
status-save-failed = Speichern fehlgeschlagen: { $error }
status-pinned = Angeheftet #{ $id }
status-settings-save-failed = Speichern fehlgeschlagen: { $error }
status-settings-reset = Standardwerte wiederhergestellt

# Angeheftetes Fenster
pin-title = Pin #{ $id }
pin-image-alt = Angeheftetes Bild
pin-menu-copy = Bild kopieren
pin-menu-reset-zoom = Originalgröße (100%)
pin-menu-opacity = Deckkraft
pin-copied = Kopiert

# Aufnahme-Leinwand
canvas-aria-label = Aufnahme-Leinwand

# Einstellungs-Tabs & Optionen
settings-tab-capture = Aufnahme
settings-tab-general = Allgemein
settings-tab-hotkeys = Tastenkürzel
settings-tab-ocr = OCR

settings-language = Sprache
settings-language-system = Systemstandard
settings-launch-at-login = Beim Anmelden starten
settings-show-on-launch = Einstellungen beim Start anzeigen
settings-save-dir = Speicherordner
settings-save-dir-placeholder = Jedes Mal fragen
settings-pick-dir = Durchsuchen

settings-hotkey-capture = Aufnahme
settings-hotkey-pin = Zwischenablage anheften
settings-hotkey-code-image = Code-Bild aus Zwischenablage

settings-ocr-backend = Erkennungs-Engine
settings-ocr-backend-auto = Automatisch
settings-ocr-backend-apple = Apple Vision
settings-ocr-backend-windows = Windows OCR
settings-ocr-backend-rust = Pure-Rust-Modell (ONNX)
settings-ocr-backend-franken = FrankenOCR (VLM)
settings-ocr-model-dir = Modellordner
settings-ocr-model-dir-placeholder = Standard-Modellordner
settings-ocr-download = Herunterladen
settings-ocr-downloading = Herunterladen ({ $step }/{ $total }): { $label }
settings-ocr-download-done = Modelle heruntergeladen
settings-ocr-download-failed = Download fehlgeschlagen: { $error }
settings-ocr-status-ready = Bereit
settings-ocr-status-missing = Modelle fehlen

# Abschnitte & Beschreibungen
settings-capture-section = Schnellaufnahme
settings-capture-tips = Tab wechselt Bereiche, F nimmt Vollbild auf, Enter kopiert, Esc bricht ab
settings-general-section = Allgemein
settings-save-section = Dateispeicherung
settings-launch-at-login-desc = Beim Anmelden lautlos in der Statusleiste starten, ohne Hauptfenster
settings-show-on-launch-desc = Öffnet dieses Fenster, wenn Sie SeePUI selbst starten. Beim Anmelden startet es immer nur in der Statusleiste
settings-save-dir-desc = Leer lassen, um beim Speichern jedes Mal einen Ordner zu wählen
settings-hotkeys-global-section = Globale Tastenkürzel
settings-hotkeys-tools-section = Werkzeug-Tastenkürzel
settings-ocr-engine-section = Erkennungs-Engine
settings-ocr-model-section = Lokale Modelle
settings-ocr-model-desc = Heruntergeladene Offline-OCR-Modelle werden in diesem Ordner gespeichert

settings-dir-button-hint = Linksklick zum Auswählen, Rechtsklick zum Öffnen

# Textmarker, Wasserzeichen & Verlauf
menu-history = Verlauf
tool-highlighter = Textmarker
tool-watermark = Wasserzeichen
tool-watermark-placeholder = Wasserzeichentext
tool-watermark-tiled = Gekachelt
tool-watermark-single = Einzeln
tool-watermark-opacity = Deckkraft
settings-tab-history = Verlauf
history-section-title = Aufnahmeverlauf
history-count = { $count } Einträge
history-empty = Noch keine Screenshots aufgenommen
history-open-folder = Ordner öffnen
history-clear = Alle löschen
history-delete = Löschen
history-action-copy = Kopiert
history-action-save = Gespeichert
history-action-pin = Angeheftet
history-action-scroll = Scrollen

# Tastenkürzel-Eingabe & Stilles OCR
hotkey-unassigned = Nicht belegt
hotkey-edit-hint = Linksklick zum Bearbeiten, Rechtsklick zum Entfernen
settings-ocr-silent = Stilles OCR
settings-ocr-silent-desc = Text nach der Bereichsauswahl automatisch im Hintergrund erkennen; Text im Bild per Doppelklick direkt auswählen

# Bildformat, HDR & asynchroner Verlauf
settings-save-format = Bildformat
settings-jpeg-quality = JPEG-Qualität
settings-capture-hdr = HDR-Aufnahme
settings-capture-hdr-desc = Auf HDR-Displays als 16-Bit-HDR-PNG speichern, um den Dynamikumfang zu erhalten
history-loading = Wird geladen…

# Updates
settings-update-section = Updates
settings-update-current = Aktuelle Version { $version }
settings-update-check = Nach Updates suchen
settings-update-checking = Suche läuft…
settings-update-up-to-date = Sie verwenden die neueste Version
settings-update-available = Neue Version { $version } verfügbar
settings-update-download = Herunterladen
settings-update-failed = Update-Prüfung fehlgeschlagen: { $error }
settings-update-install = Aktualisieren & neu starten
settings-update-release-page = Versionshinweise
settings-update-downloading = Wird heruntergeladen…
settings-update-installing = Update wird überprüft und installiert…
settings-update-restarting = Update bereit, Neustart…
settings-update-cancel = Abbrechen
settings-update-retry = Erneut versuchen
settings-update-install-failed = Update fehlgeschlagen: { $error }

# Toolbar settings tab
settings-tab-toolbar = Symbolleiste
settings-toolbar-enabled-section = Aktive Werkzeuge
settings-toolbar-available-section = Alle Werkzeuge
settings-toolbar-hint = Ziehe Symbole zwischen den Bereichen, um sie zu aktivieren, zu deaktivieren oder umzusortieren. Klicken schaltet ebenfalls um.
settings-toolbar-placeholder-enable = Werkzeuge hierher ziehen zum Aktivieren
settings-toolbar-placeholder-disable = Werkzeuge hierher ziehen zum Deaktivieren
settings-toolbar-icon-size = Symbolgröße
settings-toolbar-drop-remove = Zum Entfernen hierher ziehen
# Code Image
code-image-language-title = Sprache wählen
code-image-language-desc = Die Sprache konnte nicht automatisch erkannt werden. Wähle eine, um das Code-Bild zu erzeugen.
code-image-language-field = Sprache
code-image-language-confirm = Bild erzeugen
code-image-clipboard-empty = Die Zwischenablage enthält keinen Text
code-image-failed = Code-Bild fehlgeschlagen: { $error }
status-code-image-created = Code-Bild: { $language }

# Code Image settings tab
settings-tab-code-image = Code-Bild
settings-code-image-font-section = Schrift & Layout
settings-code-image-font = Schriftart
settings-code-image-font-default = Geist Mono (integriert)
settings-code-image-line-numbers = Zeilennummern
settings-code-image-line-numbers-desc = Zeilennummernspalte neben dem Code anzeigen
settings-code-image-style-section = Stil & Vorschau
settings-code-image-background = Hintergrund
settings-code-image-background-gradient = Verlauf
settings-code-image-background-solid = Einfarbig
settings-code-image-background-transparent = Transparent
settings-code-image-preview-loading = Vorschau wird erstellt…
settings-code-image-preview-alt = Vorschau des Codebilds
settings-code-image-theme = Thema
settings-code-image-colors-section = Benutzerdefinierte Farben
settings-code-image-colors-desc = Unveränderte Farben werden vom Thema übernommen
settings-code-image-colors-reset = Farben zurücksetzen
settings-code-image-color-background = Kartenhintergrund
settings-code-image-color-title-bar = Titelleiste
settings-code-image-color-text = Text
settings-code-image-color-keyword = Schlüsselwort
settings-code-image-color-type = Typ
settings-code-image-color-constant = Konstante
settings-code-image-color-string = Zeichenkette
settings-code-image-color-number = Zahl
settings-code-image-color-comment = Kommentar
settings-code-image-color-function = Funktion
settings-code-image-color-property = Eigenschaft
settings-code-image-color-operator = Operator
settings-code-image-color-attribute = Attribut / Anmerkung
settings-code-image-reset = Code-Bild-Einstellungen zurücksetzen

# Radierer & Stille OCR-Hinweise
tool-eraser = Radierer
ocr-silent-recognizing = Text wird erkannt…
ocr-silent-no-text = Kein Text erkannt


# Tray-Verhalten
settings-tray-section = Tray-Verhalten
settings-tray-left-click = Linksklick auf Tray
settings-tray-right-click = Rechtsklick auf Tray
settings-tray-action-menu = Menü öffnen

settings-hotkey-capture-fullscreen = Vollbild sofort aufnehmen
