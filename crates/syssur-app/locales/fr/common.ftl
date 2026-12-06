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
