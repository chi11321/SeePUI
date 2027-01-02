app-title = SeePUI
app-subtitle = Captura, anotação, OCR e fixação

# Menu do sistema e bandeja
menu-capture = Capturar
menu-pin-clipboard = Fixar área de transferência
menu-code-image = Imagem de código da área de transferência
menu-settings = Configurações…
menu-about = Sobre o SeePUI
menu-quit = Sair do SeePUI
menu-edit = Editar

# Janela Sobre
about-title = Sobre o SeePUI
about-version = Versão { $version }

# Ações
action-capture = Iniciar captura
capture-permission-warning = É necessária permissão de gravação de tela para capturar janelas
action-open-permission-settings = Conceder acesso
capture-accessibility-warning = A permissão de acessibilidade permite encaixe preciso em elementos web
action-open-accessibility-settings = Conceder acesso
action-close = Fechar
action-cancel = Cancelar
action-reset = Restaurar padrão
action-undo = Desfazer
action-redo = Refazer
action-ocr = OCR
action-ocr-copy-all = Copiar tudo
action-ocr-copy-selected = Copiar seleção
action-ocr-panel = Painel de texto
action-ocr-exit = Sair do OCR
action-scroll = Captura com rolagem
action-scroll-next = Capturar próxima tela
action-scroll-finish = Concluir junção
action-scroll-auto-up = Rolagem automática para cima
action-scroll-auto-down = Rolagem automática
action-scroll-auto-stop = Parar rolagem automática
action-scroll-preview = Prévia ao vivo
action-scroll-reset = Redefinir
action-scroll-edit = Concluir e editar
action-copy = Copiar
action-save = Salvar
action-confirm = Confirmar
action-pin = Fixar

# Painel OCR
ocr-panel-title = Texto reconhecido
ocr-lines-count = { $count } linhas
ocr-empty = Nenhum texto reconhecido na seleção
ocr-recognizing = Reconhecendo…
ocr-downloading = Baixando modelos OCR…
ocr-copied = Copiado
ocr-panel-hint = Clique em uma linha para copiar ou arraste sobre o texto na imagem

# Controles de janela
window-minimize = Minimizar
window-maximize = Maximizar
window-restore = Restaurar

# Ferramentas de anotação
tool-line = Linha
tool-ellipse = Círculo
tool-rect = Retângulo
tool-arrow = Seta
tool-brush = Pincel
tool-brush-mosaic = Pincel mosaico
tool-mosaic = Mosaico
tool-text = Texto
toolbar-drag-handle = Arrastar barra
toolbar-color = Cor
toolbar-color-custom = Cor personalizada
toolbar-thickness = Espessura
scroll-status = { $frames } quadros ({ $width }×{ $height })
scroll-live-status = Rolando · { $frames } quadros ({ $width }×{ $height })
scroll-slow-down = Role mais devagar
scroll-preview-title = Prévia da rolagem
scroll-frame-title = Área de rolagem

# Gravador de atalhos
hotkey-change = Alterar
hotkey-recording = Pressione teclas…

# Resumo
launcher-pins-count = Fixados: { $count }

# Mensagens de status
status-no-monitors = Nenhum monitor encontrado
status-capture-started = Capturando
status-capture-permission-denied = Permita o SeePUI em Ajustes do Sistema > Privacidade e Segurança > Gravação de Tela
status-capture-failed = Falha na captura: { $error }
status-hotkey-error = Aviso de atalho: { $error }
status-autostart-error = Falha ao iniciar automaticamente: { $error }
status-scroll-stitched = { $frames } quadros unidos
status-scroll-failed = Falha na captura com rolagem: { $error }
status-ocr-done = OCR concluído ({ $backend }): { $count }
status-ocr-failed = Falha no OCR: { $error }
status-copied-image = Copiado para a área de transferência
status-copied-text = Texto reconhecido copiado
status-saved-image = Salvo em { $path }
status-save-failed = Falha ao salvar imagem: { $error }
status-pinned = Fixado #{ $id }
status-settings-save-failed = Falha ao salvar: { $error }
status-settings-reset = Padrões restaurados

# Janela fixada
pin-title = Fixado #{ $id }
pin-image-alt = Imagem fixada
pin-menu-copy = Copiar imagem
pin-menu-reset-zoom = Tamanho real (100%)
pin-menu-opacity = Opacidade
pin-copied = Copiado

# Tela de captura
canvas-aria-label = Tela de captura

# Abas e opções
settings-tab-capture = Captura
settings-tab-general = Geral
settings-tab-hotkeys = Atalhos
settings-tab-ocr = OCR

settings-language = Idioma
settings-language-system = Sistema
settings-launch-at-login = Iniciar com o sistema
settings-show-on-launch = Mostrar configurações ao iniciar
settings-save-dir = Pasta de salvamento
settings-save-dir-placeholder = Perguntar sempre
settings-pick-dir = Procurar

settings-hotkey-capture = Captura
settings-hotkey-pin = Fixar área de transferência
settings-hotkey-code-image = Imagem de código da área de transferência

settings-ocr-backend = Motor
settings-ocr-backend-auto = Automático
settings-ocr-backend-apple = Apple Vision
settings-ocr-backend-windows = Windows OCR
settings-ocr-backend-rust = Modelo Pure-Rust (ONNX)
settings-ocr-backend-franken = FrankenOCR (VLM)
settings-ocr-model-dir = Pasta de modelos
settings-ocr-model-dir-placeholder = Pasta padrão
settings-ocr-download = Baixar
settings-ocr-downloading = Baixando ({ $step }/{ $total }): { $label }
settings-ocr-download-done = Modelos baixados
settings-ocr-download-failed = Falha no download: { $error }
settings-ocr-status-ready = Pronto
settings-ocr-status-missing = Modelos ausentes

# Seções e descrições
settings-capture-section = Captura rápida
settings-capture-tips = Tab alterna regiões, F tela cheia, Enter copia, Esc cancela
settings-general-section = Geral
settings-save-section = Salvamento
settings-launch-at-login-desc = Inicia silenciosamente na barra de status no login sem abrir a janela principal
settings-show-on-launch-desc = Abre esta janela quando você inicia o SeePUI manualmente. Ao iniciar com o sistema, fica sempre só na barra de status
settings-save-dir-desc = Deixe em branco para escolher o local a cada salvamento
settings-hotkeys-global-section = Atalhos globais
settings-hotkeys-tools-section = Atalhos de ferramentas
settings-ocr-engine-section = Motor de reconhecimento
settings-ocr-model-section = Modelos locais
settings-ocr-model-desc = Os modelos OCR offline baixados são salvos nesta pasta

settings-dir-button-hint = Clique esquerdo para escolher, clique direito para abrir

# Marca-texto, marca d'água e histórico
menu-history = Histórico
tool-highlighter = Marca-texto
tool-watermark = Marca d'água
tool-watermark-placeholder = Texto da marca d'água
tool-watermark-tiled = Lado a lado
tool-watermark-single = Único
tool-watermark-opacity = Opacidade
settings-tab-history = Histórico
history-section-title = Histórico de capturas
history-count = { $count } itens
history-empty = Nenhuma captura registrada ainda
history-open-folder = Abrir pasta
history-clear = Limpar tudo
history-delete = Excluir
history-action-copy = Copiado
history-action-save = Salvo
history-action-pin = Fixado
history-action-scroll = Rolagem

# Entrada de atalho e OCR silencioso
hotkey-unassigned = Não definido
hotkey-edit-hint = Clique esquerdo para editar, clique direito para remover
settings-ocr-silent = OCR silencioso
settings-ocr-silent-desc = Reconhece texto em segundo plano após selecionar a área; dê duplo clique no texto da imagem para selecioná-lo

# Formato de imagem, HDR e histórico assíncrono
settings-save-format = Formato de imagem
settings-jpeg-quality = Qualidade JPEG
settings-capture-hdr = Captura HDR
settings-capture-hdr-desc = Salvar PNG HDR de 16 bits em telas HDR para preservar a faixa dinâmica
history-loading = Carregando…

# Updates
settings-update-section = Atualizações
settings-update-current = Versão atual { $version }
settings-update-check = Verificar atualizações
settings-update-checking = Verificando…
settings-update-up-to-date = Você está na versão mais recente
settings-update-available = Nova versão { $version } disponível
settings-update-download = Baixar
settings-update-failed = Falha ao verificar atualizações: { $error }
settings-update-install = Atualizar e reiniciar
settings-update-release-page = Notas da versão
settings-update-downloading = Baixando…
settings-update-installing = Verificando e instalando a atualização…
settings-update-restarting = Atualização pronta, reiniciando…
settings-update-cancel = Cancelar
settings-update-retry = Tentar novamente
settings-update-install-failed = Falha na atualização: { $error }

# Toolbar settings tab
settings-tab-toolbar = Barra de ferramentas
settings-toolbar-enabled-section = Ferramentas ativadas
settings-toolbar-available-section = Todas as ferramentas
settings-toolbar-hint = Arraste os ícones entre as duas áreas para ativar, desativar ou reordenar. Clique para alternar.
settings-toolbar-placeholder-enable = Arraste ferramentas aqui para ativar
settings-toolbar-placeholder-disable = Arraste ferramentas aqui para desativar
settings-toolbar-icon-size = Tamanho do ícone
settings-toolbar-drop-remove = Arraste aqui para remover
# Code Image
code-image-language-title = Escolher linguagem
code-image-language-desc = Não foi possível detectar a linguagem automaticamente. Escolha uma para gerar a imagem de código.
code-image-language-field = Linguagem
code-image-language-confirm = Criar imagem
code-image-clipboard-empty = A área de transferência não tem texto para converter
code-image-failed = Falha na imagem de código: { $error }
status-code-image-created = Imagem de código: { $language }

# Code Image settings tab
settings-tab-code-image = Imagem de código
settings-code-image-font-section = Tipografia e layout
settings-code-image-font = Fonte
settings-code-image-font-default = Geist Mono (integrada)
settings-code-image-line-numbers = Números de linha
settings-code-image-line-numbers-desc = Mostrar uma coluna de números ao lado do código
settings-code-image-style-section = Estilo e pré-visualização
settings-code-image-background = Fundo
settings-code-image-background-gradient = Gradiente
settings-code-image-background-solid = Sólido
settings-code-image-background-transparent = Transparente
settings-code-image-preview-loading = Gerando pré-visualização…
settings-code-image-preview-alt = Pré-visualização da imagem de código
settings-code-image-theme = Tema
settings-code-image-colors-section = Cores personalizadas
settings-code-image-colors-desc = Uma cor não alterada é herdada do tema
settings-code-image-colors-reset = Redefinir cores
settings-code-image-color-background = Fundo do cartão
settings-code-image-color-title-bar = Barra de título
settings-code-image-color-text = Texto
settings-code-image-color-keyword = Palavra-chave
settings-code-image-color-type = Tipo
settings-code-image-color-constant = Constante
settings-code-image-color-string = Texto
settings-code-image-color-number = Número
settings-code-image-color-comment = Comentário
settings-code-image-color-function = Função
settings-code-image-color-property = Propriedade
settings-code-image-color-operator = Operador
settings-code-image-color-attribute = Atributo / anotação
settings-code-image-reset = Redefinir configurações de imagem de código

# Borracha e avisos de OCR silencioso
tool-eraser = Borracha
ocr-silent-recognizing = Reconhecendo texto…
ocr-silent-no-text = Nenhum texto detectado


# Comportamento da bandeja
settings-tray-section = Comportamento da bandeja
settings-tray-left-click = Clique esquerdo na bandeja
settings-tray-right-click = Clique direito na bandeja
settings-tray-action-menu = Abrir menu

settings-hotkey-capture-fullscreen = Captura instantânea de tela cheia
