# Menús generales, barra de herramientas, vistas, ajustes y mensajes de estado (es)

project = Proyecto
rover-system = Sistema Rover
doorbell-system = Timbre (Tutorial)
new-blank-project = Nuevo proyecto vacío
toggle-explorer = Explorador
toggle-inspector = Inspector
toggle-ai = Asistente IA
sync-and-git = Sync y Git

general = General
interconnection = Interconexión
action-flow = Flujo de acciones
state-transition = Estado
sequence = Secuencia
geometry = Geometría
grid = Cuadrícula
browser = Árbol

interchange = Intercambio (.kpar / JSON / XMI)
auto-layout = Diseño automático
save-layout = Guardar diseño
reset-wire-routing = Restablecer enrutamiento
orientation-tb = A-B
orientation-lr = I-D
palette = Paleta
wire = Enlace:
fit = Ajustar
format = Formatear

connect = Conectar
disconnect = Desconectar
commit-git-snapshot = Confirmar instantánea Git
settings = Configuración
online = En línea
syncing = Sincronizando
offline = Sin conexión
undo = Deshacer
redo = Rehacer
cmd = Cmd:
diagnostics = Diagnósticos
history = Historial

tab-explorer = Explorador del modelo
tab-diagram = Diagrama SysML v2
tab-details = Detalles
tab-code-editor = Código .sysml
tab-ai = IA
tab-traceability = Trazabilidad
tab-verification = Verificación

display-and-hidpi = Pantalla y escala HiDPI
auto-hidpi = Ajuste HiDPI automático
detected-dpi = Escala DPI nativa del sistema
ui-scale = Escala de interfaz
base-font-size = Tamaño de fuente base (pt)
language = Idioma
language-auto = Idioma del sistema
reset-defaults = Restablecer valores
close = Cerrar

rename-title = Renombrar elemento
apply = Aplicar
cancel = Cancelar

status-imported-files = { $count ->
    [one] Se importó 1 archivo de modelo
   *[other] Se importaron { $count } archivos de modelo
}
status-saved-files = { $count ->
    [one] Se guardó 1 archivo en { $target }
   *[other] Se guardaron { $count } archivos en { $target }
}


save-to-target-tip = Guardar en { $target } (Ctrl+S)
save-model-tip = Guardar modelo... (Ctrl+S)
sync-display-name = Nombre visible:
sync-your-name-hint = Tu nombre
sync-ws-url = URL WebSocket del servidor:
sync-git-requested = Commit de instantánea Git solicitado...
sync-peer-file = Archivo
sync-peer-view = Vista
sync-peer-selected = Seleccionado
status-ready = Listo

split-pkg-subtitle = Paquete: { $pkg } (de { $file })
split-pkg-new-file = Nuevo archivo del espacio de trabajo (.sysml):
split-pkg-browse = Examinar...
split-pkg-add-import = Añadir `private import { $pkg }::*;` en el paquete padre
split-pkg-preserve-imports = Conservar los imports del archivo o paquete contenedor
split-pkg-switch-file = Cambiar el archivo activo del editor al nuevo archivo
split-pkg-save-disk = Guardar el nuevo archivo en disco inmediatamente
split-pkg-disk-path = Ruta en disco: { $path }

view-textual = Textual
view-textual-tip = Mostrar la vista en notación textual canónica SysML v2 (Views::asTextualNotation)
view-flip-orientation-tip = Alternar AS / ID
view-save-layout-view-tip = Guardar posiciones, tamaños, puertos y trazado como @DiagramLayout dentro de esta vista .sysml
view-save-layout-root-tip = Crear un nuevo bloque view SysML exponiendo esta raíz y guardar @DiagramLayout en .sysml
export-menu = Exportar...
export-save-svg = Guardar SVG...
export-save-png = Guardar PNG...
export-save-puml = Guardar PlantUML (.puml)...
export-save-mermaid = Guardar Mermaid (.mmd)...
export-copy-svg = Copiar SVG
export-copy-puml = Copiar PlantUML
export-copy-mermaid = Copiar Mermaid
export-theme-label = Tema:
export-theme-light = Claro
export-theme-dark = Oscuro
cjk-font-loading = Cargando fuente CJK...
cjk-font-unavailable = Fuente CJK no disponible (instala Noto Sans CJK o agrégala en fonts/)
theme-appearance = Apariencia
theme-label = Tema
theme-dark = Oscuro
theme-light = Claro
theme-toggle-tip = Cambiar entre tema Oscuro y Claro

rail-explorer = Explorador del modelo
rail-traceability = Trazabilidad
rail-verification = Verificación
rail-ai = Asistente IA
rail-settings = Ajustes

cmd-pal-trigger = Buscar elementos, vistas y comandos…  (Ctrl+K)
cmd-pal-hint = Escribe para buscar elementos, vistas o acciones (o `> part x : T` para CLI)…
cmd-pal-empty = No hay elementos, vistas o comandos coincidentes
cmd-pal-kind-action = Acción
cmd-pal-kind-view = Vista
cmd-pal-kind-cli = CLI rápido
cmd-pal-act-toggle-theme = Alternar tema Oscuro / Claro
cmd-pal-act-toggle-focus = Alternar modo Enfoque en el diagrama
cmd-pal-act-toggle-ports = Mostrar / ocultar etiquetas de puertos
cmd-pal-act-toggle-explorer = Mostrar / ocultar Explorador
cmd-pal-act-toggle-inspector = Mostrar / ocultar Inspector
cmd-pal-act-open-verification = Abrir panel de Verificación
cmd-pal-act-open-traceability = Abrir matriz de Trazabilidad
cmd-pal-act-open-ai = Abrir Asistente IA
cmd-pal-act-open-settings = Abrir Ajustes

hud-zoom-in-tip = Acercar
hud-zoom-out-tip = Alejar
hud-zoom-reset-tip = Restablecer zoom al 100 %
hud-fit-tip = Ajustar diagrama al área visible
hud-focus = Enfoque
hud-focus-tip = Modo Enfoque: atenuar conexiones no vinculadas al elemento seleccionado
hud-ports = Puertos
hud-ports-tip = Mostrar u ocultar nombres de puertos (ocultos bajo 45 %)
hud-help-tip = Navegación y atajos del lienzo
hud-help-title = Atajos del lienzo
hud-help-pan = Arrastrar fondo / botón central: Desplazar vista
hud-help-zoom = Rueda del ratón: Zoom hacia el cursor
hud-help-move = Arrastrar bloque: Mover bloque
hud-help-multiselect = Ctrl/Mayús+Clic o Arrastrar fondo: Selección múltiple
hud-help-wire = Mayús+Arrastrar puerto -> puerto: Conectar
hud-help-palette = Ctrl+K: Abrir paleta de comandos y símbolos
hud-banner-wiring = Cableado ({ $kind }) desde { $node }.{ $port }: clic en puerto destino (Esc para cancelar)
hud-banner-rel = Relación { $rel }: clic en nodo destino (Esc para cancelar)
hud-banner-tool = Herramienta: { $tool } (clic en lienzo o contenedor, Esc para cancelar)
hud-banner-selected = Seleccionados: { $count } nodos (arrastrar para mover, Esc para limpiar)
alm-sync = Sincronizar ALM
alm-sync-tip = Sincronizar requisitos y restricciones con Codebeamer, OSLC o ReqIF
alm-tab-connection = Conexión y Trackers
alm-tab-preview = Vista previa y Conflictos
alm-provider = Proveedor:
alm-base-url = URL de servidor / catálogo:
alm-project-id = ID de proyecto:
alm-auth-mode = Autenticación:
alm-username = Usuario:
alm-password = Contraseña:
alm-token = Token Bearer:
alm-remember-creds = Recordar credenciales localmente
alm-test-connection = Probar conexión y cargar trackers
alm-trackers-heading = Mapeo de Trackers
alm-add-tracker = + Añadir Tracker
alm-direction = Dirección:
alm-preview-diff = Previsualizar diff
alm-apply-sync = Aplicar selección
alm-reqif-import = Importar ReqIF...
alm-reqif-export = Exportar ReqIF...
cmd-pal-act-open-alm = Abrir Sincronización ALM / Codebeamer
recent-workspaces = Espacios recientes
recent-workspaces-empty = (Sin espacios recientes)
clear-recent-workspaces = Limpiar recientes
alm-discover-fields = Descubrir campos
alm-oauth-sign-in = Iniciar sesión vía SSO
alm-auth-url = URL de auth:
alm-token-url = URL de token:
alm-client-id = ID de cliente:
alm-scopes = Ámbitos:
about-heading = Acerca de Syssur
about-version = Versión:
about-commit = Commit:
about-build-date = Fecha de compilación:
about-runtime = Entorno:
about-copy-info = Copiar información de versión
about-copied = Información de versión copiada al portapapeles
preset-automotive-aeb = Frenado de emergencia AEB (ISO 26262 HARA)
tab-hara = Matriz HARA
rail-hara = Matriz HARA ISO 26262
cmd-pal-act-open-hara = Abrir matriz HARA ISO 26262
preset-connected-vehicle-tara = Vehículo conectado (ISO 21434 TARA)
tab-tara = Ciberseguridad TARA
rail-tara = Ciberseguridad TARA ISO 21434
cmd-pal-act-open-tara = Abrir ciberseguridad TARA ISO 21434
preset-vehicle-product-line = Línea de Producto Vehículo (MBPLE)
tab-variability = Matriz de Variabilidad
rail-variability = Matriz de Variabilidad MBPLE
cmd-pal-act-open-variability = Abrir matriz de variabilidad MBPLE
trace-sub-matrix = Matriz de trazabilidad
trace-sub-suspect-links = Enlaces sospechosos
trace-action-init-baseline = Inicializar / Actualizar baseline
trace-action-ack-selected = Reconocer selección
trace-sub-req-quality = Calidad y Glosario
trace-action-number-missing = Numerar IDs faltantes
trace-action-fix-duplicates = Resolver IDs duplicados
trace-action-formalize = Formalizar
preset-autosar-vehicle-ecu = ECU vehicular AUTOSAR (ARXML)
export-arxml = Exportar ARXML (.arxml)
preset-ev-thermal-cruise-sil = EV Térmico y Crucero SIL (FMI / Trade Study)
tab-simulation = Simulación
rail-simulation = Simulación (Ejecución y FMI SIL)
cmd-pal-act-open-simulation = Abrir Simulación (Ejecución y FMI SIL)
sim-sub-execution-mockup = Ejecución y UI Mock-up
sim-sub-fmi-rhai = Co-Simulación (FMI / Rhai SIL)
tab-trade-studies = Estudios de compromiso
rail-trade-studies = Compromisos, Monte-Carlo y Solvers
cmd-pal-act-open-trade-studies = Abrir Estudios de compromiso y Monte-Carlo
trade-sub-what-if = Trade Study y What-If
trade-sub-monte-carlo = Monte-Carlo
trade-sub-solvers = Solvers multifísicos y Sensores

migrate-include-diagrams = Incluir diagramas (views.sysml)
migrate-include-layouts = Conservar disposición de diagramas (@DiagramLayout)
migrate-pick-notation = + .notation (Papyrus)...

docgen-open = Generar documento (Word / PDF)...
docgen-open-tip = Generar informes configurables en Word (.docx), PDF vectorial, HTML o Markdown
docgen-export-docx = Exportar Word (.docx)
docgen-export-pdf = Exportar PDF (.pdf)
docgen-export-html = Exportar HTML (.html)
docgen-export-md = Exportar Markdown (.md)
docgen-pick-template = Plantilla Word (.docx)...
docgen-pick-logo = Logo portada (.png)...
docgen-save-spec = Guardar .syssur-doc.json
docgen-load-spec = Cargar .syssur-doc.json

governance-title = Gobernanza y control de acceso
governance-open-btn = Gobernanza y acceso…
governance-role-label = Rol efectivo:
governance-bearer-token = Token Bearer / JWT:
governance-read-only-badge = Solo lectura (Black-Box):
governance-add-rule = + Añadir regla
governance-save-policy = Guardar política en el servidor
governance-audit-heading = Registro de auditoría
