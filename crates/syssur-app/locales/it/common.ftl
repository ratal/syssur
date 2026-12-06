# Menu generali, barra degli strumenti, viste, impostazioni e messaggi di stato (it)

project = Progetto
rover-system = Sistema Rover
doorbell-system = Campanello (Tutorial)
new-blank-project = Nuovo progetto vuoto
toggle-explorer = Esploratore
toggle-inspector = Ispettore
toggle-ai = Assistente IA
sync-and-git = Sync e Git

general = Generale
interconnection = Interconnessione
action-flow = Flusso di azioni
state-transition = Stato
sequence = Sequenza
geometry = Geometria
grid = Griglia
browser = Albero

interchange = Scambio (.kpar / JSON / XMI)
auto-layout = Layout automatico
save-layout = Salva layout
reset-wire-routing = Reimposta instradamento
orientation-tb = A-B
orientation-lr = S-D
palette = Tavolozza
wire = Collegamento:
fit = Adatta
format = Formatta

connect = Connetti
disconnect = Disconnetti
commit-git-snapshot = Esegui commit snapshot Git
settings = Impostazioni
online = In linea
syncing = Sincronizzazione
offline = Fuori linea
undo = Annulla
redo = Ripeti
cmd = Cmd:
diagnostics = Diagnostica
history = Cronologia

tab-explorer = Esploratore modello
tab-diagram = Diagramma SysML v2
tab-details = Dettagli
tab-code-editor = Codice .sysml
tab-ai = IA
tab-traceability = Tracciabilità
tab-verification = Verifica

display-and-hidpi = Schermo e scala HiDPI
auto-hidpi = Regolazione HiDPI automatica
detected-dpi = Scala DPI nativa del sistema
ui-scale = Scala interfaccia
base-font-size = Dimensione font base (pt)
language = Lingua
language-auto = Lingua di sistema
reset-defaults = Ripristina predefiniti
close = Chiudi

rename-title = Rinomina elemento
apply = Applica
cancel = Annulla

status-imported-files = { $count ->
    [one] Importato 1 file di modello
   *[other] Importati { $count } file di modello
}
status-saved-files = { $count ->
    [one] Salvato 1 file in { $target }
   *[other] Salvati { $count } file in { $target }
}


save-to-target-tip = Salva in { $target } (Ctrl+S)
save-model-tip = Salva modello... (Ctrl+S)
sync-display-name = Nome visualizzato:
sync-your-name-hint = Il tuo nome
sync-ws-url = URL WebSocket del server:
sync-git-requested = Commit snapshot Git richiesto...
sync-peer-file = File
sync-peer-view = Vista
sync-peer-selected = Selezione
status-ready = Pronto

split-pkg-subtitle = Pacchetto: { $pkg } (da { $file })
split-pkg-new-file = Nuovo file nell'area di lavoro (.sysml):
split-pkg-browse = Sfoglia...
split-pkg-add-import = Aggiungi `private import { $pkg }::*;` nel pacchetto padre
split-pkg-preserve-imports = Mantieni gli import del file/pacchetto contenitore
split-pkg-switch-file = Passa al nuovo file nell'editor attivo
split-pkg-save-disk = Salva subito il nuovo file su disco
split-pkg-disk-path = Percorso su disco: { $path }

view-textual = Testuale
view-textual-tip = Renderizza la vista come notazione testuale canonica SysML v2 (Views::asTextualNotation)
view-flip-orientation-tip = Alterna Alto-Basso / Sinistra-Destra
view-save-layout-view-tip = Salva posizioni, dimensioni, porte e collegamenti come @DiagramLayout in questa vista .sysml
view-save-layout-root-tip = Crea un nuovo blocco view SysML che espone questa radice e salva @DiagramLayout in .sysml
export-menu = Esporta...
export-save-svg = Salva SVG...
export-save-png = Salva PNG...
export-save-puml = Salva PlantUML (.puml)...
export-save-mermaid = Salva Mermaid (.mmd)...
export-copy-svg = Copia SVG
export-copy-puml = Copia PlantUML
export-copy-mermaid = Copia Mermaid
export-theme-label = Tema:
export-theme-light = Chiaro
export-theme-dark = Scuro
cjk-font-loading = Caricamento font CJK...
cjk-font-unavailable = Font CJK non disponibile (installa Noto Sans CJK o inseriscilo in fonts/)
