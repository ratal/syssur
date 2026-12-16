# Allgemeine Menüs, Symbolleiste, Ansichten, Einstellungen und Statusmeldungen (de)

project = Projekt
rover-system = Rover-System
doorbell-system = Türklingel (Tutorium)
new-blank-project = Neues leeres Projekt
toggle-explorer = Explorer
toggle-inspector = Inspektor
toggle-ai = KI-Assistent
sync-and-git = Sync & Git

general = Allgemein
interconnection = Verbindung
action-flow = Aktionsfluss
state-transition = Zustand
sequence = Sequenz
geometry = Geometrie
grid = Tabelle
browser = Strukturbaum

interchange = Austausch (.kpar / JSON / XMI)
auto-layout = Auto-Layout
save-layout = Layout speichern
reset-wire-routing = Leitungsrouting zurücksetzen
orientation-tb = O-U
orientation-lr = L-R
palette = Palette
wire = Leitung:
fit = Einpassen
format = Formatieren

connect = Verbinden
disconnect = Trennen
commit-git-snapshot = Git-Snapshot committen
settings = Einstellungen
online = Online
syncing = Synchronisiere
offline = Offline
undo = Rückgängig
redo = Wiederholen
cmd = Befehl:
diagnostics = Diagnose
history = Verlauf

tab-explorer = Modell-Explorer
tab-diagram = SysML v2-Diagramm
tab-details = Details
tab-code-editor = .sysml-Code
tab-ai = KI
tab-traceability = Rückverfolgbarkeit
tab-verification = Verifikation

display-and-hidpi = Anzeige & HiDPI-Skalierung
auto-hidpi = Auto-HiDPI-Verstärkung
detected-dpi = Native OS-DPI-Skalierung
ui-scale = UI-Zoomfaktor
base-font-size = Basisschriftgröße (pt)
language = Sprache
language-auto = Systemsprache
reset-defaults = Zurücksetzen
close = Schließen

rename-title = Element umbenennen
apply = Anwenden
cancel = Abbrechen

status-imported-files = { $count ->
    [one] 1 Modelldatei importiert
   *[other] { $count } Modelldateien importiert
}
status-saved-files = { $count ->
    [one] 1 Datei unter { $target } gespeichert
   *[other] { $count } Dateien unter { $target } gespeichert
}


save-to-target-tip = Speichern unter { $target } (Strg+S)
save-model-tip = Modell speichern... (Strg+S)
sync-display-name = Anzeigename:
sync-your-name-hint = Ihr Name
sync-ws-url = Server-WebSocket-URL:
sync-git-requested = Git-Snapshot-Commit angefordert...
sync-peer-file = Datei
sync-peer-view = Ansicht
sync-peer-selected = Auswahl
status-ready = Bereit

split-pkg-subtitle = Paket: { $pkg } (aus { $file })
split-pkg-new-file = Neue Workspace-Datei (.sysml):
split-pkg-browse = Durchsuchen...
split-pkg-add-import = `private import { $pkg }::*;` im übergeordneten Paket hinzufügen
split-pkg-preserve-imports = Imports der umgebenden Datei / des Pakets beibehalten
split-pkg-switch-file = Neue Datei im Editor aktivieren
split-pkg-save-disk = Neue Datei sofort auf Datenträger speichern
split-pkg-disk-path = Dateipfad: { $path }

view-textual = Textuell
view-textual-tip = Ansicht als kanonische SysML-v2-Textnotation rendern (Views::asTextualNotation)
view-flip-orientation-tip = Oben-Unten / Links-Rechts wechseln
view-save-layout-view-tip = Knotenpositionen, Größen, Ports und Leitungen als @DiagramLayout in dieser .sysml-View speichern
view-save-layout-root-tip = Neuen SysML-View-Block für diese Wurzel erstellen und @DiagramLayout in .sysml speichern
export-menu = Exportieren...
export-save-svg = SVG speichern...
export-save-png = PNG speichern...
export-save-puml = PlantUML (.puml) speichern...
export-save-mermaid = Mermaid (.mmd) speichern...
export-copy-svg = SVG kopieren
export-copy-puml = PlantUML kopieren
export-copy-mermaid = Mermaid kopieren
export-theme-label = Design:
export-theme-light = Hell
export-theme-dark = Dunkel
cjk-font-loading = CJK-Schriftart wird geladen...
cjk-font-unavailable = CJK-Schriftart nicht verfügbar (Noto Sans CJK installieren oder in fonts/ ablegen)
theme-appearance = Erscheinungsbild
theme-label = Design
theme-dark = Dunkel
theme-light = Hell
theme-toggle-tip = Zwischen Dunkel- und Hell-Design wechseln

rail-explorer = Modell-Explorer
rail-traceability = Rückverfolgbarkeit
rail-verification = Verifikation
rail-ai = KI-Assistent
rail-settings = Einstellungen

cmd-pal-trigger = Elemente, Ansichten & Befehle suchen…  (Strg+K)
cmd-pal-hint = Elemente, Ansichten oder Befehle suchen (oder `> part x : T` für Kurz-CLI)…
cmd-pal-empty = Keine passenden Elemente, Ansichten oder Befehle
cmd-pal-kind-action = Aktion
cmd-pal-kind-view = Ansicht
cmd-pal-kind-cli = Kurz-CLI
cmd-pal-act-toggle-theme = Dunkel- / Hell-Design umschalten
cmd-pal-act-toggle-focus = Fokus-Modus im Diagramm umschalten
cmd-pal-act-toggle-ports = Port-Beschriftungen umschalten
cmd-pal-act-toggle-explorer = Modell-Explorer ein-/ausblenden
cmd-pal-act-toggle-inspector = Inspektor-Panel ein-/ausblenden
cmd-pal-act-open-verification = Verifikations-Dashboard öffnen
cmd-pal-act-open-traceability = Rückverfolgbarkeits-Matrix öffnen
cmd-pal-act-open-ai = KI-Assistent öffnen
cmd-pal-act-open-settings = Einstellungen öffnen

hud-zoom-in-tip = Vergrößern
hud-zoom-out-tip = Verkleinern
hud-zoom-reset-tip = Zoom auf 100 % zurücksetzen
hud-fit-tip = Diagramm an Ansicht anpassen
hud-focus = Fokus
hud-focus-tip = Fokus-Modus: nicht verbundene Kanten bei Auswahl abblenden
hud-ports = Ports
hud-ports-tip = Port-Beschriftungen ein-/ausblenden (unter 45 % Zoom ausgeblendet)
hud-help-tip = Navigation & Tastenkürzel der Zeichenfläche
hud-help-title = Zeichenflächen-Kürzel
hud-help-pan = Hintergrund / mittlere Maustaste ziehen: Ansicht verschieben
hud-help-zoom = Mausrad: Zum Cursor zoomen
hud-help-move = Block ziehen: Block verschieben
hud-help-multiselect = Strg/Umschalt+Klick oder Rahmen ziehen: Mehrfachauswahl
hud-help-wire = Umschalt+Port -> Port ziehen: Verdrahten / verbinden
hud-help-palette = Strg+K: Befehls- & Symbolpalette öffnen
hud-banner-wiring = Verdrahtung ({ $kind }) von { $node }.{ $port }: Ziel-Port klicken (Esc zum Abbrechen)
hud-banner-rel = Beziehung { $rel }: Zielknoten klicken (Esc zum Abbrechen)
hud-banner-tool = Werkzeug: { $tool } (Zeichenfläche oder Container klicken, Esc zum Abbrechen)
hud-banner-selected = Ausgewählt: { $count } Knoten (ziehen zum Verschieben, Esc zum Leeren)
alm-sync = ALM-Sync
alm-sync-tip = Anforderungen & Constraints mit Codebeamer, OSLC oder ReqIF synchronisieren
alm-tab-connection = Verbindung & Tracker
alm-tab-preview = Vorschau & Konflikte
alm-provider = Anbieter:
alm-base-url = Server- / Katalog-URL:
alm-project-id = Projekt-ID:
alm-auth-mode = Authentifizierung:
alm-username = Benutzername:
alm-password = Passwort:
alm-token = Bearer-Token:
alm-remember-creds = Zugangsdaten lokal speichern
alm-test-connection = Verbindung testen & Tracker laden
alm-trackers-heading = Tracker-Zuordnungen
alm-add-tracker = + Tracker hinzufügen
alm-direction = Richtung:
alm-preview-diff = Diff-Vorschau
alm-apply-sync = Auswahl anwenden
alm-reqif-import = ReqIF importieren...
alm-reqif-export = ReqIF exportieren...
cmd-pal-act-open-alm = ALM / Codebeamer Sync öffnen
recent-workspaces = Zuletzt geöffnete Arbeitsbereiche
recent-workspaces-empty = (Keine letzten Arbeitsbereiche)
clear-recent-workspaces = Liste leeren
alm-discover-fields = Felder ermitteln
alm-oauth-sign-in = Über SSO anmelden
alm-auth-url = Auth-URL:
alm-token-url = Token-URL:
alm-client-id = Client-ID:
alm-scopes = Bereiche (Scopes):
about-heading = Über Syssur
about-version = Version:
about-commit = Commit:
about-build-date = Build-Datum:
about-runtime = Laufzeit:
about-copy-info = Versionsinfos kopieren
about-copied = Versionsinfos in die Zwischenablage kopiert
preset-automotive-aeb = Notbremsassistent AEB (ISO 26262 HARA)
tab-hara = HARA-Matrix
rail-hara = ISO 26262 HARA-Matrix
cmd-pal-act-open-hara = ISO 26262 HARA-Matrix öffnen
preset-connected-vehicle-tara = Vernetztes Fahrzeug (ISO 21434 TARA)
tab-tara = Cybersicherheit TARA
rail-tara = ISO 21434 TARA Cybersicherheit
cmd-pal-act-open-tara = ISO 21434 TARA Cybersicherheit öffnen
preset-vehicle-product-line = Fahrzeugproduktlinie (MBPLE)
tab-variability = Variabilitätsmatrix
rail-variability = MBPLE Variabilitätsmatrix
cmd-pal-act-open-variability = MBPLE Variabilitätsmatrix öffnen
trace-sub-matrix = Rückverfolgbarkeitsmatrix
trace-sub-suspect-links = Verdächtige Verknüpfungen
trace-action-init-baseline = Baseline initialisieren / aktualisieren
trace-action-ack-selected = Auswahl bestätigen
trace-sub-req-quality = Qualität & Glossar
trace-action-number-missing = Fehlende IDs nummerieren
trace-action-fix-duplicates = Doppelte IDs beheben
trace-action-formalize = Formalisieren
preset-autosar-vehicle-ecu = AUTOSAR Fahrzeug-Steuergerät (ARXML)
export-arxml = ARXML exportieren (.arxml)
preset-ev-thermal-cruise-sil = EV Thermomanagement & Tempomat SIL (FMI)
tab-simulation = Simulation
rail-simulation = Simulation (Ausführung & FMI SIL)
cmd-pal-act-open-simulation = Simulation öffnen (Ausführung & FMI SIL)
sim-sub-execution-mockup = Ausführung & UI-Mockup
sim-sub-fmi-rhai = Co-Simulation (FMI / Rhai SIL)
tab-trade-studies = Trade-Studien
rail-trade-studies = Trade-Studien, Monte-Carlo & Solver
cmd-pal-act-open-trade-studies = Trade-Studien & Monte-Carlo öffnen
trade-sub-what-if = Trade-Studie & What-If
trade-sub-monte-carlo = Monte-Carlo
trade-sub-solvers = Multiphysik-Solver & Sensoren

migrate-include-diagrams = Diagramme einschließen (views.sysml)
migrate-include-layouts = Diagrammlayouts beibehalten (@DiagramLayout)
migrate-pick-notation = + .notation (Papyrus)...

docgen-open = Dokument erzeugen (Word / PDF)...
docgen-open-tip = Konfigurierbare Word (.docx), Vektor-PDF, HTML oder Markdown Berichte generieren
docgen-export-docx = Word (.docx) exportieren
docgen-export-pdf = PDF (.pdf) exportieren
docgen-export-html = HTML (.html) exportieren
docgen-export-md = Markdown (.md) exportieren
docgen-pick-template = Firmen-Vorlage (.docx)...
docgen-pick-logo = Titel-Logo (.png)...
docgen-save-spec = .syssur-doc.json speichern
docgen-load-spec = .syssur-doc.json laden

governance-title = Governance & Zugriffskontrolle
governance-open-btn = Governance & Zugriff…
governance-role-label = Effektive Rolle:
governance-bearer-token = Bearer- / JWT-Token:
governance-read-only-badge = Schreibgeschützt (Black-Box):
governance-add-rule = + Regel hinzufügen
governance-save-policy = Richtlinie auf Server speichern
governance-audit-heading = Audit-Protokoll
