import type {
  HostLmMessage,
  HostLmModelInfo,
  HostToolCall,
  HostToolSpec,
  HostToAppMessage,
} from "./protocol";

export interface LmChatModelHandle {
  id: string;
  name: string;
  vendor: string;
  family: string;
  sendRequest(
    messages: unknown[],
    options?: {
      tools?: Array<{
        name: string;
        description: string;
        inputSchema: Record<string, unknown>;
      }>;
      toolMode?: number;
    },
    token?: unknown
  ): Promise<{ stream: AsyncIterable<unknown> }>;
}

export interface LmApiAdapter {
  toolModeAuto: number;
  selectChatModels(selector?: { vendor?: string; family?: string; id?: string }): Promise<LmChatModelHandle[]>;
  createUserMessage(content: string | unknown[]): unknown;
  createAssistantMessage(content: string | unknown[]): unknown;
  createTextPart(value: string): unknown;
  createToolCallPart(callId: string, name: string, input: Record<string, unknown>): unknown;
  createToolResultPart(callId: string, content: unknown[]): unknown;
}

export interface ListModelsResult {
  models: HostLmModelInfo[];
  error?: string;
}

export interface SendLmTurnInput {
  requestId: number;
  modelId?: string;
  preferredFamily?: string;
  systemPrompt: string;
  messages: HostLmMessage[];
  tools: HostToolSpec[];
}

export async function listCopilotModels(
  adapter: LmApiAdapter,
  preferredFamily = ""
): Promise<ListModelsResult> {
  try {
    let raw = await adapter.selectChatModels({ vendor: "copilot" });
    if (raw.length === 0) {
      raw = await adapter.selectChatModels({});
    }
    const mapped: HostLmModelInfo[] = raw.map((m) => ({
      id: m.id,
      name: m.name || m.id,
      vendor: m.vendor || "copilot",
      family: m.family || "",
    }));
    const pref = preferredFamily.trim().toLowerCase();
    if (pref) {
      mapped.sort((a, b) => {
        const aMatch = a.family.toLowerCase().includes(pref) || a.id.toLowerCase().includes(pref);
        const bMatch = b.family.toLowerCase().includes(pref) || b.id.toLowerCase().includes(pref);
        return Number(bMatch) - Number(aMatch);
      });
    }
    return { models: mapped };
  } catch (err) {
    return {
      models: [],
      error: err instanceof Error ? err.message : String(err),
    };
  }
}

export function toLanguageModelMessages(
  adapter: LmApiAdapter,
  systemPrompt: string,
  messages: HostLmMessage[]
): unknown[] {
  const out: unknown[] = [];
  const sys = systemPrompt.trim();
  if (sys.length > 0) {
    out.push(adapter.createUserMessage(`[System Instructions]\n${sys}`));
  }

  for (const msg of messages) {
    if (msg.role === "user") {
      out.push(adapter.createUserMessage(msg.text || ""));
    } else if (msg.role === "assistant") {
      const parts: unknown[] = [];
      if (msg.text && msg.text.length > 0) {
        parts.push(adapter.createTextPart(msg.text));
      }
      for (const tc of msg.toolCalls || []) {
        parts.push(adapter.createToolCallPart(tc.id, tc.name, tc.arguments || {}));
      }
      if (parts.length === 0) {
        parts.push(adapter.createTextPart(""));
      }
      out.push(adapter.createAssistantMessage(parts));
    } else if (msg.role === "tool") {
      const contentParts = [adapter.createTextPart(msg.text || "")];
      out.push(
        adapter.createUserMessage([
          adapter.createToolResultPart(msg.toolCallId || "", contentParts),
        ])
      );
    }
  }
  return out;
}

function isCancellationError(err: unknown): boolean {
  if (!err || typeof err !== "object") {
    return false;
  }
  const rec = err as Record<string, unknown>;
  const name = typeof rec.name === "string" ? rec.name : "";
  const msg = typeof rec.message === "string" ? rec.message : "";
  return name.includes("Canceled") || msg.toLowerCase().includes("canceled") || msg.toLowerCase().includes("cancelled");
}

export async function sendLmTurn(
  adapter: LmApiAdapter,
  input: SendLmTurnInput,
  cancellationToken?: unknown
): Promise<Extract<HostToAppMessage, { type: "lmTurnResult" }>> {
  try {
    let models = await adapter.selectChatModels({ vendor: "copilot" });
    if (models.length === 0) {
      models = await adapter.selectChatModels({});
    }
    if (models.length === 0) {
      return {
        type: "lmTurnResult",
        requestId: input.requestId,
        ok: false,
        toolCalls: [],
        error: "No GitHub Copilot / Language Model chat models available in VS Code. Check Copilot sign-in.",
      };
    }

    let selected: LmChatModelHandle | undefined;
    const reqModel = input.modelId?.trim();
    if (reqModel) {
      selected = models.find((m) => m.id === reqModel || m.family === reqModel || m.name === reqModel);
    }
    const prefFamily = input.preferredFamily?.trim().toLowerCase();
    if (!selected && prefFamily) {
      selected = models.find(
        (m) => m.family.toLowerCase().includes(prefFamily) || m.id.toLowerCase().includes(prefFamily)
      );
    }
    if (!selected) {
      selected = models[0];
    }

    const lmMessages = toLanguageModelMessages(adapter, input.systemPrompt, input.messages);
    const options: {
      tools?: Array<{ name: string; description: string; inputSchema: Record<string, unknown> }>;
      toolMode?: number;
    } = {};

    if (input.tools.length > 0) {
      options.tools = input.tools.map((t) => ({
        name: t.name,
        description: t.description,
        inputSchema: t.parameters,
      }));
      options.toolMode = adapter.toolModeAuto;
    }

    const response = await selected.sendRequest(lmMessages, options, cancellationToken);
    let text = "";
    const toolCalls: HostToolCall[] = [];

    for await (const part of response.stream) {
      if (typeof part === "string") {
        text += part;
        continue;
      }
      if (!part || typeof part !== "object") {
        continue;
      }
      const p = part as Record<string, unknown>;
      if (typeof p.callId === "string" && typeof p.name === "string" && "input" in p) {
        const rawArgs =
          p.input && typeof p.input === "object" && !Array.isArray(p.input)
            ? (p.input as Record<string, unknown>)
            : {};
        toolCalls.push({
          id: p.callId,
          name: p.name,
          arguments: rawArgs,
        });
      } else if (typeof p.value === "string") {
        text += p.value;
      }
    }

    return {
      type: "lmTurnResult",
      requestId: input.requestId,
      ok: true,
      text,
      toolCalls,
    };
  } catch (err) {
    const msg = isCancellationError(err)
      ? "Cancelled by user."
      : err instanceof Error
        ? err.message
        : String(err);
    return {
      type: "lmTurnResult",
      requestId: input.requestId,
      ok: false,
      toolCalls: [],
      error: msg,
    };
  }
}
