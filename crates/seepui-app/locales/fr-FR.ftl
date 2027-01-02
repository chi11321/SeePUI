app-title = SeePUI
app-subtitle = Capture, annotation, OCR et épinglage

# Menu système et barre d’état
menu-capture = Capturer
menu-pin-clipboard = Épingler le presse-papiers
menu-code-image = Image de code depuis le presse-papiers
menu-settings = Paramètres…
menu-about = À propos de SeePUI
menu-quit = Quitter SeePUI
menu-edit = Édition

# Fenêtre À propos
about-title = À propos de SeePUI
about-version = Version { $version }

# Actions
action-capture = Lancer la capture
capture-permission-warning = L’autorisation d’enregistrement d’écran est requise pour capturer les fenêtres
action-open-permission-settings = Autoriser
capture-accessibility-warning = L’accès Accessibilité permet de détecter précisément les éléments Web
action-open-accessibility-settings = Autoriser
action-close = Fermer
action-cancel = Annuler
action-reset = Réinitialiser
action-undo = Annuler
action-redo = Rétablir
action-ocr = OCR
action-ocr-copy-all = Tout copier
action-ocr-copy-selected = Copier la sélection
action-ocr-panel = Panneau texte
action-ocr-exit = Quitter l’OCR
action-scroll = Capture défilante
action-scroll-next = Capturer l’écran suivant
action-scroll-finish = Terminer l’assemblage
action-scroll-auto-up = Défilement auto vers le haut
action-scroll-auto-down = Défilement auto vers le bas
action-scroll-auto-stop = Arrêter le défilement auto
action-scroll-preview = Aperçu en direct
action-scroll-reset = Réinitialiser
action-scroll-edit = Terminer et éditer
action-copy = Copier
action-save = Enregistrer
action-confirm = Confirmer
action-pin = Épingler

# Panneau OCR
ocr-panel-title = Texte reconnu
ocr-lines-count = { $count } lignes
ocr-empty = Aucun texte reconnu dans la sélection
ocr-recognizing = Reconnaissance…
ocr-downloading = Téléchargement des modèles OCR…
ocr-copied = Copié
ocr-panel-hint = Cliquez sur une ligne pour la copier ou glissez sur le texte de l’image

# Contrôles de fenêtre
window-minimize = Réduire
window-maximize = Agrandir
window-restore = Restaurer

# Outils d’annotation
tool-line = Ligne
tool-ellipse = Cercle
tool-rect = Rectangle
tool-arrow = Flèche
tool-brush = Pinceau
tool-brush-mosaic = Pinceau mosaïque
tool-mosaic = Mosaïque
tool-text = Texte
toolbar-drag-handle = Déplacer la barre
toolbar-color = Couleur
toolbar-color-custom = Couleur personnalisée
toolbar-thickness = Épaisseur
scroll-status = { $frames } images ({ $width }×{ $height })
scroll-live-status = Défilement · { $frames } images ({ $width }×{ $height })
scroll-slow-down = Ralentissez le défilement
scroll-preview-title = Aperçu du défilement
scroll-frame-title = Zone de défilement

# Raccourcis
hotkey-change = Modifier
hotkey-recording = Appuyez sur les touches…

# Résumé
launcher-pins-count = Épingles : { $count }

# Messages d’état
status-no-monitors = Aucun écran détecté
status-capture-started = Capture en cours
status-capture-permission-denied = Autorisez SeePUI dans Réglages Système > Confidentialité et sécurité > Enregistrement de l’écran
status-capture-failed = Échec de la capture : { $error }
status-hotkey-error = Avertissement raccourci : { $error }
status-autostart-error = Échec du démarrage automatique : { $error }
status-scroll-stitched = { $frames } images assemblées
status-scroll-failed = Échec de la capture défilante : { $error }
status-ocr-done = OCR terminé ({ $backend }) : { $count }
status-ocr-failed = Échec OCR : { $error }
status-copied-image = Copié dans le presse-papiers
status-copied-text = Texte reconnu copié
status-saved-image = Enregistré dans { $path }
status-save-failed = Échec de l’enregistrement : { $error }
status-pinned = Épinglé #{ $id }
status-settings-save-failed = Échec de l’enregistrement : { $error }
status-settings-reset = Paramètres par défaut restaurés

# Fenêtre épinglée
pin-title = Épingle #{ $id }
pin-image-alt = Image épinglée
pin-menu-copy = Copier l’image
pin-menu-reset-zoom = Taille réelle (100%)
pin-menu-opacity = Opacité
pin-copied = Copié

# Canevas de capture
canvas-aria-label = Canevas de capture

# Onglets et options des paramètres
settings-tab-capture = Capture
settings-tab-general = Général
settings-tab-hotkeys = Raccourcis
settings-tab-ocr = OCR

settings-language = Langue
settings-language-system = Système
settings-launch-at-login = Lancer à l’ouverture de session
settings-show-on-launch = Afficher les réglages au lancement
settings-save-dir = Dossier d’enregistrement
settings-save-dir-placeholder = Demander à chaque fois
settings-pick-dir = Parcourir

settings-hotkey-capture = Capture
settings-hotkey-pin = Épingler le presse-papiers
settings-hotkey-code-image = Image de code depuis le presse-papiers

settings-ocr-backend = Moteur
settings-ocr-backend-auto = Auto
settings-ocr-backend-apple = Apple Vision
settings-ocr-backend-windows = Windows OCR
settings-ocr-backend-rust = Modèle Pure-Rust (ONNX)
settings-ocr-backend-franken = FrankenOCR (VLM)
settings-ocr-model-dir = Dossier des modèles
settings-ocr-model-dir-placeholder = Dossier par défaut
settings-ocr-download = Télécharger
settings-ocr-downloading = Téléchargement ({ $step }/{ $total }) : { $label }
settings-ocr-download-done = Modèles téléchargés
settings-ocr-download-failed = Échec du téléchargement : { $error }
settings-ocr-status-ready = Prêt
settings-ocr-status-missing = Modèles manquants

# Sections et descriptions
settings-capture-section = Capture rapide
settings-capture-tips = Tab pour changer de zone, F pour le plein écran, Entrée pour copier, Échap pour annuler
settings-general-section = Général
settings-save-section = Enregistrement
settings-launch-at-login-desc = Démarrer discrètement dans la barre d’état sans ouvrir la fenêtre principale
settings-show-on-launch-desc = Ouvre cette fenêtre lorsque vous lancez SeePUI vous-même. Le lancement à l’ouverture de session reste toujours dans la barre d’état
settings-save-dir-desc = Laisser vide pour choisir l’emplacement à chaque enregistrement
settings-hotkeys-global-section = Raccourcis globaux
settings-hotkeys-tools-section = Raccourcis des outils
settings-ocr-engine-section = Moteur de reconnaissance
settings-ocr-model-section = Modèles locaux
settings-ocr-model-desc = Les modèles OCR hors ligne téléchargés sont stockés dans ce dossier

settings-dir-button-hint = Clic gauche pour choisir, clic droit pour ouvrir

# Surligneur, filigrane et historique
menu-history = Historique
tool-highlighter = Surligneur
tool-watermark = Filigrane
tool-watermark-placeholder = Texte du filigrane
tool-watermark-tiled = Mosaïque
tool-watermark-single = Unique
tool-watermark-opacity = Opacité
settings-tab-history = Historique
history-section-title = Historique des captures
history-count = { $count } éléments
history-empty = Aucune capture enregistrée
history-open-folder = Ouvrir le dossier
history-clear = Tout effacer
history-delete = Supprimer
history-action-copy = Copié
history-action-save = Enregistré
history-action-pin = Épinglé
history-action-scroll = Défilement

# Saisie de raccourci et OCR silencieux
hotkey-unassigned = Non défini
hotkey-edit-hint = Clic gauche pour modifier, clic droit pour supprimer
settings-ocr-silent = OCR silencieux
settings-ocr-silent-desc = Reconnaître le texte en arrière-plan après la sélection ; double-cliquez sur le texte de l’image pour le sélectionner

# Format d'image, HDR et chargement asynchrone de l'historique
settings-save-format = Format d’image
settings-jpeg-quality = Qualité JPEG
settings-capture-hdr = Capture HDR
settings-capture-hdr-desc = Enregistrer en PNG HDR 16 bits sur les écrans HDR pour préserver la plage dynamique
history-loading = Chargement…

# Updates
settings-update-section = Mises à jour
settings-update-current = Version actuelle { $version }
settings-update-check = Rechercher des mises à jour
settings-update-checking = Recherche en cours…
settings-update-up-to-date = Vous utilisez la dernière version
settings-update-available = Nouvelle version { $version } disponible
settings-update-download = Télécharger
settings-update-failed = Échec de la recherche de mises à jour : { $error }
settings-update-install = Mettre à jour et redémarrer
settings-update-release-page = Notes de version
settings-update-downloading = Téléchargement en cours…
settings-update-installing = Vérification et installation de la mise à jour…
settings-update-restarting = Mise à jour prête, redémarrage…
settings-update-cancel = Annuler
settings-update-retry = Réessayer
settings-update-install-failed = Échec de la mise à jour : { $error }

# Toolbar settings tab
settings-tab-toolbar = Barre d'outils
settings-toolbar-enabled-section = Outils activés
settings-toolbar-available-section = Tous les outils
settings-toolbar-hint = Faites glisser les icônes entre les deux zones pour activer, désactiver ou réordonner. Un clic bascule aussi l'état.
settings-toolbar-placeholder-enable = Glissez des outils ici pour activer
settings-toolbar-placeholder-disable = Glissez des outils ici pour désactiver
settings-toolbar-icon-size = Taille des icônes
settings-toolbar-drop-remove = Glissez ici pour retirer
# Code Image
code-image-language-title = Choisir la langue
code-image-language-desc = Impossible de détecter la langue automatiquement. Choisissez-en une pour générer l'image de code.
code-image-language-field = Langue
code-image-language-confirm = Créer l'image
code-image-clipboard-empty = Le presse-papiers ne contient aucun texte
code-image-failed = Échec de l'image de code : { $error }
status-code-image-created = Image de code : { $language }

# Code Image settings tab
settings-tab-code-image = Image de code
settings-code-image-font-section = Typographie et mise en page
settings-code-image-font = Police
settings-code-image-font-default = Geist Mono (intégrée)
settings-code-image-line-numbers = Numéros de ligne
settings-code-image-line-numbers-desc = Afficher une colonne de numéros à côté du code
settings-code-image-style-section = Style et aperçu
settings-code-image-background = Arrière-plan
settings-code-image-background-gradient = Dégradé
settings-code-image-background-solid = Uni
settings-code-image-background-transparent = Transparent
settings-code-image-preview-loading = Génération de l'aperçu…
settings-code-image-preview-alt = Aperçu de l'image de code
settings-code-image-theme = Thème
settings-code-image-colors-section = Couleurs personnalisées
settings-code-image-colors-desc = Une couleur non modifiée est héritée du thème
settings-code-image-colors-reset = Réinitialiser les couleurs
settings-code-image-color-background = Fond de la carte
settings-code-image-color-title-bar = Barre de titre
settings-code-image-color-text = Texte
settings-code-image-color-keyword = Mot-clé
settings-code-image-color-type = Type
settings-code-image-color-constant = Constante
settings-code-image-color-string = Chaîne
settings-code-image-color-number = Nombre
settings-code-image-color-comment = Commentaire
settings-code-image-color-function = Fonction
settings-code-image-color-property = Propriété
settings-code-image-color-operator = Opérateur
settings-code-image-color-attribute = Attribut / annotation
settings-code-image-reset = Réinitialiser les paramètres d'image de code

# Gomme et notifications OCR silencieux
tool-eraser = Gomme
ocr-silent-recognizing = Reconnaissance du texte…
ocr-silent-no-text = Aucun texte détecté


# Comportement de la barre d'état
settings-tray-section = Comportement de la barre d'état
settings-tray-left-click = Clic gauche sur l'icône
settings-tray-right-click = Clic droit sur l'icône
settings-tray-action-menu = Ouvrir le menu

settings-hotkey-capture-fullscreen = Capture plein écran instantanée
