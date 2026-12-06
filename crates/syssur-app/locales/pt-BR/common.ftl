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
