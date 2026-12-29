# Chat Assistant IA & Paramètres des fournisseurs (fr)

ai-clear = Effacer
ai-undo = Annuler IA
ai-undo-tip = Annuler toutes les modifications du modèle du dernier tour IA
ai-settings-tip = Configurer le fournisseur IA, l'agent CLI ou le LLM local dans Paramètres
ai-include-context = Inclure le contexte
ai-prompt-hint = Demandez à Syssur AI de modifier des parts, ports, exigences, états... (Entrée pour envoyer, Maj+Entrée pour nouvelle ligne)
ai-stop = Arrêter
ai-send = Envoyer
ai-empty-heading = Demandez à Syssur AI d'inspecter, créer ou refactoriser votre modèle SysML v2 :
ai-starter-1 = Résume cette architecture modèle et liste les avertissements ou erreurs.
ai-starter-2 = Ajoute un nouveau sous-système Sensor part def avec un port de sortie et connecte-le dans le système.
ai-starter-3 = Vérifie toutes les exigences et explique les contraintes non satisfaites ou violées.
ai-role-user = Vous
ai-cli-debug-log = { $count ->
    [one] Journal de débogage CLI (1 ligne)
   *[other] Journal de débogage CLI ({ $count } lignes)
}

ai-detected-heading = Agents CLI et fournisseurs locaux détectés
ai-rescan = Analyser à nouveau
ai-scanning-hint = Recherche des agents CLI installés, Ollama/LM Studio et variables API...
ai-no-backends-hint = Aucun agent CLI local (claude, gemini, codex, opencode), serveur Ollama/LM Studio actif ou clé API détecté.
ai-detection-details = Détails de la détection
ai-active = Actif
ai-use = Utiliser
ai-provider-config = Configuration du fournisseur
ai-provider-label = Fournisseur :
ai-cli-auth-hint = Utilise votre agent CLI local déjà authentifié (aucune clé API requise).
ai-cli-binary-label = Binaire CLI :
ai-model-override-label = Forcer le modèle :
ai-default-cli-config-hint = Par défaut (depuis la config CLI)
ai-extra-flags-label = Options suppl. :
ai-extra-flags-hint = Drapeaux CLI optionnels séparés par des espaces
ai-base-url-label = URL de base :
ai-model-label = Modèle :
ai-api-key-label = Clé API :
ai-optional = Optionnel
ai-show = Afficher
ai-hide = Masquer
ai-detected-env-var = { $var } détectée dans l'environnement
ai-remember-api-key = Mémoriser la clé API
ai-max-steps-prefix = Étapes max :
ai-no-key-local = Aucune clé API requise pour un serveur local
ai-save-settings = Enregistrer les paramètres IA
ai-refresh = Actualiser
ai-refresh-tip = Interroger les modèles disponibles auprès de cet agent CLI ou API
ai-available-models = Modèles disponibles :
ai-default-cli-config = Par défaut (config CLI)
ai-choose-model = Choisir un modèle
ai-context-length-label = Fenêtre de contexte :
ai-context-length-auto = Auto (défaut Ollama)
ai-context-length-tip = Taille de fenêtre de contexte (num_ctx) envoyée à Ollama. Mettre à 0 / Auto pour le défaut du serveur.
ai-allow-all-tools = Laisser l’agent exécuter tout outil sans demander
ai-allow-all-tools-tip = Inclut les commandes shell avec vos droits utilisateur, hors de la copie de l’espace de travail. Désactivé, l’agent peut seulement modifier des fichiers.
