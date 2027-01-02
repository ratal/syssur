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

type UnknownRecord = Record<string, unknown>;

const MAX_COLLECTION_ITEMS = 50_000;
const MAX_ALM_REQUEST_HEADERS = 128;
const MAX_ALM_REQUEST_BODY_BYTES = 8 * 1024 * 1024;
const MAX_ALM_HEADER_NAME_BYTES = 256;
const MAX_ALM_HEADER_VALUE_BYTES = 16 * 1024;
const MAX_ALM_TOTAL_HEADER_BYTES = 64 * 1024;
const ALLOWED_ALM_METHODS = new Set(["GET", "HEAD", "POST", "PUT", "PATCH", "DELETE"]);
const FORBIDDEN_ALM_HEADERS = new Set([
  "content-length",
  "connection",
  "host",
  "proxy-authorization",
  "transfer-encoding",
  "upgrade",
]);

function asRecord(value: unknown): UnknownRecord | undefined {
  return value !== null && typeof value === "object" && !Array.isArray(value)
    ? (value as UnknownRecord)
    : undefined;
}

function stringField(record: UnknownRecord, name: string): string | undefined {
  return typeof record[name] === "string" ? record[name] : undefined;
}

function optionalString(record: UnknownRecord, name: string): string | undefined | null {
  const value = record[name];
  if (value === undefined || value === null) {
    return undefined;
  }
  return typeof value === "string" ? value : null;
}

function safeUnsignedInteger(record: UnknownRecord, name: string): number | undefined {
  const value = record[name];
  return typeof value === "number" && Number.isSafeInteger(value) && value >= 0
    ? value
    : undefined;
}

function stringArray(value: unknown): string[] | undefined {
  if (
    !Array.isArray(value) ||
    value.length > MAX_COLLECTION_ITEMS ||
    !value.every((entry) => typeof entry === "string")
  ) {
    return undefined;
  }
  return value;
}

function jsonObject(value: unknown): Record<string, unknown> | undefined {
  const record = asRecord(value);
  if (!record) {
    return undefined;
  }
  for (const nested of Object.values(record)) {
    if (isUnsupportedJson(nested, 0)) {
      return undefined;
    }
  }
  return record;
}

function isUnsupportedJson(value: unknown, depth: number): boolean {
  if (
    depth > 32 ||
    value === undefined ||
    typeof value === "function" ||
    typeof value === "symbol"
  ) {
    return true;
  }
  if (
    value === null ||
    typeof value === "string" ||
    typeof value === "number" ||
    typeof value === "boolean"
  ) {
    return typeof value === "number" && !Number.isFinite(value);
  }
  if (Array.isArray(value)) {
    return (
      value.length > MAX_COLLECTION_ITEMS ||
      value.some((entry) => isUnsupportedJson(entry, depth + 1))
    );
  }
  const record = asRecord(value);
  return (
    record === undefined ||
    Object.values(record).some((entry) => isUnsupportedJson(entry, depth + 1))
  );
}

function parseHostFileEntry(value: unknown): HostFileEntry | undefined {
  const record = asRecord(value);
  if (!record) {
    return undefined;
  }
  const path = stringField(record, "path");
  const content = stringField(record, "content");
  return path !== undefined && content !== undefined ? { path, content } : undefined;
}

function parseFileEntries(value: unknown): HostFileEntry[] | undefined {
  if (!Array.isArray(value) || value.length > MAX_COLLECTION_ITEMS) {
    return undefined;
  }
  const parsed: HostFileEntry[] = [];
  for (const entry of value) {
    const file = parseHostFileEntry(entry);
    if (!file) {
      return undefined;
    }
    parsed.push(file);
  }
  return parsed;
}

function parseToolCall(value: unknown): HostToolCall | undefined {
  const record = asRecord(value);
  if (!record) {
    return undefined;
  }
  const id = stringField(record, "id");
  const name = stringField(record, "name");
  const argumentsValue = jsonObject(record.arguments);
  if (id === undefined || name === undefined || argumentsValue === undefined) {
    return undefined;
  }
  return { id, name, arguments: argumentsValue };
}

function parseLmMessage(value: unknown): HostLmMessage | undefined {
  const record = asRecord(value);
  if (!record) {
    return undefined;
  }
  const role = record.role;
  const text = stringField(record, "text");
  const isError = record.isError;
  if (
    (role !== "user" && role !== "assistant" && role !== "tool") ||
    text === undefined ||
    typeof isError !== "boolean" ||
    !Array.isArray(record.toolCalls) ||
    record.toolCalls.length > MAX_COLLECTION_ITEMS
  ) {
    return undefined;
  }
  const toolCalls: HostToolCall[] = [];
  for (const rawCall of record.toolCalls) {
    const call = parseToolCall(rawCall);
    if (!call) {
      return undefined;
    }
    toolCalls.push(call);
  }
  const toolCallId = optionalString(record, "toolCallId");
  const toolName = optionalString(record, "toolName");
  if (toolCallId === null || toolName === null) {
    return undefined;
  }
  const parsed: HostLmMessage = {
    role,
    text,
    toolCalls,
    isError,
  };
  if (toolCallId !== undefined) {
    parsed.toolCallId = toolCallId;
  }
  if (toolName !== undefined) {
    parsed.toolName = toolName;
  }
  return parsed;
}

function parseLmMessages(value: unknown): HostLmMessage[] | undefined {
  if (!Array.isArray(value) || value.length > MAX_COLLECTION_ITEMS) {
    return undefined;
  }
  const messages: HostLmMessage[] = [];
  for (const raw of value) {
    const message = parseLmMessage(raw);
    if (!message) {
      return undefined;
    }
    messages.push(message);
  }
  return messages;
}

function parseToolSpec(value: unknown): HostToolSpec | undefined {
  const record = asRecord(value);
  if (!record) {
    return undefined;
  }
  const name = stringField(record, "name");
  const description = stringField(record, "description");
  const parameters = jsonObject(record.parameters);
  if (name === undefined || description === undefined || parameters === undefined) {
    return undefined;
  }
  return { name, description, parameters };
}

function parseToolSpecs(value: unknown): HostToolSpec[] | undefined {
  if (!Array.isArray(value) || value.length > MAX_COLLECTION_ITEMS) {
    return undefined;
  }
  const tools: HostToolSpec[] = [];
  for (const raw of value) {
    const tool = parseToolSpec(raw);
    if (!tool) {
      return undefined;
    }
    tools.push(tool);
  }
  return tools;
}

function parseHeaders(value: unknown): [string, string][] | undefined {
  if (!Array.isArray(value) || value.length > MAX_ALM_REQUEST_HEADERS) {
    return undefined;
  }
  const headers: [string, string][] = [];
  let totalBytes = 0;
  for (const raw of value) {
    if (
      !Array.isArray(raw) ||
      raw.length !== 2 ||
      typeof raw[0] !== "string" ||
      typeof raw[1] !== "string"
    ) {
      return undefined;
    }
    const name = raw[0].trim();
    const nameBytes = utf8Bytes(name);
    const valueBytes = utf8Bytes(raw[1]);
    const lowerName = name.toLowerCase();
    if (
      name.length === 0 ||
      nameBytes > MAX_ALM_HEADER_NAME_BYTES ||
      valueBytes > MAX_ALM_HEADER_VALUE_BYTES ||
      FORBIDDEN_ALM_HEADERS.has(lowerName) ||
      lowerName.startsWith("sec-") ||
      lowerName.startsWith("proxy-")
    ) {
      return undefined;
    }
    totalBytes += nameBytes + valueBytes;
    if (totalBytes > MAX_ALM_TOTAL_HEADER_BYTES) {
      return undefined;
    }
    headers.push([raw[0], raw[1]]);
  }
  return headers;
}

function utf8Bytes(value: string): number {
  return new TextEncoder().encode(value).byteLength;
}

/** Returns a user-facing validation error for an ALM HTTP request, or `undefined`. */
export function validateAlmRequestLimits(
  method: string,
  headers: readonly [string, string][],
  body: string | undefined
): string | undefined {
  const normalized = method.trim().toUpperCase();
  if (!ALLOWED_ALM_METHODS.has(normalized)) {
    return `Unsupported ALM HTTP method '${method}'.`;
  }
  if ((normalized === "GET" || normalized === "HEAD") && body !== undefined) {
    return `${normalized} requests cannot contain a body.`;
  }
  if (headers.length > MAX_ALM_REQUEST_HEADERS) {
    return `ALM requests may contain at most ${MAX_ALM_REQUEST_HEADERS} headers.`;
  }
  let totalHeaderBytes = 0;
  for (const [rawName, rawValue] of headers) {
    const nameBytes = utf8Bytes(rawName.trim());
    const valueBytes = utf8Bytes(rawValue);
    const name = rawName.trim().toLowerCase();
    if (
      !name ||
      nameBytes > MAX_ALM_HEADER_NAME_BYTES ||
      valueBytes > MAX_ALM_HEADER_VALUE_BYTES ||
      FORBIDDEN_ALM_HEADERS.has(name) ||
      name.startsWith("sec-") ||
      name.startsWith("proxy-")
    ) {
      return `ALM header '${rawName}' is not permitted.`;
    }
    totalHeaderBytes += nameBytes + valueBytes;
  }
  if (totalHeaderBytes > MAX_ALM_TOTAL_HEADER_BYTES) {
    return `ALM request headers exceed ${MAX_ALM_TOTAL_HEADER_BYTES} bytes.`;
  }
  if (body !== undefined && utf8Bytes(body) > MAX_ALM_REQUEST_BODY_BYTES) {
    return `ALM request body exceeds ${MAX_ALM_REQUEST_BODY_BYTES} bytes.`;
  }
  return undefined;
}

/**
 * Parses an untrusted webview payload into a normalized application message.
 *
 * Unknown or malformed messages return `undefined`; callers must never fall back to a
 * structural cast. Unknown fields are deliberately ignored to let newer webviews talk to an
 * older extension after a rolling upgrade.
 */
export function parseAppToHostMessage(raw: unknown): AppToHostMessage | undefined {
  let value = raw;
  if (typeof value === "string") {
    try {
      value = JSON.parse(value);
    } catch {
      return undefined;
    }
  }
  const record = asRecord(value);
  if (!record) {
    return undefined;
  }
  const type = stringField(record, "type");
  switch (type) {
    case "ready":
      return { type };
    case "syncFiles": {
      const updates = parseFileEntries(record.updates);
      const deleted = stringArray(record.deleted);
      const activeFile = optionalString(record, "activeFile");
      return updates === undefined || deleted === undefined || activeFile === null
        ? undefined
        : { type, updates, deleted, activeFile };
    }
    case "openFileAtSpan": {
      const path = stringField(record, "path");
      const byteStart = safeUnsignedInteger(record, "byteStart");
      const byteEnd = safeUnsignedInteger(record, "byteEnd");
      return path !== undefined &&
        byteStart !== undefined &&
        byteEnd !== undefined &&
        byteEnd >= byteStart
        ? { type, path, byteStart, byteEnd }
        : undefined;
    }
    case "lmListModels": {
      const requestId = safeUnsignedInteger(record, "requestId");
      return requestId === undefined ? undefined : { type, requestId };
    }
    case "lmSendTurn": {
      const requestId = safeUnsignedInteger(record, "requestId");
      const modelId = optionalString(record, "modelId");
      const systemPrompt = stringField(record, "systemPrompt");
      const messages = parseLmMessages(record.messages);
      const tools = parseToolSpecs(record.tools);
      return requestId !== undefined &&
        modelId !== null &&
        systemPrompt !== undefined &&
        messages !== undefined &&
        tools !== undefined
        ? { type, requestId, modelId, systemPrompt, messages, tools }
        : undefined;
    }
    case "lmCancel": {
      const requestId = safeUnsignedInteger(record, "requestId");
      return requestId === undefined ? undefined : { type, requestId };
    }
    case "almHttpRequest": {
      const requestId = safeUnsignedInteger(record, "requestId");
      const method = stringField(record, "method");
      const url = stringField(record, "url");
      const headers = parseHeaders(record.headers);
      const body = optionalString(record, "body");
      if (
        requestId === undefined ||
        method === undefined ||
        url === undefined ||
        headers === undefined ||
        body === null
      ) {
        return undefined;
      }
      if (validateAlmRequestLimits(method, headers, body) !== undefined) {
        return undefined;
      }
      return { type, requestId, method, url, headers, body };
    }
    default:
      return undefined;
  }
}
