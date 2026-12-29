# KI-Assistent-Chat & Anbieter-Einstellungen (de)

ai-clear = Leeren
ai-undo = KI rückgängig
ai-undo-tip = Alle Modelländerungen des letzten KI-Schritts rückgängig machen
ai-settings-tip = KI-Anbieter, CLI-Agent oder lokales LLM in Einstellungen konfigurieren
ai-include-context = Kontext einbeziehen
ai-prompt-hint = Syssur AI bitten, Parts, Ports, Anforderungen oder Zustände zu bearbeiten... (Eingabe zum Senden, Umschalt+Eingabe für Zeilenumbruch)
ai-stop = Stopp
ai-send = Senden
ai-empty-heading = Bitten Sie Syssur AI, Ihr SysML-v2-Modell zu prüfen, zu erweitern oder umzustrukturieren:
ai-starter-1 = Fasse diese Modellarchitektur zusammen und liste Warnungen oder Fehler auf.
ai-starter-2 = Füge eine neue Sensor-Subsystem part def mit Ausgangs-Port hinzu und verbinde sie im System.
ai-starter-3 = Prüfe alle Anforderungen und erkläre unerfüllte oder verletzte Constraints.
ai-role-user = Sie
ai-cli-debug-log = { $count ->
    [one] CLI-Debug-Protokoll (1 Zeile)
   *[other] CLI-Debug-Protokoll ({ $count } Zeilen)
}

ai-detected-heading = Erkannte lokale Agenten & Anbieter
ai-rescan = Neu scannen
ai-scanning-hint = Suche nach installierten CLI-Agenten, Ollama/LM Studio und API-Schlüsseln...
ai-no-backends-hint = Kein lokaler CLI-Agent (claude, gemini, codex, opencode), laufendes Ollama/LM Studio oder API-Schlüssel erkannt.
ai-detection-details = Erkennungsdetails
ai-active = Aktiv
ai-use = Verwenden
ai-provider-config = Anbieterkonfiguration
ai-provider-label = Anbieter:
ai-cli-auth-hint = Nutzt Ihren bereits authentifizierten lokalen CLI-Agenten (kein API-Schlüssel nötig).
ai-cli-binary-label = CLI-Programm:
ai-model-override-label = Modell überschreiben:
ai-default-cli-config-hint = Standard (aus CLI-Konfiguration)
ai-extra-flags-label = Zusatz-Flags:
ai-extra-flags-hint = Optionale leerzeichengetrennte CLI-Flags
ai-base-url-label = Basis-URL:
ai-model-label = Modell:
ai-api-key-label = API-Schlüssel:
ai-optional = Optional
ai-show = Anzeigen
ai-hide = Verbergen
ai-detected-env-var = { $var } aus Umgebung erkannt
ai-remember-api-key = API-Schlüssel merken
ai-max-steps-prefix = Max. Schritte:
ai-no-key-local = Für lokalen Server kein API-Schlüssel erforderlich
ai-save-settings = KI-Einstellungen speichern
ai-refresh = Aktualisieren
ai-refresh-tip = Verfügbare Modelle von diesem CLI-Agenten oder API-Anbieter abfragen
ai-available-models = Verfügbare Modelle:
ai-default-cli-config = Standard (aus CLI-Konfig)
ai-choose-model = Modell wählen
ai-context-length-label = Kontextlänge:
ai-context-length-auto = Auto (Ollama-Standard)
ai-context-length-tip = An Ollama gesendetes Kontextfenster (num_ctx). Auf 0 / Auto setzen, um den Server-Standard zu verwenden.
ai-allow-all-tools = Agent darf jedes Werkzeug ohne Rückfrage ausführen
ai-allow-all-tools-tip = Umfasst Shell-Befehle mit Ihren Benutzerrechten, auch außerhalb der Arbeitsbereichskopie. Wenn deaktiviert, kann der Agent nur Dateien bearbeiten.
