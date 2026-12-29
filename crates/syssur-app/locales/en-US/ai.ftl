# AI Assistant Chat & Provider Settings (en-US)

ai-clear = Clear
ai-undo = Undo AI
ai-undo-tip = Revert all model edits from the last AI turn
ai-settings-tip = Configure AI provider, CLI agent, or local LLM in Settings
ai-include-context = Include context
ai-prompt-hint = Ask Syssur AI to edit parts, ports, requirements, states... (Enter to send, Shift+Enter for newline)
ai-stop = Stop
ai-send = Send
ai-empty-heading = Ask Syssur AI to inspect, create, or refactor your SysML v2 model:
ai-starter-1 = Summarize this model architecture and list any warnings or errors.
ai-starter-2 = Add a new Sensor subsystem part def with an output port and connect it in the system.
ai-starter-3 = Check all requirements and explain any unsatisfied or violated constraints.
ai-role-user = You
ai-cli-debug-log = { $count ->
    [one] CLI Debug Log (1 line)
   *[other] CLI Debug Log ({ $count } lines)
}

ai-detected-heading = Detected Local Agents & Providers
ai-rescan = Rescan
ai-scanning-hint = Scanning for installed CLI agents, Ollama/LM Studio, and env API keys...
ai-no-backends-hint = No local CLI agent (claude, gemini, codex, opencode), running Ollama/LM Studio, or env API key detected.
ai-detection-details = Detection details
ai-active = Active
ai-use = Use
ai-provider-config = Provider Configuration
ai-provider-label = Provider:
ai-cli-auth-hint = Uses your already authenticated local CLI agent (no API key required).
ai-cli-binary-label = CLI Binary:
ai-model-override-label = Model override:
ai-default-cli-config-hint = Default (from CLI agent config)
ai-extra-flags-label = Extra flags:
ai-extra-flags-hint = Optional space-separated CLI flags
ai-base-url-label = Base URL:
ai-model-label = Model:
ai-api-key-label = API Key:
ai-optional = Optional
ai-show = Show
ai-hide = Hide
ai-detected-env-var = Detected { $var } from environment
ai-remember-api-key = Remember API key
ai-max-steps-prefix = Max steps:
ai-no-key-local = No API key required for local server
ai-save-settings = Save AI Settings
ai-refresh = Refresh
ai-refresh-tip = Query available models from this CLI agent or provider API
ai-available-models = Available models:
ai-default-cli-config = Default (from CLI config)
ai-choose-model = Choose model
ai-context-length-label = Context length:
ai-context-length-auto = Auto (Ollama default)
ai-context-length-tip = Context window (num_ctx) sent to Ollama. Set to 0 / Auto to use Ollama's server default.
ai-allow-all-tools = Let the agent run any tool without asking
ai-allow-all-tools-tip = Includes shell commands with your user permissions, outside the workspace copy. When off, the agent can only edit files.
