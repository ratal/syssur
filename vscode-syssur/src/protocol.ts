export interface HostFileEntry {
  path: string;
  content: string;
}

export interface HostLmModelInfo {
  id: string;
  name: string;
  vendor: string;
  family: string;
}

export interface HostToolCall {
  id: string;
  name: string;
  arguments: Record<string, unknown>;
}

export interface HostLmMessage {
  role: "user" | "assistant" | "tool";
  text: string;
  toolCalls: HostToolCall[];
  toolCallId?: string;
  toolName?: string;
  isError: boolean;
}

export interface HostToolSpec {
  name: string;
  description: string;
  parameters: Record<string, unknown>;
}

export type HostToAppMessage =
  | {
      type: "init";
      theme: string;
      workspaceName: string;
      files: HostFileEntry[];
      activeFile?: string;
      copilotModels: HostLmModelInfo[];
      extensionVersion?: string;
    }
  | {
      type: "workspaceChanged";
      files: HostFileEntry[];
      activeFile?: string;
    }
  | {
      type: "workspaceFilesChanged";
      updates: HostFileEntry[];
      deleted: string[];
      activeFile?: string;
    }
  | {
      type: "themeChanged";
      theme: string;
    }
  | {
      type: "lmModels";
      requestId?: number;
      models: HostLmModelInfo[];
      error?: string;
    }
  | {
      type: "lmTurnResult";
      requestId: number;
      ok: boolean;
      text?: string;
      toolCalls: HostToolCall[];
      error?: string;
    }
  | {
      type: "almHttpResult";
      requestId: number;
      ok: boolean;
      status: number;
      body: string;
      contentType?: string;
      error?: string;
    }
  | {
      type: "saveAck";
      savedFiles: string[];
      error?: string;
    };

export type AppToHostMessage =
  | { type: "ready" }
  | {
      type: "syncFiles";
      updates: HostFileEntry[];
      deleted: string[];
      activeFile?: string;
    }
  | {
      type: "openFileAtSpan";
      path: string;
      byteStart: number;
      byteEnd: number;
    }
  | {
      type: "lmListModels";
      requestId: number;
    }
  | {
      type: "lmSendTurn";
      requestId: number;
      modelId?: string;
      systemPrompt: string;
      messages: HostLmMessage[];
      tools: HostToolSpec[];
    }
  | {
      type: "lmCancel";
      requestId: number;
    }
  | {
      type: "almHttpRequest";
      requestId: number;
      method: string;
      url: string;
      headers: [string, string][];
      body?: string;
    };
