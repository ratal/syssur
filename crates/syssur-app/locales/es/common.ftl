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
