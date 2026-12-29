# Chat Assistente IA e Impostazioni provider (it)

ai-clear = Pulisci
ai-undo = Annulla IA
ai-undo-tip = Annulla tutte le modifiche al modello dell'ultimo turno IA
ai-settings-tip = Configura provider IA, agente CLI o LLM locale nelle Impostazioni
ai-include-context = Includi contesto
ai-prompt-hint = Chiedi a Syssur AI di modificare parti, porte, requisiti, stati... (Invio per inviare, Maiusc+Invio per nuova riga)
ai-stop = Ferma
ai-send = Invia
ai-empty-heading = Chiedi a Syssur AI di ispezionare, creare o rifattorizzare il modello SysML v2:
ai-starter-1 = Riassumi l'architettura di questo modello ed elenca eventuali avvisi o errori.
ai-starter-2 = Aggiungi un nuovo sottosistema Sensor part def con una porta di uscita e collegalo al sistema.
ai-starter-3 = Controlla tutti i requisiti e spiega eventuali vincoli non soddisfatti o violati.
ai-role-user = Tu
ai-cli-debug-log = { $count ->
    [one] Log di debug CLI (1 riga)
   *[other] Log di debug CLI ({ $count } righe)
}

ai-detected-heading = Agenti CLI e provider locali rilevati
ai-rescan = Rianalizza
ai-scanning-hint = Ricerca di agenti CLI installati, Ollama/LM Studio e chiavi API d'ambiente...
ai-no-backends-hint = Nessun agente CLI locale (claude, gemini, codex, opencode), Ollama/LM Studio attivo o chiave API rilevata.
ai-detection-details = Dettagli del rilevamento
ai-active = Attivo
ai-use = Usa
ai-provider-config = Configurazione provider
ai-provider-label = Provider:
ai-cli-auth-hint = Usa il tuo agente CLI locale già autenticato (nessuna chiave API richiesta).
ai-cli-binary-label = Eseguibile CLI:
ai-model-override-label = Override modello:
ai-default-cli-config-hint = Predefinito (da configurazione CLI)
ai-extra-flags-label = Opzioni extra:
ai-extra-flags-hint = Opzioni CLI opzionali separate da spazi
ai-base-url-label = URL di base:
ai-model-label = Modello:
ai-api-key-label = Chiave API:
ai-optional = Opzionale
ai-show = Mostra
ai-hide = Nascondi
ai-detected-env-var = Rilevata { $var } dall'ambiente
ai-remember-api-key = Ricorda chiave API
ai-max-steps-prefix = Passi max:
ai-no-key-local = Nessuna chiave API richiesta per il server locale
ai-save-settings = Salva impostazioni IA
ai-refresh = Aggiorna
ai-refresh-tip = Richiedi i modelli disponibili da questo agente CLI o dall'API del provider
ai-available-models = Modelli disponibili:
ai-default-cli-config = Predefinito (config CLI)
ai-choose-model = Scegli modello
ai-context-length-label = Lunghezza del contesto:
ai-context-length-auto = Auto (predefinito Ollama)
ai-context-length-tip = Finestra di contesto (num_ctx) inviata a Ollama. Imposta 0 / Auto per usare il valore predefinito del server.
ai-allow-all-tools = Consenti all’agente di eseguire qualsiasi strumento senza chiedere
ai-allow-all-tools-tip = Include comandi shell con i tuoi permessi utente, anche fuori dalla copia dell’area di lavoro. Se disattivato, l’agente può solo modificare file.
