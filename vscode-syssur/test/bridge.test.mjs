import assert from "node:assert/strict";
import http from "node:http";
import test from "node:test";

import { executeAlmHttpRequest, validateAlmUrl } from "../src/almFetchBridge.ts";
import { buildWorkbenchCsp } from "../src/webviewCsp.ts";
import { listCopilotModels, sendLmTurn, toLanguageModelMessages } from "../src/lmBridge.ts";
import { parseAppToHostMessage } from "../src/protocol.ts";
import {
  byteOffsetToLineChar,
  EchoSuppressor,
  isSysmlPath,
  mapWithConcurrency,
  qualifyWorkspaceRelativePath,
  safeWorkspaceRelativePath,
  splitWorkspaceRelativePath,
} from "../src/workspaceSync.ts";

function makeFakeLmAdapter(models) {
  return {
    toolModeAuto: 1,
    async selectChatModels(selector = {}) {
      if (selector.vendor) {
        return models.filter((m) => m.vendor === selector.vendor);
      }

      return models;
    },
    createUserMessage(content) {
      return { role: "user", content };
    },
    createAssistantMessage(content) {
      return { role: "assistant", content };
    },
    createTextPart(value) {
      return { kind: "text", value };
    },
    createToolCallPart(callId, name, input) {
      return { kind: "toolCall", callId, name, input };
    },
    createToolResultPart(callId, content) {
      return { kind: "toolResult", callId, content };
    },
  };
}

test("protocol rejects malformed webview messages without structural casts", () => {
  const valid = {
    type: "lmSendTurn",
    requestId: 4,
    modelId: "gpt",
    systemPrompt: "model the system",
    messages: [
      {
        role: "user",
        text: "add a wheel",
        toolCalls: [],
        isError: false,
      },
    ],
    tools: [
      {
        name: "create_part",
        description: "Create a part",
        parameters: { type: "object" },
      },
    ],
  };
  assert.deepEqual(parseAppToHostMessage(JSON.stringify(valid)), valid);
  assert.equal(
    parseAppToHostMessage({ ...valid, modelId: null }).modelId,
    undefined
  );
  assert.deepEqual(
    parseAppToHostMessage({
      type: "syncFiles",
      updates: [],
      deleted: [],
      activeFile: null,
    }),
    { type: "syncFiles", updates: [], deleted: [], activeFile: undefined }
  );
  assert.equal(parseAppToHostMessage({ type: "unknown" }), undefined);
  assert.equal(
    parseAppToHostMessage({
      type: "openFileAtSpan",
      path: "model.sysml",
      byteStart: 3,
      byteEnd: 2,
    }),
    undefined
  );
  assert.equal(
    parseAppToHostMessage({
      type: "syncFiles",
      updates: [{ path: "model.sysml", content: 42 }],
      deleted: [],
    }),
    undefined
  );
  assert.equal(
    parseAppToHostMessage({
      ...valid,
      messages: [{ ...valid.messages[0], toolCalls: ["not-a-tool"] }],
    }),
    undefined
  );
  assert.equal(
    parseAppToHostMessage({
      type: "almHttpRequest",
      requestId: -1,
      method: "GET",
      url: "https://example.test",
      headers: [],
    }),
    undefined
  );
  assert.equal(
    parseAppToHostMessage({
      type: "almHttpRequest",
      requestId: 12,
      method: "TRACE",
      url: "https://alm.example",
      headers: [],
    }),
    undefined
  );
  assert.equal(
    parseAppToHostMessage({
      type: "almHttpRequest",
      requestId: 12,
      method: "POST",
      url: "https://alm.example",
      headers: [["Host", "internal"]],
    }),
    undefined
  );
  assert.equal(
    parseAppToHostMessage({
      type: "almHttpRequest",
      requestId: 12,
      method: "POST",
      url: "https://alm.example",
      headers: [],
      body: "x".repeat(8 * 1024 * 1024 + 1),
    }),
    undefined
  );
});

test("lmBridge lists Copilot models with family preference sorting", async () => {
  const adapter = makeFakeLmAdapter([
    { id: "copilot-gpt-4o", name: "GPT-4o", vendor: "copilot", family: "gpt-4o", async sendRequest() { throw new Error("unused"); } },
    { id: "copilot-claude", name: "Claude 3.5 Sonnet", vendor: "copilot", family: "claude-3.5-sonnet", async sendRequest() { throw new Error("unused"); } },
  ]);

  const res = await listCopilotModels(adapter, "claude");
  assert.equal(res.error, undefined);
  assert.equal(res.models.length, 2);
  assert.equal(res.models[0].id, "copilot-claude");
});

test("lmBridge formats tool calls/results and extracts streamed tool calls + text", async () => {
  let capturedMessages = [];
  let capturedOptions = {};

  const adapter = makeFakeLmAdapter([
    {
      id: "copilot-gpt-4o",
      name: "GPT-4o",
      vendor: "copilot",
      family: "gpt-4o",
      async sendRequest(messages, options) {
        capturedMessages = messages;
        capturedOptions = options;
        return {
          stream: (async function* () {
            yield { value: "Inspecting workspace. " };
            yield { callId: "tc_10", name: "create_element", input: { file: "vehicle.sysml", kind: "part def", name: "Radar" } };
          })(),
        };
      },
    },
  ]);

  const msgHistory = [
    { role: "user", text: "Add Radar part def", toolCalls: [], isError: false },
    {
      role: "assistant",
      text: "Checking files.",
      toolCalls: [{ id: "tc_1", name: "list_files", arguments: {} }],
      isError: false,
    },
    {
      role: "tool",
      text: '{"files":["vehicle.sysml"]}',
      toolCalls: [],
      toolCallId: "tc_1",
      toolName: "list_files",
      isError: false,
    },
  ];

  const encoded = toLanguageModelMessages(adapter, "You are a SysML v2 expert.", msgHistory);
  assert.equal(encoded.length, 4);
  assert.equal(encoded[1].role, "user");
  assert.equal(encoded[2].role, "assistant");
  assert.equal(encoded[2].content[1].callId, "tc_1");
  assert.equal(encoded[3].content[0].callId, "tc_1");

  const result = await sendLmTurn(adapter, {
    requestId: 42,
    modelId: "copilot-gpt-4o",
    systemPrompt: "SysML assistant",
    messages: msgHistory,
    tools: [{ name: "create_element", description: "Create SysML element", parameters: { type: "object" } }],
  });

  assert.equal(result.ok, true);
  assert.equal(result.requestId, 42);
  assert.equal(result.text, "Inspecting workspace. ");
  assert.equal(result.toolCalls.length, 1);
  assert.equal(result.toolCalls[0].id, "tc_10");
  assert.equal(result.toolCalls[0].name, "create_element");
  assert.equal(capturedMessages.length, 4);
  assert.equal(capturedOptions.toolMode, 1);
  assert.equal(capturedOptions.tools.length, 1);
});

test("lmBridge maps model errors and cancellations cleanly", async () => {
  const adapter = makeFakeLmAdapter([
    {
      id: "copilot-gpt-4o",
      name: "GPT-4o",
      vendor: "copilot",
      family: "gpt-4o",
      async sendRequest() {
        const err = new Error("Request was canceled");
        err.name = "CancellationError";
        throw err;
      },
    },
  ]);

  const canceled = await sendLmTurn(adapter, {
    requestId: 9,
    systemPrompt: "",
    messages: [{ role: "user", text: "Hi", toolCalls: [], isError: false }],
    tools: [],
  });
  assert.equal(canceled.ok, false);
  assert.equal(canceled.error, "Cancelled by user.");
});

test("workspaceSync converts UTF-8 byte offsets and suppresses echo loops", () => {
  assert.equal(isSysmlPath("models/Vehicle.SYSML"), true);
  assert.equal(isSysmlPath("models/Core.kerml"), true);
  assert.equal(isSysmlPath("README.md"), false);

  const sample = "package V {\n  doc /* Café 😀 */\n  part def Radar;\n}\n";
  const idx = Buffer.from(sample, "utf8").indexOf("part def Radar");
  const pos = byteOffsetToLineChar(sample, idx);
  assert.deepEqual(pos, { line: 2, character: 2 });

  let now = 1000;
  const suppressor = new EchoSuppressor(500, () => now);
  suppressor.mark("./vehicle.sysml");
  assert.equal(suppressor.shouldSuppress("vehicle.sysml"), true);
  now = 1600;
  assert.equal(suppressor.shouldSuppress("vehicle.sysml"), false);
});

test("almFetchBridge enforces host allowlist/enable flag and proxies HTTP via Node fetch", async () => {
  const disabledRes = await executeAlmHttpRequest(
    { type: "almHttpRequest", requestId: 1, method: "GET", url: "https://cb.corp.local/v3/projects", headers: [] },
    { enabled: false, allowedHosts: [], timeoutMs: 5000 }
  );
  assert.equal(disabledRes.ok, false);
  assert.match(disabledRes.error, /disabled/i);

  const blocked = validateAlmUrl("https://evil.example.org/api", {
    enabled: true,
    allowedHosts: ["*.corp.local", "oslc.internal"],
    timeoutMs: 5000,
  });
  assert.equal(blocked.ok, false);

  const publicDefault = validateAlmUrl("https://alm.example.org/api", {
    enabled: true,
    allowedHosts: [],
    timeoutMs: 5000,
  });
  assert.equal(publicDefault.ok, false);
  const ipv6PrefixLookalike = validateAlmUrl("https://fc-enterprise.example/api", {
    enabled: true,
    allowedHosts: [],
    timeoutMs: 5000,
  });
  assert.equal(ipv6PrefixLookalike.ok, false);
  const localDefault = validateAlmUrl("http://192.168.1.10/api", {
    enabled: true,
    allowedHosts: [],
    timeoutMs: 5000,
  });
  assert.equal(localDefault.ok, true);
  const credentials = validateAlmUrl("https://user:pass@alm.corp.local/api", {
    enabled: true,
    allowedHosts: ["*.corp.local"],
    timeoutMs: 5000,
  });
  assert.equal(credentials.ok, false);

  const allowed = validateAlmUrl("https://alm.corp.local/v3/projects", {
    enabled: true,
    allowedHosts: ["*.corp.local"],
    timeoutMs: 5000,
  });
  assert.equal(allowed.ok, true);

  const server = http.createServer((req, res) => {
    let body = "";
    req.on("data", (chunk) => {
      body += chunk;
    });
    req.on("end", () => {
      res.writeHead(200, { "Content-Type": "application/json" });
      res.end(
        JSON.stringify({
          method: req.method,
          url: req.url,
          auth: req.headers.authorization,
          echoBody: body,
        })
      );
    });
  });

  await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
  const addr = server.address();
  try {
    const resp = await executeAlmHttpRequest(
      {
        type: "almHttpRequest",
        requestId: 77,
        method: "POST",
        url: `http://127.0.0.1:${addr.port}/v3/items/query`,
        headers: [
          ["Authorization", "Bearer tok_123"],
          ["Content-Type", "application/json"],
        ],
        body: JSON.stringify({ page: 1 }),
      },
      { enabled: true, allowedHosts: ["127.0.0.1"], timeoutMs: 5000 }
    );
    assert.equal(resp.ok, true);
    assert.equal(resp.status, 200);
    assert.match(resp.contentType, /application\/json/);
    const parsed = JSON.parse(resp.body);
    assert.equal(parsed.method, "POST");
    assert.equal(parsed.url, "/v3/items/query");
    assert.equal(parsed.auth, "Bearer tok_123");
    assert.equal(parsed.echoBody, '{"page":1}');

    const malformedMethod = await executeAlmHttpRequest(
      {
        type: "almHttpRequest",
        requestId: 78,
        method: "TRACE",
        url: `http://127.0.0.1:${addr.port}`,
        headers: [],
      },
      { enabled: true, allowedHosts: [], timeoutMs: 5000 }
    );
    assert.equal(malformedMethod.ok, false);
    assert.match(malformedMethod.error, /method/i);

    const oversizedBody = await executeAlmHttpRequest(
      {
        type: "almHttpRequest",
        requestId: 79,
        method: "POST",
        url: `http://127.0.0.1:${addr.port}`,
        headers: [],
        body: "x".repeat(8 * 1024 * 1024 + 1),
      },
      { enabled: true, allowedHosts: [], timeoutMs: 5000 }
    );
    assert.equal(oversizedBody.ok, false);
    assert.match(oversizedBody.error, /body exceeds/i);
  } finally {
    await new Promise((resolve) => server.close(resolve));
  }

  const redirect = await executeAlmHttpRequest(
    {
      type: "almHttpRequest",
      requestId: 80,
      method: "GET",
      url: "http://localhost/start",
      headers: [],
    },
    { enabled: true, allowedHosts: [], timeoutMs: 5000 },
    async () => new Response("", {
      status: 302,
      headers: { Location: "https://public.example/redirected" },
    })
  );
  assert.equal(redirect.ok, false);
  assert.match(redirect.error, /redirect rejected/i);

  const redirectRequests = [];
  const followed = await executeAlmHttpRequest(
    {
      type: "almHttpRequest",
      requestId: 81,
      method: "POST",
      url: "http://localhost/start",
      headers: [],
      body: "secret",
    },
    { enabled: true, allowedHosts: ["localhost"], timeoutMs: 5000 },
    async (url, init) => {
      redirectRequests.push({ url, method: init.method, body: init.body });
      return url.endsWith("/start")
        ? new Response("redirect body", {
            status: 302,
            headers: { Location: "/final" },
          })
        : new Response("ok");
    }
  );
  assert.equal(followed.ok, true);
  assert.equal(redirectRequests.length, 2);
  assert.deepEqual(redirectRequests, [
    { url: "http://localhost/start", method: "POST", body: "secret" },
    { url: "http://localhost/final", method: "GET", body: undefined },
  ]);

  const crossOriginRedirect = await executeAlmHttpRequest(
    {
      type: "almHttpRequest",
      requestId: 82,
      method: "GET",
      url: "http://localhost/start",
      headers: [
        ["Authorization", "Bearer secret"],
        ["Cookie", "session=secret"],
      ],
    },
    { enabled: true, allowedHosts: ["localhost", "127.0.0.1"], timeoutMs: 5000 },
    async () =>
      new Response("", {
        status: 302,
        headers: { Location: "http://127.0.0.1/final" },
      })
  );
  assert.equal(crossOriginRedirect.ok, false);
  assert.match(crossOriginRedirect.error, /cross-origin redirect/i);
});

test("mapWithConcurrency preserves order while bounding active work", async () => {
  let active = 0;
  let maxActive = 0;
  const values = await mapWithConcurrency([3, 1, 2, 4], 2, async (value) => {
    active += 1;
    maxActive = Math.max(maxActive, active);
    await new Promise((resolve) => setTimeout(resolve, value));
    active -= 1;
    return value * 10;
  });

  assert.deepEqual(values, [30, 10, 20, 40]);
  assert.equal(maxActive, 2);
  assert.equal(active, 0);
});

test("workspaceSync preserves model paths across multiple roots", () => {
  const qualified = qualifyWorkspaceRelativePath(
    "controls",
    "models/flight.sysml",
    true
  );
  assert.equal(qualified, "controls/models/flight.sysml");
  assert.deepEqual(
    splitWorkspaceRelativePath(qualified, ["airframe", "controls"]),
    {
      folderName: "controls",
      relativePath: "models/flight.sysml",
    }
  );
  assert.equal(
    splitWorkspaceRelativePath("unknown/model.sysml", ["airframe", "controls"]),
    undefined
  );
  assert.equal(safeWorkspaceRelativePath("../outside.sysml"), undefined);
  assert.equal(safeWorkspaceRelativePath("/outside.sysml"), undefined);
  assert.equal(safeWorkspaceRelativePath("C:/outside.sysml"), undefined);
});

test("workbench CSP limits plain-text hosts and requires nonces for style blocks", () => {
  const csp = buildWorkbenchCsp("vscode-resource:", "abc", [
    "models.example.com",
    "evil.example; script-src *",
    "http://scheme.example",
  ]);
  const directives = new Map(csp.split("; ").map((d) => [d.split(" ")[0], d.split(" ").slice(1)]));
  const connect = directives.get("connect-src");
  assert.ok(connect.includes("ws://127.0.0.1:*"));
  assert.ok(connect.includes("ws://models.example.com:*"));
  assert.ok(!connect.includes("http:") && !connect.includes("ws:"));
  assert.ok(!csp.includes("evil.example") && !csp.includes("scheme.example"));
  assert.deepEqual(directives.get("script-src"), ["'nonce-abc'", "'wasm-unsafe-eval'"]);
  assert.ok(!directives.get("style-src").includes("'unsafe-inline'"));
});
