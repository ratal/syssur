# Menus généraux, barre d'outils, vues, paramètres, dialogues et messages d'état (fr)

project = Projet
rover-system = Système Rover
doorbell-system = Sonnette (Tutoriel)
new-blank-project = Nouveau projet vide
toggle-explorer = Explorateur
toggle-inspector = Inspecteur
toggle-ai = Assistant IA
sync-and-git = Synchro & Git

general = Général
interconnection = Interconnexion
action-flow = Flux d'actions
state-transition = États
sequence = Séquence
geometry = Géométrie
grid = Grille
browser = Arborescence

interchange = Échange (.kpar / JSON / XMI)
auto-layout = Disposition auto
save-layout = Enregistrer la disposition
reset-wire-routing = Réinitialiser le routage
orientation-tb = HB
orientation-lr = GD
palette = Palette
wire = Liaison :
fit = Ajuster
format = Formater

connect = Connecter
disconnect = Déconnecter
commit-git-snapshot = Valider instantané Git
settings = Paramètres
online = En ligne
syncing = Synchro...
offline = Hors ligne
undo = Annuler
redo = Rétablir
cmd = Cmd :
diagnostics = Diagnostics
history = Historique

tab-explorer = Explorateur
tab-diagram = Diagramme SysML v2
tab-details = Détails
tab-code-editor = Code .sysml
tab-ai = IA
tab-traceability = Traçabilité
tab-verification = Vérification

display-and-hidpi = Affichage & HiDPI
auto-hidpi = Ajustement HiDPI auto
detected-dpi = Échelle DPI système
ui-scale = Zoom interface
base-font-size = Taille de police (pt)
language = Langue
language-auto = Langue du système
reset-defaults = Réinitialiser
close = Fermer

rename-title = Renommer l'élément
apply = Appliquer
cancel = Annuler

status-imported-files = { $count ->
    [one] { $count } fichier modèle importé
   *[other] { $count } fichiers modèle importés
}
status-saved-files = { $count ->
    [one] { $count } fichier enregistré vers { $target }
   *[other] { $count } fichiers enregistrés vers { $target }
}


save-to-target-tip = Enregistrer vers { $target } (Ctrl+S)
save-model-tip = Enregistrer le modèle... (Ctrl+S)
sync-display-name = Nom affiché :
sync-your-name-hint = Votre nom
sync-ws-url = URL WebSocket du serveur :
sync-git-requested = Validation de l'instantané Git demandée...
sync-peer-file = Fichier
sync-peer-view = Vue
sync-peer-selected = Sélection
status-ready = Prêt

split-pkg-subtitle = Package : { $pkg } (depuis { $file })
split-pkg-new-file = Nouveau fichier d'espace de travail (.sysml) :
split-pkg-browse = Parcourir...
split-pkg-add-import = Ajouter `private import { $pkg }::*;` dans le package parent
split-pkg-preserve-imports = Conserver les imports du fichier / package englobant
split-pkg-switch-file = Ouvrir le nouveau fichier dans l'éditeur
split-pkg-save-disk = Enregistrer immédiatement sur le disque
split-pkg-disk-path = Chemin disque : { $path }

view-textual = Textuel
view-textual-tip = Afficher la vue en notation textuelle canonique SysML v2 (Views::asTextualNotation)
view-flip-orientation-tip = Basculer HB / GD
view-save-layout-view-tip = Enregistrer positions, tailles, ports et routage sous @DiagramLayout dans cette vue .sysml
view-save-layout-root-tip = Créer un nouveau bloc view SysML exposant cette racine et enregistrer @DiagramLayout dans .sysml
export-menu = Exporter...
export-save-svg = Enregistrer SVG...
export-save-png = Enregistrer PNG...
export-save-puml = Enregistrer PlantUML (.puml)...
export-save-mermaid = Enregistrer Mermaid (.mmd)...
export-copy-svg = Copier SVG
export-copy-puml = Copier PlantUML
export-copy-mermaid = Copier Mermaid
export-theme-label = Thème :
export-theme-light = Clair
export-theme-dark = Sombre
cjk-font-loading = Chargement de la police CJK...
cjk-font-unavailable = Police CJK indisponible (installez Noto Sans CJK ou placez-la dans fonts/)
theme-appearance = Apparence
theme-label = Thème
theme-dark = Sombre
theme-light = Clair
theme-toggle-tip = Basculer thème Sombre / Clair

rail-explorer = Explorateur du modèle
rail-traceability = Traçabilité
rail-verification = Vérification
rail-ai = Assistant IA
rail-settings = Paramètres

cmd-pal-trigger = Rechercher éléments, vues & commandes…  (Ctrl+K)
cmd-pal-hint = Tapez pour chercher éléments, vues ou actions (ou `> part x : T` pour CLI)…
cmd-pal-empty = Aucun élément, vue ou commande correspondant
cmd-pal-kind-action = Action
cmd-pal-kind-view = Vue
cmd-pal-kind-cli = CLI rapide
cmd-pal-act-toggle-theme = Basculer thème Sombre / Clair
cmd-pal-act-toggle-focus = Basculer le mode Focus sur le diagramme
cmd-pal-act-toggle-ports = Afficher / masquer les noms de ports
cmd-pal-act-toggle-explorer = Afficher / masquer l'Explorateur
cmd-pal-act-toggle-inspector = Afficher / masquer l'Inspecteur
cmd-pal-act-open-verification = Ouvrir le tableau de Vérification
cmd-pal-act-open-traceability = Ouvrir la matrice de Traçabilité
cmd-pal-act-open-ai = Ouvrir l'Assistant IA
cmd-pal-act-open-settings = Ouvrir les Paramètres

hud-zoom-in-tip = Zoomer
hud-zoom-out-tip = Dézoomer
hud-zoom-reset-tip = Réinitialiser le zoom à 100 %
hud-fit-tip = Ajuster le diagramme à la vue
hud-focus = Focus
hud-focus-tip = Mode Focus : atténuer les liens non connectés à la sélection
hud-ports = Ports
hud-ports-tip = Afficher / masquer les libellés de ports (masqués sous 45 %)
hud-help-tip = Navigation et raccourcis du diagramme
hud-help-title = Raccourcis du canevas
hud-help-pan = Glisser le fond / Bouton central : Déplacer la vue
hud-help-zoom = Molette : Zoomer vers le curseur
hud-help-move = Glisser un bloc : Déplacer le bloc
hud-help-multiselect = Ctrl/Maj+Clic ou Glisser le fond : Multi-sélection
hud-help-wire = Maj+Glisser port -> port : Câbler / connecter
hud-help-palette = Ctrl+K : Ouvrir la palette de commandes et symboles
hud-banner-wiring = Câblage ({ $kind }) depuis { $node }.{ $port } : cliquez sur le port cible (Échap pour annuler)
hud-banner-rel = Relation { $rel } : cliquez sur le nœud cible (Échap pour annuler)
hud-banner-tool = Outil : { $tool } (cliquez sur le canevas ou conteneur, Échap pour annuler)
hud-banner-selected = Sélection : { $count } nœuds (glisser pour déplacer, Échap pour effacer)
alm-sync = Synchro ALM
alm-sync-tip = Synchroniser exigences et contraintes avec Codebeamer, OSLC ou ReqIF
alm-tab-connection = Connexion & Trackers
alm-tab-preview = Aperçu & Conflits
alm-provider = Fournisseur :
alm-base-url = URL serveur / catalogue :
alm-project-id = ID projet :
alm-auth-mode = Authentification :
alm-username = Utilisateur :
alm-password = Mot de passe :
alm-token = Jeton Bearer :
alm-remember-creds = Mémoriser les identifiants localement
alm-test-connection = Tester & Charger les trackers
alm-trackers-heading = Mappage des trackers
alm-add-tracker = + Ajouter tracker
alm-direction = Direction :
alm-preview-diff = Prévisualiser diff
alm-apply-sync = Appliquer sélection
alm-reqif-import = Importer ReqIF...
alm-reqif-export = Exporter ReqIF...
cmd-pal-act-open-alm = Ouvrir Synchro ALM / Codebeamer
recent-workspaces = Espaces récents
recent-workspaces-empty = (Aucun espace récent)
clear-recent-workspaces = Effacer les espaces récents
alm-discover-fields = Découvrir les champs
alm-oauth-sign-in = Connexion via SSO
alm-auth-url = URL d'auth :
alm-token-url = URL du jeton :
alm-client-id = ID client :
alm-scopes = Portées :
about-heading = À propos de Syssur
about-version = Version :
about-commit = Commit :
about-build-date = Date de compilation :
about-runtime = Environnement :
about-copy-info = Copier les infos de version
about-copied = Informations de version copiées dans le presse-papiers
preset-automotive-aeb = Freinage d'urgence AEB (ISO 26262 HARA)
tab-hara = Matrice HARA
rail-hara = Matrice HARA ISO 26262
cmd-pal-act-open-hara = Ouvrir la matrice HARA ISO 26262
preset-connected-vehicle-tara = Véhicule connecté (ISO 21434 TARA)
tab-tara = Cybersécurité TARA
rail-tara = Cybersécurité TARA ISO 21434
cmd-pal-act-open-tara = Ouvrir la cybersécurité TARA ISO 21434
preset-vehicle-product-line = Gamme Véhicule (MBPLE)
tab-variability = Matrice de Variabilité
rail-variability = Matrice de Variabilité MBPLE
cmd-pal-act-open-variability = Ouvrir la matrice de variabilité MBPLE
trace-sub-matrix = Matrice de traçabilité
trace-sub-suspect-links = Liens suspects
trace-action-init-baseline = Initialiser / Actualiser la baseline
trace-action-ack-selected = Acquitter la sélection
trace-sub-req-quality = Qualité & Glossaire
trace-action-number-missing = Numéroter les manquants
trace-action-fix-duplicates = Résoudre les doublons
trace-action-formalize = Formaliser
preset-autosar-vehicle-ecu = Calculateur véhicule AUTOSAR (ARXML)
export-arxml = Exporter ARXML (.arxml)
preset-ev-thermal-cruise-sil = EV Thermique & Régulateur SIL (FMI / Compromis)
tab-simulation = Simulation
rail-simulation = Simulation (Exécution & FMI SIL)
cmd-pal-act-open-simulation = Ouvrir Simulation (Exécution & FMI SIL)
sim-sub-execution-mockup = Exécution & UI Mock-up
sim-sub-fmi-rhai = Co-Simulation (FMI / Rhai SIL)
tab-trade-studies = Études de compromis
rail-trade-studies = Compromis, Monte-Carlo & Solveurs
cmd-pal-act-open-trade-studies = Ouvrir Études de compromis & Monte-Carlo
trade-sub-what-if = Trade Study & What-If
trade-sub-monte-carlo = Monte-Carlo
trade-sub-solvers = Solveurs multiphysiques & Capteurs

migrate-include-diagrams = Inclure les diagrammes (views.sysml)
migrate-include-layouts = Conserver la mise en page (@DiagramLayout)
migrate-pick-notation = + .notation (Papyrus)...

docgen-open = Générer un document (Word / PDF)...
docgen-open-tip = Générer des livrables Word (.docx), PDF vectoriel, HTML ou Markdown paramétrables
docgen-export-docx = Exporter Word (.docx)
docgen-export-pdf = Exporter PDF (.pdf)
docgen-export-html = Exporter HTML (.html)
docgen-export-md = Exporter Markdown (.md)
docgen-pick-template = Gabarit Word (.docx)...
docgen-pick-logo = Logo couverture (.png)...
docgen-save-spec = Enregistrer .syssur-doc.json
docgen-load-spec = Charger .syssur-doc.json

governance-title = Gouvernance et contrôle d'accès
governance-open-btn = Gouvernance et accès…
governance-role-label = Rôle effectif :
governance-bearer-token = Jeton Bearer / JWT :
governance-read-only-badge = Lecture seule (Black-Box) :
governance-add-rule = + Ajouter une règle
governance-save-policy = Enregistrer la politique sur le serveur
governance-audit-heading = Journal d'audit
