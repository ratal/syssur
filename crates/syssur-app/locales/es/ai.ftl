# Chat del Asistente IA y Configuración de proveedores (es)

ai-clear = Limpiar
ai-undo = Deshacer IA
ai-undo-tip = Revertir todos los cambios del modelo del último turno de IA
ai-settings-tip = Configurar proveedor de IA, agente CLI o LLM local en Ajustes
ai-include-context = Incluir contexto
ai-prompt-hint = Pide a Syssur AI editar partes, puertos, requisitos, estados... (Intro para enviar, Mayús+Intro para nueva línea)
ai-stop = Detener
ai-send = Enviar
ai-empty-heading = Pide a Syssur AI inspeccionar, crear o refactorizar tu modelo SysML v2:
ai-starter-1 = Resume la arquitectura de este modelo y lista las advertencias o errores.
ai-starter-2 = Añade un nuevo subsistema Sensor part def con un puerto de salida y conéctalo al sistema.
ai-starter-3 = Revisa todos los requisitos y explica cualquier restricción no satisfecha o violada.
ai-role-user = Tú
ai-cli-debug-log = { $count ->
    [one] Registro de depuración CLI (1 línea)
   *[other] Registro de depuración CLI ({ $count } líneas)
}

ai-detected-heading = Agentes y proveedores locales detectados
ai-rescan = Reanalizar
ai-scanning-hint = Buscando agentes CLI instalados, Ollama/LM Studio y claves API de entorno...
ai-no-backends-hint = No se detectó ningún agente CLI local (claude, gemini, codex, opencode), Ollama/LM Studio activo o clave API.
ai-detection-details = Detalles de detección
ai-active = Activo
ai-use = Usar
ai-provider-config = Configuración del proveedor
ai-provider-label = Proveedor:
ai-cli-auth-hint = Usa tu agente CLI local ya autenticado (no requiere clave API).
ai-cli-binary-label = Binario CLI:
ai-model-override-label = Anular modelo:
ai-default-cli-config-hint = Predeterminado (según config CLI)
ai-extra-flags-label = Banderas extra:
ai-extra-flags-hint = Banderas CLI opcionales separadas por espacios
ai-base-url-label = URL base:
ai-model-label = Modelo:
ai-api-key-label = Clave API:
ai-optional = Opcional
ai-show = Mostrar
ai-hide = Ocultar
ai-detected-env-var = Detectada { $var } en el entorno
ai-remember-api-key = Recordar clave API
ai-max-steps-prefix = Pasos máx.:
ai-no-key-local = No se requiere clave API para servidor local
ai-save-settings = Guardar ajustes de IA
ai-refresh = Actualizar
ai-refresh-tip = Consultar modelos disponibles de este agente CLI o API del proveedor
ai-available-models = Modelos disponibles:
ai-default-cli-config = Predeterminado (config CLI)
ai-choose-model = Elegir modelo
ai-context-length-label = Longitud de contexto:
ai-context-length-auto = Auto (predeterminado de Ollama)
ai-context-length-tip = Ventana de contexto (num_ctx) enviada a Ollama. Establezca 0 / Auto para usar el valor predeterminado del servidor.
ai-allow-all-tools = Permitir que el agente ejecute cualquier herramienta sin preguntar
ai-allow-all-tools-tip = Incluye comandos de shell con sus permisos de usuario, fuera de la copia del espacio de trabajo. Si está desactivado, el agente solo puede editar archivos.
