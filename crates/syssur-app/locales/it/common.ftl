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
theme-appearance = Aspetto
theme-label = Tema
theme-dark = Scuro
theme-light = Chiaro
theme-toggle-tip = Passa da tema Scuro a Chiaro e viceversa

rail-explorer = Esploratore del modello
rail-traceability = Tracciabilità
rail-verification = Verifica
rail-ai = Assistente IA
rail-settings = Impostazioni

cmd-pal-trigger = Cerca elementi, viste e comandi…  (Ctrl+K)
cmd-pal-hint = Digita per cercare elementi, viste o azioni (o `> part x : T` per CLI rapido)…
cmd-pal-empty = Nessun elemento, vista o comando corrispondente
cmd-pal-kind-action = Azione
cmd-pal-kind-view = Vista
cmd-pal-kind-cli = CLI rapido
cmd-pal-act-toggle-theme = Cambia tema Scuro / Chiaro
cmd-pal-act-toggle-focus = Attiva/disattiva modalità Focus nel diagramma
cmd-pal-act-toggle-ports = Mostra/nascondi etichette delle porte
cmd-pal-act-toggle-explorer = Mostra/nascondi Esploratore
cmd-pal-act-toggle-inspector = Mostra/nascondi Ispettore
cmd-pal-act-open-verification = Apri pannello Verifica
cmd-pal-act-open-traceability = Apri matrice Tracciabilità
cmd-pal-act-open-ai = Apri Assistente IA
cmd-pal-act-open-settings = Apri Impostazioni

hud-zoom-in-tip = Ingrandisci
hud-zoom-out-tip = Riduci
hud-zoom-reset-tip = Ripristina zoom al 100%
hud-fit-tip = Adatta diagramma all'area visibile
hud-focus = Focus
hud-focus-tip = Modalità Focus: attenua i collegamenti non connessi alla selezione
hud-ports = Porte
hud-ports-tip = Mostra/nascondi etichette porte (nascoste sotto il 45%)
hud-help-tip = Navigazione e scorciatoie dell'area grafica
hud-help-title = Scorciatoie area grafica
hud-help-pan = Trascina sfondo / tasto centrale: Sposta vista
hud-help-zoom = Rotellina: Zoom verso il cursore
hud-help-move = Trascina blocco: Sposta blocco
hud-help-multiselect = Ctrl/Maiusc+Clic o Trascina sfondo: Selezione multipla
hud-help-wire = Maiusc+Trascina porta -> porta: Collega
hud-help-palette = Ctrl+K: Apri tavolozza comandi e simboli
hud-banner-wiring = Collegamento ({ $kind }) da { $node }.{ $port }: clicca sulla porta di destinazione (Esc per annullare)
hud-banner-rel = Relazione { $rel }: clicca sul nodo di destinazione (Esc per annullare)
hud-banner-tool = Strumento: { $tool } (clicca su sfondo o contenitore, Esc per annullare)
hud-banner-selected = Selezionati: { $count } nodi (trascina per spostare, Esc per azzerare)
alm-sync = Sincro ALM
alm-sync-tip = Sincronizza requisiti e vincoli con Codebeamer, OSLC o ReqIF
alm-tab-connection = Connessione e Tracker
alm-tab-preview = Anteprima e Conflitti
alm-provider = Provider:
alm-base-url = URL server / catalogo:
alm-project-id = ID progetto:
alm-auth-mode = Autenticazione:
alm-username = Utente:
alm-password = Password:
alm-token = Token Bearer:
alm-remember-creds = Ricorda credenziali localmente
alm-test-connection = Testa connessione e carica tracker
alm-trackers-heading = Mappatura Tracker
alm-add-tracker = + Aggiungi Tracker
alm-direction = Direzione:
alm-preview-diff = Anteprima diff
alm-apply-sync = Applica selezione
alm-reqif-import = Importa ReqIF...
alm-reqif-export = Esporta ReqIF...
cmd-pal-act-open-alm = Apri Sincronizzazione ALM / Codebeamer
recent-workspaces = Aree di lavoro recenti
recent-workspaces-empty = (Nessuna area recente)
clear-recent-workspaces = Cancella recenti
alm-discover-fields = Scopri campi
alm-oauth-sign-in = Accedi tramite SSO
alm-auth-url = URL Auth:
alm-token-url = URL Token:
alm-client-id = Client ID:
alm-scopes = Ambiti:
about-heading = Informazioni su Syssur
about-version = Versione:
about-commit = Commit:
about-build-date = Data di compilazione:
about-runtime = Ambiente:
about-copy-info = Copia info versione
about-copied = Informazioni di versione copiate negli appunti
preset-automotive-aeb = Frenata d'emergenza AEB (ISO 26262 HARA)
tab-hara = Matrice HARA
rail-hara = Matrice HARA ISO 26262
cmd-pal-act-open-hara = Apri matrice HARA ISO 26262
preset-connected-vehicle-tara = Veicolo connesso (ISO 21434 TARA)
tab-tara = Sicurezza TARA
rail-tara = Cybersicurezza TARA ISO 21434
cmd-pal-act-open-tara = Apri cybersicurezza TARA ISO 21434
preset-vehicle-product-line = Linea di Prodotto Veicolo (MBPLE)
tab-variability = Matrice di Variabilità
rail-variability = Matrice di Variabilità MBPLE
cmd-pal-act-open-variability = Apri matrice di variabilità MBPLE
trace-sub-matrix = Matrice di tracciabilità
trace-sub-suspect-links = Collegamenti sospetti
trace-action-init-baseline = Inizializza / Aggiorna baseline
trace-action-ack-selected = Conferma selezione
trace-sub-req-quality = Qualità e Glossario
trace-action-number-missing = Numera ID mancanti
trace-action-fix-duplicates = Risolvi ID duplicati
trace-action-formalize = Formalizza
preset-autosar-vehicle-ecu = Centralina veicolo AUTOSAR (ARXML)
export-arxml = Esporta ARXML (.arxml)
preset-ev-thermal-cruise-sil = EV Termico e Cruise SIL (FMI / Trade Study)
tab-simulation = Simulazione
rail-simulation = Simulazione (Esecuzione e FMI SIL)
cmd-pal-act-open-simulation = Apri Simulazione (Esecuzione e FMI SIL)
sim-sub-execution-mockup = Esecuzione e UI Mock-up
sim-sub-fmi-rhai = Co-Simulazione (FMI / Rhai SIL)
tab-trade-studies = Studi di compromesso
rail-trade-studies = Compromessi, Monte-Carlo e Solver
cmd-pal-act-open-trade-studies = Apri Studi di compromesso e Monte-Carlo
trade-sub-what-if = Trade Study e What-If
trade-sub-monte-carlo = Monte-Carlo
trade-sub-solvers = Solver multifisici e Sensori

migrate-include-diagrams = Includi diagrammi (views.sysml)
migrate-include-layouts = Mantieni layout dei diagrammi (@DiagramLayout)
migrate-pick-notation = + .notation (Papyrus)...

docgen-open = Genera documento (Word / PDF)...
docgen-open-tip = Genera report configurabili in Word (.docx), PDF vettoriale, HTML o Markdown
docgen-export-docx = Esporta Word (.docx)
docgen-export-pdf = Esporta PDF (.pdf)
docgen-export-html = Esporta HTML (.html)
docgen-export-md = Esporta Markdown (.md)
docgen-pick-template = Modello Word (.docx)...
docgen-pick-logo = Logo copertina (.png)...
docgen-save-spec = Salva .syssur-doc.json
docgen-load-spec = Carica .syssur-doc.json

governance-title = Governance e controllo degli accessi
governance-open-btn = Governance e accessi…
governance-role-label = Ruolo effettivo:
governance-bearer-token = Token Bearer / JWT:
governance-read-only-badge = Sola lettura (Black-Box):
governance-add-rule = + Aggiungi regola
governance-save-policy = Salva politica sul server
governance-audit-heading = Registro di audit
