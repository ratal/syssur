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
