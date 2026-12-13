# Menus gerais, barra de ferramentas, visualizações, configurações, diálogos e mensagens de status (pt-BR)

project = Projeto
rover-system = Sistema Rover
doorbell-system = Sistema de Campainha (Tutorial)
new-blank-project = Novo Projeto em Branco
toggle-explorer = Explorador
toggle-inspector = Inspetor
toggle-ai = Assistente de IA
sync-and-git = Sync & Git

general = Geral
interconnection = Interconexão
action-flow = Fluxo de Ações
state-transition = Estado
sequence = Sequência
geometry = Geometria
grid = Grade
browser = Navegador

interchange = Intercâmbio (.kpar / JSON / XMI)
auto-layout = Auto-Layout
save-layout = Salvar Layout
reset-wire-routing = Redefinir Roteamento
orientation-tb = CB
orientation-lr = ED
palette = Paleta
wire = Fio:
fit = Ajustar
format = Formatar

connect = Conectar
disconnect = Desconectar
commit-git-snapshot = Salvar Snapshot Git
settings = Configurações
online = Online
syncing = Sincronizando
offline = Offline
undo = Desfazer
redo = Refazer
cmd = Cmd:
diagnostics = Diagnósticos
history = Histórico

tab-explorer = Explorador do Modelo
tab-diagram = Diagrama SysML v2
tab-details = Detalhes
tab-code-editor = Código .sysml
tab-ai = IA
tab-traceability = Rastreabilidade
tab-verification = Verificação

display-and-hidpi = Exibição e Escala HiDPI
auto-hidpi = Aumento automático HiDPI
detected-dpi = Escala DPI nativa do SO
ui-scale = Escala de Zoom da UI
base-font-size = Tamanho Base da Fonte (pt)
language = Idioma
language-auto = Padrão do Sistema
reset-defaults = Restaurar Padrões
close = Fechar

rename-title = Renomear Elemento
apply = Aplicar
cancel = Cancelar

status-imported-files = { $count ->
    [one] 1 arquivo de modelo importado
   *[other] { $count } arquivos de modelo importados
}
status-saved-files = { $count ->
    [one] 1 arquivo salvo em { $target }
   *[other] { $count } arquivos salvos em { $target }
}

save-to-target-tip = Salvar em { $target } (Ctrl+S)
save-model-tip = Salvar modelo... (Ctrl+S)
sync-display-name = Nome de exibição:
sync-your-name-hint = Seu nome
sync-ws-url = URL WebSocket do servidor:
sync-git-requested = Commit de snapshot Git solicitado...
sync-peer-file = Arquivo
sync-peer-view = Visão
sync-peer-selected = Selecionado
status-ready = Pronto

split-pkg-subtitle = Pacote: { $pkg } (de { $file })
split-pkg-new-file = Novo arquivo no espaço de trabalho (.sysml):
split-pkg-browse = Procurar...
split-pkg-add-import = Adicionar `private import { $pkg }::*;` no pacote pai
split-pkg-preserve-imports = Preservar os imports do arquivo/pacote envolvente
split-pkg-switch-file = Mudar arquivo ativo do editor para o novo arquivo
split-pkg-save-disk = Salvar novo arquivo no disco imediatamente
split-pkg-disk-path = Caminho no disco: { $path }

view-textual = Textual
view-textual-tip = Renderizar visão como notação textual canônica SysML v2 (Views::asTextualNotation)
view-flip-orientation-tip = Alternar CB / ED
view-save-layout-view-tip = Salvar posições, tamanhos, portas e conexões como @DiagramLayout nesta view .sysml
view-save-layout-root-tip = Criar um novo bloco view SysML expondo esta raiz e salvar @DiagramLayout em .sysml
export-menu = Exportar...
export-save-svg = Salvar SVG...
export-save-png = Salvar PNG...
export-save-puml = Salvar PlantUML (.puml)...
export-save-mermaid = Salvar Mermaid (.mmd)...
export-copy-svg = Copiar SVG
export-copy-puml = Copiar PlantUML
export-copy-mermaid = Copiar Mermaid
export-theme-label = Tema:
export-theme-light = Claro
export-theme-dark = Escuro
cjk-font-loading = Carregando fonte CJK...
cjk-font-unavailable = Fonte CJK indisponível (instale Noto Sans CJK ou forneça fonts/)
theme-appearance = Aparência
theme-label = Tema
theme-dark = Escuro
theme-light = Claro
theme-toggle-tip = Alternar entre tema Escuro e Claro

rail-explorer = Explorador do Modelo
rail-traceability = Rastreabilidade
rail-verification = Verificação
rail-ai = Assistente de IA
rail-settings = Configurações

cmd-pal-trigger = Buscar elementos, visões e comandos…  (Ctrl+K)
cmd-pal-hint = Digite para buscar elementos, visões ou ações (ou `> part x : T` para CLI)…
cmd-pal-empty = Nenhum elemento, visão ou comando correspondente
cmd-pal-kind-action = Ação
cmd-pal-kind-view = Visão
cmd-pal-kind-cli = CLI rápido
cmd-pal-act-toggle-theme = Alternar tema Escuro / Claro
cmd-pal-act-toggle-focus = Alternar modo Foco no diagrama
cmd-pal-act-toggle-ports = Mostrar / ocultar rótulos das portas
cmd-pal-act-toggle-explorer = Mostrar / ocultar Explorador
cmd-pal-act-toggle-inspector = Mostrar / ocultar Inspetor
cmd-pal-act-open-verification = Abrir painel de Verificação
cmd-pal-act-open-traceability = Abrir matriz de Rastreabilidade
cmd-pal-act-open-ai = Abrir Assistente de IA
cmd-pal-act-open-settings = Abrir Configurações

hud-zoom-in-tip = Ampliar
hud-zoom-out-tip = Reduzir
hud-zoom-reset-tip = Redefinir zoom para 100%
hud-fit-tip = Ajustar diagrama à janela
hud-focus = Foco
hud-focus-tip = Modo Foco: atenuar conexões não ligadas ao elemento selecionado
hud-ports = Portas
hud-ports-tip = Exibir ou ocultar nomes das portas (ocultos abaixo de 45%)
hud-help-tip = Navegação e atalhos da tela
hud-help-title = Atalhos do Diagrama
hud-help-pan = Arrastar fundo / botão do meio: Mover visão
hud-help-zoom = Roda do mouse: Zoom no cursor
hud-help-move = Arrastar nó: Mover bloco
hud-help-multiselect = Ctrl/Shift+Clique ou Arrastar fundo: Seleção múltipla
hud-help-wire = Shift+Arrastar porta -> porta: Conectar
hud-help-palette = Ctrl+K: Abrir paleta de comandos e símbolos
hud-banner-wiring = Conectando ({ $kind }) de { $node }.{ $port }: clique na porta de destino (Esc para cancelar)
hud-banner-rel = Relação { $rel }: clique no nó de destino (Esc para cancelar)
hud-banner-tool = Ferramenta: { $tool } (clique no fundo ou contêiner, Esc para cancelar)
hud-banner-selected = Selecionados: { $count } nós (arraste para mover, Esc para limpar)
alm-sync = Sincro ALM
alm-sync-tip = Sincronizar requisitos e restrições com Codebeamer, OSLC ou ReqIF
alm-tab-connection = Conexão e Trackers
alm-tab-preview = Prévia e Conflitos
alm-provider = Provedor:
alm-base-url = URL do servidor / catálogo:
alm-project-id = ID do projeto:
alm-auth-mode = Autenticação:
alm-username = Usuário:
alm-password = Senha:
alm-token = Token Bearer:
alm-remember-creds = Lembrar credenciais localmente
alm-test-connection = Testar conexão e carregar trackers
alm-trackers-heading = Mapeamento de Trackers
alm-add-tracker = + Adicionar Tracker
alm-direction = Direção:
alm-preview-diff = Visualizar diff
alm-apply-sync = Aplicar seleção
alm-reqif-import = Importar ReqIF...
alm-reqif-export = Exportar ReqIF...
cmd-pal-act-open-alm = Abrir Sincronização ALM / Codebeamer
recent-workspaces = Espaços recentes
recent-workspaces-empty = (Nenhum espaço recente)
clear-recent-workspaces = Limpar recentes
alm-discover-fields = Descobrir campos
alm-oauth-sign-in = Entrar via SSO
alm-auth-url = URL de Auth:
alm-token-url = URL do Token:
alm-client-id = ID do Cliente:
alm-scopes = Escopos:
about-heading = Sobre o Syssur
about-version = Versão:
about-commit = Commit:
about-build-date = Data de compilação:
about-runtime = Ambiente:
about-copy-info = Copiar informações de versão
about-copied = Informações de versão copiadas para a área de transferência
preset-automotive-aeb = Frenagem de emergência AEB (ISO 26262 HARA)
tab-hara = Matriz HARA
rail-hara = Matriz HARA ISO 26262
cmd-pal-act-open-hara = Abrir matriz HARA ISO 26262
preset-connected-vehicle-tara = Veículo conectado (ISO 21434 TARA)
tab-tara = Cibersegurança TARA
rail-tara = Cibersegurança TARA ISO 21434
cmd-pal-act-open-tara = Abrir cibersegurança TARA ISO 21434
preset-vehicle-product-line = Linha de Produto Veículo (MBPLE)
tab-variability = Matriz de Variabilidade
rail-variability = Matriz de Variabilidade MBPLE
cmd-pal-act-open-variability = Abrir matriz de variabilidade MBPLE
trace-sub-matrix = Matriz de rastreabilidade
trace-sub-suspect-links = Links suspeitos
trace-action-init-baseline = Inicializar / Atualizar baseline
trace-action-ack-selected = Confirmar seleção
trace-sub-req-quality = Qualidade e Glossário
trace-action-number-missing = Numerar IDs ausentes
trace-action-fix-duplicates = Corrigir IDs duplicados
trace-action-formalize = Formalizar
