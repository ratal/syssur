# Chat do Assistente de IA e Configurações de Provedor (pt-BR)

ai-clear = Limpar
ai-undo = Desfazer IA
ai-undo-tip = Reverter todas as edições do modelo do último turno da IA
ai-settings-tip = Configurar provedor de IA, agente CLI ou LLM local em Configurações
ai-include-context = Incluir contexto
ai-prompt-hint = Peça ao Syssur AI para editar partes, portas, requisitos, estados... (Enter para enviar, Shift+Enter para nova linha)
ai-stop = Parar
ai-send = Enviar
ai-empty-heading = Peça ao Syssur AI para inspecionar, criar ou refatorar seu modelo SysML v2:
ai-starter-1 = Resuma a arquitetura deste modelo e liste quaisquer avisos ou erros.
ai-starter-2 = Adicione um novo subsistema Sensor part def com uma porta de saída e conecte-o ao sistema.
ai-starter-3 = Verifique todos os requisitos e explique quaisquer restrições não satisfeitas ou violadas.
ai-role-user = Você
ai-cli-debug-log = { $count ->
    [one] Log de Depuração CLI (1 linha)
   *[other] Log de Depuração CLI ({ $count } linhas)
}

ai-detected-heading = Agentes e Provedores Locais Detectados
ai-rescan = Reanalisar
ai-scanning-hint = Procurando agentes CLI instalados, Ollama/LM Studio e chaves de API no ambiente...
ai-no-backends-hint = Nenhum agente CLI local (claude, gemini, codex, opencode), Ollama/LM Studio ativo ou chave API detectado.
ai-detection-details = Detalhes da detecção
ai-active = Ativo
ai-use = Usar
ai-provider-config = Configuração do Provedor
ai-provider-label = Provedor:
ai-cli-auth-hint = Usa seu agente CLI local já autenticado (nenhuma chave API necessária).
ai-cli-binary-label = Binário CLI:
ai-model-override-label = Sobrescrever modelo:
ai-default-cli-config-hint = Padrão (da config CLI)
ai-extra-flags-label = Flags extras:
ai-extra-flags-hint = Flags CLI opcionais separadas por espaço
ai-base-url-label = URL Base:
ai-model-label = Modelo:
ai-api-key-label = Chave API:
ai-optional = Opcional
ai-show = Mostrar
ai-hide = Ocultar
ai-detected-env-var = Detectada { $var } do ambiente
ai-remember-api-key = Lembrar chave API
ai-max-steps-prefix = Passos máx.:
ai-no-key-local = Nenhuma chave API necessária para servidor local
ai-save-settings = Salvar Configurações de IA
ai-refresh = Atualizar
ai-refresh-tip = Consultar modelos disponíveis neste agente CLI ou API do provedor
ai-available-models = Modelos disponíveis:
ai-default-cli-config = Padrão (config CLI)
ai-choose-model = Escolher modelo
ai-context-length-label = Tamanho do contexto:
ai-context-length-auto = Auto (padrão do Ollama)
ai-context-length-tip = Janela de contexto (num_ctx) enviada ao Ollama. Defina como 0 / Auto para usar o padrão do servidor.
ai-allow-all-tools = Permitir que o agente execute qualquer ferramenta sem perguntar
ai-allow-all-tools-tip = Inclui comandos de shell com suas permissões de usuário, fora da cópia do espaço de trabalho. Quando desativado, o agente só pode editar arquivos.
