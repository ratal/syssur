# General menus, toolbar, views, settings, dialogs, and parameterized status messages (en-US)

project = Project
rover-system = Rover System
doorbell-system = Doorbell System (Tutorial)
new-blank-project = New Blank Project
toggle-explorer = Explorer
toggle-inspector = Inspector
toggle-ai = AI Assistant
sync-and-git = Sync & Git

general = General
interconnection = Interconnection
action-flow = Action Flow
state-transition = State
sequence = Sequence
geometry = Geometry
grid = Grid
browser = Browser

interchange = Interchange (.kpar / JSON / XMI)
auto-layout = Auto-Layout
save-layout = Save Layout
reset-wire-routing = Reset Wire Routing
orientation-tb = TB
orientation-lr = LR
palette = Palette
wire = Wire:
fit = Fit
format = Format

connect = Connect
disconnect = Disconnect
commit-git-snapshot = Commit Git Snapshot
settings = Settings
online = Online
syncing = Syncing
offline = Offline
undo = Undo
redo = Redo
cmd = Cmd:
diagnostics = Diagnostics
history = History

tab-explorer = Model Explorer
tab-diagram = SysML v2 Diagram
tab-details = Details
tab-code-editor = .sysml Code
tab-ai = AI
tab-traceability = Traceability
tab-verification = Verification

display-and-hidpi = Display & HiDPI Scaling
auto-hidpi = Auto HiDPI boost
detected-dpi = Native OS DPI scale
ui-scale = UI Zoom Scale
base-font-size = Base Font Size (pt)
language = Language
language-auto = System Default
reset-defaults = Reset Defaults
close = Close

rename-title = Rename Element
apply = Apply
cancel = Cancel

status-imported-files = { $count ->
    [one] Imported 1 model file
   *[other] Imported { $count } model files
}
status-saved-files = { $count ->
    [one] Saved 1 file to { $target }
   *[other] Saved { $count } files to { $target }
}


save-to-target-tip = Save to { $target } (Ctrl+S)
save-model-tip = Save model... (Ctrl+S)
sync-display-name = Display Name:
sync-your-name-hint = Your name
sync-ws-url = Server WebSocket URL:
sync-git-requested = Requested Git snapshot commit...
sync-peer-file = File
sync-peer-view = View
sync-peer-selected = Selected
status-ready = Ready

split-pkg-subtitle = Package: { $pkg } (from { $file })
split-pkg-new-file = New workspace file (.sysml):
split-pkg-browse = Browse...
split-pkg-add-import = Add `private import { $pkg }::*;` in parent package
split-pkg-preserve-imports = Preserve enclosing file/package imports
split-pkg-switch-file = Switch editor active file to new file
split-pkg-save-disk = Save new file to disk immediately
split-pkg-disk-path = Disk path: { $path }

view-textual = Textual
view-textual-tip = Render view as canonical SysML v2 textual notation (Views::asTextualNotation)
view-flip-orientation-tip = Flip TB / LR
view-save-layout-view-tip = Save node positions, sizes, ports, and wiring as @DiagramLayout inside this view in .sysml
view-save-layout-root-tip = Create a new SysML view block exposing this root and save @DiagramLayout into .sysml
export-menu = Export...
export-save-svg = Save SVG...
export-save-png = Save PNG...
export-save-puml = Save PlantUML (.puml)...
export-save-mermaid = Save Mermaid (.mmd)...
export-copy-svg = Copy SVG
export-copy-puml = Copy PlantUML
export-copy-mermaid = Copy Mermaid
export-theme-label = Theme:
export-theme-light = Light
export-theme-dark = Dark
cjk-font-loading = Loading CJK font...
cjk-font-unavailable = CJK font unavailable (install Noto Sans CJK or provide fonts/)
theme-appearance = Appearance
theme-label = Theme
theme-dark = Dark
theme-light = Light
theme-toggle-tip = Switch Dark / Light theme

rail-explorer = Model Explorer
rail-traceability = Traceability
rail-verification = Verification
rail-ai = AI Assistant
rail-settings = Settings

cmd-pal-trigger = Search elements, views & commands…  (Ctrl+K)
cmd-pal-hint = Type to search elements, views, or actions (or `> part x : T` for quick CLI)…
cmd-pal-empty = No matching elements, views, or commands
cmd-pal-kind-action = Action
cmd-pal-kind-view = View
cmd-pal-kind-cli = Quick CLI
cmd-pal-act-toggle-theme = Toggle Dark / Light Theme
cmd-pal-act-toggle-focus = Toggle Canvas Selection Focus Mode
cmd-pal-act-toggle-ports = Toggle Canvas Port Labels
cmd-pal-act-toggle-explorer = Toggle Model Explorer
cmd-pal-act-toggle-inspector = Toggle Inspector Panel
cmd-pal-act-open-verification = Open Verification Dashboard
cmd-pal-act-open-traceability = Open Traceability Matrix
cmd-pal-act-open-ai = Open AI Assistant
cmd-pal-act-open-settings = Open Settings

hud-zoom-in-tip = Zoom in
hud-zoom-out-tip = Zoom out
hud-zoom-reset-tip = Reset zoom to 100%
hud-fit-tip = Fit diagram to viewport
hud-focus = Focus
hud-focus-tip = Focus Mode: dim unrelated connectors when an element is selected
hud-ports = Ports
hud-ports-tip = Show/hide port labels (auto-hidden below 45% zoom)
hud-help-tip = Canvas navigation & keyboard shortcuts
hud-help-title = Canvas Shortcuts
hud-help-pan = Drag background / Middle-drag: Pan canvas
hud-help-zoom = Scroll wheel: Zoom toward cursor
hud-help-move = Drag node: Move block
hud-help-multiselect = Ctrl/Shift+Click or Drag bg: Multi-select
hud-help-wire = Shift+Drag port -> port: Wire / connect
hud-help-palette = Ctrl+K: Open Command & Symbol Palette
hud-banner-wiring = Wiring ({ $kind }) from { $node }.{ $port }: click target port (Esc to cancel)
hud-banner-rel = Wiring { $rel }: click target node (Esc to cancel)
hud-banner-tool = Tool: { $tool } (click canvas or container, Esc to cancel)
hud-banner-selected = Selected: { $count } nodes (drag to move, Esc to clear)
alm-sync = ALM Sync
alm-sync-tip = Synchronize requirements & constraints with Codebeamer, OSLC, or ReqIF
alm-tab-connection = Connection & Trackers
alm-tab-preview = Sync Preview & Conflicts
alm-provider = Provider:
alm-base-url = Server / Catalog URL:
alm-project-id = Project ID:
alm-auth-mode = Auth Mode:
alm-username = Username:
alm-password = Password:
alm-token = Bearer Token:
alm-remember-creds = Remember credentials locally
alm-test-connection = Test Connection & Load Trackers
alm-trackers-heading = Tracker Mappings
alm-add-tracker = + Add Tracker
alm-direction = Direction:
alm-preview-diff = Preview Diff
alm-apply-sync = Apply Selected
alm-reqif-import = Import ReqIF...
alm-reqif-export = Export ReqIF...
cmd-pal-act-open-alm = Open ALM / Codebeamer Sync
recent-workspaces = Recent Workspaces
recent-workspaces-empty = (No recent workspaces)
clear-recent-workspaces = Clear Recent Workspaces
alm-discover-fields = Discover Fields
alm-oauth-sign-in = Sign in via SSO
alm-auth-url = Auth URL:
alm-token-url = Token URL:
alm-client-id = Client ID:
alm-scopes = Scopes:
about-heading = About Syssur
about-version = Version:
about-commit = Commit:
about-build-date = Build Date:
about-runtime = Runtime:
about-copy-info = Copy version info
about-copied = Version info copied to clipboard
preset-automotive-aeb = Automotive AEB (ISO 26262 HARA)
tab-hara = HARA Matrix
rail-hara = ISO 26262 HARA Matrix
cmd-pal-act-open-hara = Open ISO 26262 HARA Matrix
preset-connected-vehicle-tara = Connected Vehicle (ISO 21434 TARA)
tab-tara = TARA Cybersecurity
rail-tara = ISO 21434 TARA Cybersecurity
cmd-pal-act-open-tara = Open ISO 21434 TARA Cybersecurity
preset-vehicle-product-line = Vehicle Product Line (MBPLE)
tab-variability = Variability Matrix
rail-variability = MBPLE Variability Matrix
cmd-pal-act-open-variability = Open MBPLE Variability Matrix
trace-sub-matrix = Traceability Matrix
trace-sub-suspect-links = Suspect Links
trace-action-init-baseline = Initialize / Refresh Baseline
trace-action-ack-selected = Acknowledge Selected
trace-sub-req-quality = Quality & Glossary
trace-action-number-missing = Number Missing IDs
trace-action-fix-duplicates = Fix Duplicate IDs
trace-action-formalize = Formalize
preset-autosar-vehicle-ecu = AUTOSAR Vehicle ECU (ARXML)
export-arxml = Export ARXML (.arxml)
preset-ev-thermal-cruise-sil = EV Thermal & Cruise SIL (FMI / Trade Study)
tab-simulation = Simulation
rail-simulation = Simulation (Execution & FMI SIL)
cmd-pal-act-open-simulation = Open Simulation (Execution & FMI SIL)
sim-sub-execution-mockup = Execution & UI Mock-up
sim-sub-fmi-rhai = Co-Simulation (FMI / Rhai SIL)
tab-trade-studies = Trade Studies
rail-trade-studies = Trade Studies, Monte-Carlo & Solvers
cmd-pal-act-open-trade-studies = Open Trade Studies & Monte-Carlo
trade-sub-what-if = Trade Study & What-If
trade-sub-monte-carlo = Monte-Carlo
trade-sub-solvers = Multiphysics Solvers & Sensors

migrate-include-diagrams = Include diagrams (views.sysml)
migrate-include-layouts = Preserve diagram layouts (@DiagramLayout)
migrate-pick-notation = + .notation (Papyrus)...

docgen-open = Generate Document (Word / PDF)...
docgen-open-tip = Generate configurable Word (.docx), vector PDF, HTML, or Markdown engineering reports
docgen-export-docx = Export Word (.docx)
docgen-export-pdf = Export PDF (.pdf)
docgen-export-html = Export HTML (.html)
docgen-export-md = Export Markdown (.md)
docgen-pick-template = Corporate .docx Template...
docgen-pick-logo = Cover Logo (.png)...
docgen-save-spec = Save .syssur-doc.json
docgen-load-spec = Load .syssur-doc.json

governance-title = Governance & Access Control
governance-open-btn = Governance & Access…
governance-role-label = Effective Role:
governance-bearer-token = Bearer / JWT Token:
governance-read-only-badge = Read-Only (Black-Box):
governance-add-rule = + Add Rule
governance-save-policy = Save Policy to Server
governance-audit-heading = Audit Log
