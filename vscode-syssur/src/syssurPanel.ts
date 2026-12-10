import * as crypto from "crypto";
import * as fs from "fs";
import * as path from "path";
import * as vscode from "vscode";
import { AlmBridgeConfig, executeAlmHttpRequest } from "./almFetchBridge";
import { listCopilotModels, LmApiAdapter, LmChatModelHandle, sendLmTurn } from "./lmBridge";
import { AppToHostMessage, HostFileEntry, HostToAppMessage } from "./protocol";
import {
  byteOffsetToLineChar,
  EchoSuppressor,
  isSysmlPath,
  normalizeRelPath,
} from "./workspaceSync";

function makeVscodeLmAdapter(): LmApiAdapter {
  return {
    toolModeAuto: vscode.LanguageModelChatToolMode.Auto,
    async selectChatModels(selector) {
      const models = await vscode.lm.selectChatModels(selector);
      return models as unknown as LmChatModelHandle[];
    },
    createUserMessage(content) {
      return vscode.LanguageModelChatMessage.User(
        content as string | Array<vscode.LanguageModelTextPart | vscode.LanguageModelToolResultPart>
      );
    },
    createAssistantMessage(content) {
      return vscode.LanguageModelChatMessage.Assistant(
        content as string | Array<vscode.LanguageModelTextPart | vscode.LanguageModelToolCallPart>
      );
    },
    createTextPart(value) {
      return new vscode.LanguageModelTextPart(value);
    },
    createToolCallPart(callId, name, input) {
      return new vscode.LanguageModelToolCallPart(callId, name, input);
    },
    createToolResultPart(callId, content) {
      return new vscode.LanguageModelToolResultPart(
        callId,
        content as Array<vscode.LanguageModelTextPart>
      );
    },
  };
}

function currentThemeString(): "light" | "dark" {
  const kind = vscode.window.activeColorTheme.kind;
  return kind === vscode.ColorThemeKind.Light || kind === vscode.ColorThemeKind.HighContrastLight
    ? "light"
    : "dark";
}

function getPreferredCopilotFamily(): string {
  return vscode.workspace
    .getConfiguration("syssur")
    .get<string>("copilot.preferredModelFamily", "");
}

function getAlmBridgeConfig(): AlmBridgeConfig {
  const cfg = vscode.workspace.getConfiguration("syssur.almBridge");
  return {
    enabled: cfg.get<boolean>("enabled", true),
    allowedHosts: cfg.get<string[]>("allowedHosts", []),
    timeoutMs: cfg.get<number>("timeoutMs", 45000),
  };
}

export class SyssurPanel {
  public static currentPanel: SyssurPanel | undefined;
  private static readonly viewType = "syssur.workbench";

  private readonly panel: vscode.WebviewPanel;
  private readonly extensionUri: vscode.Uri;
  private readonly disposables: vscode.Disposable[] = [];
  private readonly lmAdapter = makeVscodeLmAdapter();
  private readonly echoSuppressor = new EchoSuppressor(1500);
  private readonly activeLmRequests = new Map<number, vscode.CancellationTokenSource>();
  private workspaceSyncTimer: ReturnType<typeof setTimeout> | undefined;
  private lastKnownActiveFile: string | undefined;
  private readonly extensionVersion?: string;

  public static createOrShow(
    extensionUri: vscode.Uri,
    activeDocUri?: vscode.Uri,
    extensionVersion?: string
  ): void {
    const column = vscode.window.activeTextEditor?.viewColumn ?? vscode.ViewColumn.Beside;
    if (SyssurPanel.currentPanel) {
      SyssurPanel.currentPanel.panel.reveal(column);
      if (activeDocUri) {
        void SyssurPanel.currentPanel.notifyActiveFile(activeDocUri);
      }
      return;
    }

    const panel = vscode.window.createWebviewPanel(
      SyssurPanel.viewType,
      "Syssur — SysML v2",
      column,
      {
        enableScripts: true,
        retainContextWhenHidden: true,
        localResourceRoots: [vscode.Uri.joinPath(extensionUri, "media")],
      }
    );

    SyssurPanel.currentPanel = new SyssurPanel(
      panel,
      extensionUri,
      activeDocUri,
      extensionVersion
    );
  }

  public static async syncNow(): Promise<void> {
    if (SyssurPanel.currentPanel) {
      await SyssurPanel.currentPanel.pushWorkspaceChanged();
    }
  }

  private constructor(
    panel: vscode.WebviewPanel,
    extensionUri: vscode.Uri,
    initialActiveUri?: vscode.Uri,
    extensionVersion?: string
  ) {
    this.panel = panel;
    this.extensionUri = extensionUri;
    this.extensionVersion = extensionVersion;
    if (initialActiveUri && isSysmlPath(initialActiveUri.fsPath)) {
      this.lastKnownActiveFile = this.toWorkspaceRelativePath(initialActiveUri);
    }

    this.panel.webview.html = this.buildHtml(this.panel.webview);

    this.panel.onDidDispose(() => this.dispose(), null, this.disposables);

    this.panel.webview.onDidReceiveMessage(
      (raw: unknown) => {
        void this.handleWebviewMessage(raw);
      },
      null,
      this.disposables
    );

    this.disposables.push(
      vscode.window.onDidChangeActiveColorTheme(() => {
        this.postToWebview({
          type: "themeChanged",
          theme: currentThemeString(),
        });
      }),
      vscode.window.onDidChangeActiveTextEditor((editor) => {
        if (editor && isSysmlPath(editor.document.uri.fsPath)) {
          this.lastKnownActiveFile = this.toWorkspaceRelativePath(editor.document.uri);
          this.scheduleWorkspaceBroadcast();
        }
      }),
      vscode.workspace.onDidChangeTextDocument((ev) => {
        if (!isSysmlPath(ev.document.uri.fsPath)) {
          return;
        }
        const rel = this.toWorkspaceRelativePath(ev.document.uri);
        if (!rel || this.echoSuppressor.shouldSuppress(rel)) {
          return;
        }
        this.scheduleWorkspaceBroadcast();
      }),
      vscode.workspace.onDidSaveTextDocument((doc) => {
        if (!isSysmlPath(doc.uri.fsPath)) {
          return;
        }
        const rel = this.toWorkspaceRelativePath(doc.uri);
        if (!rel || this.echoSuppressor.shouldSuppress(rel)) {
          return;
        }
        this.scheduleWorkspaceBroadcast();
      }),
      vscode.workspace.onDidCreateFiles((ev) => {
        if (ev.files.some((u) => isSysmlPath(u.fsPath))) {
          this.scheduleWorkspaceBroadcast();
        }
      }),
      vscode.workspace.onDidDeleteFiles((ev) => {
        if (ev.files.some((u) => isSysmlPath(u.fsPath))) {
          this.scheduleWorkspaceBroadcast();
        }
      }),
      vscode.workspace.onDidRenameFiles(() => {
        this.scheduleWorkspaceBroadcast();
      })
    );
  }

  public async notifyActiveFile(uri: vscode.Uri): Promise<void> {
    if (!isSysmlPath(uri.fsPath)) {
      return;
    }
    this.lastKnownActiveFile = this.toWorkspaceRelativePath(uri);
    await this.pushWorkspaceChanged();
  }

  private scheduleWorkspaceBroadcast(): void {
    if (this.workspaceSyncTimer) {
      clearTimeout(this.workspaceSyncTimer);
    }
    this.workspaceSyncTimer = setTimeout(() => {
      void this.pushWorkspaceChanged();
    }, 250);
  }

  private async pushWorkspaceChanged(): Promise<void> {
    const { files, activeFile } = await this.collectWorkspaceFiles();
    this.postToWebview({
      type: "workspaceChanged",
      files,
      activeFile,
    });
  }

  private toWorkspaceRelativePath(uri: vscode.Uri): string {
    const folder = vscode.workspace.getWorkspaceFolder(uri);
    if (folder) {
      return normalizeRelPath(path.relative(folder.uri.fsPath, uri.fsPath));
    }
    return normalizeRelPath(vscode.workspace.asRelativePath(uri, false));
  }

  private resolveWorkspaceUri(relPath: string): vscode.Uri | undefined {
    const folders = vscode.workspace.workspaceFolders;
    if (!folders || folders.length === 0) {
      return undefined;
    }
    return vscode.Uri.joinPath(folders[0].uri, ...normalizeRelPath(relPath).split("/"));
  }

  private async collectWorkspaceFiles(): Promise<{
    workspaceName: string;
    files: HostFileEntry[];
    activeFile?: string;
  }> {
    const workspaceName = vscode.workspace.workspaceFolders?.[0]?.name || "VS Code Workspace";
    const uris = await vscode.workspace.findFiles(
      "**/*.{sysml,kerml}",
      "**/{node_modules,target,.git}/**"
    );

    const openDocs = new Map<string, vscode.TextDocument>();
    for (const doc of vscode.workspace.textDocuments) {
      openDocs.set(doc.uri.toString(), doc);
    }

    const entries: HostFileEntry[] = [];
    const decoder = new TextDecoder("utf-8");
    for (const uri of uris) {
      const rel = this.toWorkspaceRelativePath(uri);
      const openDoc = openDocs.get(uri.toString());
      if (openDoc) {
        entries.push({ path: rel, content: openDoc.getText() });
      } else {
        try {
          const bytes = await vscode.workspace.fs.readFile(uri);
          entries.push({ path: rel, content: decoder.decode(bytes) });
        } catch {
          // Skip unreadable files
        }
      }
    }

    // Also include untitled/dirty open .sysml buffers outside root scan
    for (const doc of vscode.workspace.textDocuments) {
      if (!isSysmlPath(doc.uri.fsPath)) {
        continue;
      }
      const rel = this.toWorkspaceRelativePath(doc.uri);
      if (!entries.some((e) => e.path === rel)) {
        entries.push({ path: rel, content: doc.getText() });
      }
    }

    entries.sort((a, b) => a.path.localeCompare(b.path));

    let activeFile = this.lastKnownActiveFile;
    const editor = vscode.window.activeTextEditor;
    if (editor && isSysmlPath(editor.document.uri.fsPath)) {
      activeFile = this.toWorkspaceRelativePath(editor.document.uri);
    }
    if (!activeFile || !entries.some((e) => e.path === activeFile)) {
      activeFile = entries[0]?.path;
    }

    return { workspaceName, files: entries, activeFile };
  }

  private async handleWebviewMessage(raw: unknown): Promise<void> {
    let msg: AppToHostMessage;
    if (typeof raw === "string") {
      try {
        msg = JSON.parse(raw) as AppToHostMessage;
      } catch {
        return;
      }
    } else if (raw && typeof raw === "object") {
      msg = raw as AppToHostMessage;
    } else {
      return;
    }

    switch (msg.type) {
      case "ready": {
        const [{ workspaceName, files, activeFile }, lmRes] = await Promise.all([
          this.collectWorkspaceFiles(),
          listCopilotModels(this.lmAdapter, getPreferredCopilotFamily()),
        ]);
        this.postToWebview({
          type: "init",
          theme: currentThemeString(),
          workspaceName,
          files,
          activeFile,
          copilotModels: lmRes.models,
          extensionVersion: this.extensionVersion,
        });
        break;
      }

      case "syncFiles": {
        await this.applySyncFilesFromApp(msg.updates, msg.deleted);
        break;
      }

      case "openFileAtSpan": {
        await this.revealFileAtSpan(msg.path, msg.byteStart, msg.byteEnd);
        break;
      }

      case "lmListModels": {
        const lmRes = await listCopilotModels(this.lmAdapter, getPreferredCopilotFamily());
        this.postToWebview({
          type: "lmModels",
          requestId: msg.requestId,
          models: lmRes.models,
          error: lmRes.error,
        });
        break;
      }

      case "lmSendTurn": {
        const cts = new vscode.CancellationTokenSource();
        this.activeLmRequests.set(msg.requestId, cts);
        try {
          const result = await sendLmTurn(
            this.lmAdapter,
            {
              requestId: msg.requestId,
              modelId: msg.modelId,
              preferredFamily: getPreferredCopilotFamily(),
              systemPrompt: msg.systemPrompt,
              messages: msg.messages,
              tools: msg.tools,
            },
            cts.token
          );
          this.postToWebview(result);
        } finally {
          cts.dispose();
          this.activeLmRequests.delete(msg.requestId);
        }
        break;
      }

      case "lmCancel": {
        const cts = this.activeLmRequests.get(msg.requestId);
        if (cts) {
          cts.cancel();
          cts.dispose();
          this.activeLmRequests.delete(msg.requestId);
        }
        break;
      }

      case "almHttpRequest": {
        const result = await executeAlmHttpRequest(msg, getAlmBridgeConfig());
        this.postToWebview(result);
        break;
      }
    }
  }

  private async applySyncFilesFromApp(
    updates: HostFileEntry[],
    deleted: string[]
  ): Promise<void> {
    const savedFiles: string[] = [];
    const encoder = new TextEncoder();
    try {
      for (const entry of updates) {
        const rel = normalizeRelPath(entry.path);
        const uri = this.resolveWorkspaceUri(rel);
        if (!uri) {
          continue;
        }
        this.echoSuppressor.mark(rel);
        const openDoc = vscode.workspace.textDocuments.find(
          (d) => d.uri.toString() === uri.toString()
        );
        if (openDoc) {
          if (openDoc.getText() !== entry.content) {
            const edit = new vscode.WorkspaceEdit();
            const lastLine = Math.max(0, openDoc.lineCount - 1);
            const fullRange = new vscode.Range(
              0,
              0,
              lastLine,
              openDoc.lineAt(lastLine).text.length
            );
            edit.replace(uri, fullRange, entry.content);
            await vscode.workspace.applyEdit(edit);
          }
          await openDoc.save();
        } else {
          const dir = vscode.Uri.file(path.dirname(uri.fsPath));
          await vscode.workspace.fs.createDirectory(dir);
          await vscode.workspace.fs.writeFile(uri, encoder.encode(entry.content));
        }
        savedFiles.push(rel);
      }

      for (const relDel of deleted || []) {
        const rel = normalizeRelPath(relDel);
        const uri = this.resolveWorkspaceUri(rel);
        if (uri) {
          this.echoSuppressor.mark(rel);
          try {
            await vscode.workspace.fs.delete(uri, { useTrash: true });
          } catch {
            // File may already be missing
          }
        }
      }

      this.postToWebview({
        type: "saveAck",
        savedFiles,
      });
    } catch (err) {
      this.postToWebview({
        type: "saveAck",
        savedFiles,
        error: err instanceof Error ? err.message : String(err),
      });
    }
  }

  private async revealFileAtSpan(
    relPath: string,
    byteStart: number,
    byteEnd: number
  ): Promise<void> {
    const uri = this.resolveWorkspaceUri(relPath);
    if (!uri) {
      return;
    }
    try {
      const doc = await vscode.workspace.openTextDocument(uri);
      const text = doc.getText();
      const startPos = byteOffsetToLineChar(text, byteStart);
      const endPos =
        byteEnd > byteStart ? byteOffsetToLineChar(text, byteEnd) : startPos;
      const range = new vscode.Range(
        new vscode.Position(startPos.line, startPos.character),
        new vscode.Position(endPos.line, endPos.character)
      );
      await vscode.window.showTextDocument(doc, {
        viewColumn: vscode.ViewColumn.One,
        preserveFocus: false,
        selection: range,
      });
    } catch {
      // Ignore if file cannot be opened
    }
  }

  private postToWebview(msg: HostToAppMessage): void {
    void this.panel.webview.postMessage(JSON.stringify(msg));
  }

  private buildHtml(webview: vscode.Webview): string {
    const mediaDir = path.join(this.extensionUri.fsPath, "media");
    let jsFile: string | undefined;
    let wasmFile: string | undefined;

    if (fs.existsSync(mediaDir)) {
      const files = fs.readdirSync(mediaDir);
      jsFile =
        files.find((f) => /^syssur[-_]app.*\.js$/i.test(f)) ||
        files.find((f) => f.endsWith(".js"));
      wasmFile =
        files.find((f) => /^syssur[-_]app.*_bg\.wasm$/i.test(f)) ||
        files.find((f) => f.endsWith(".wasm"));
    }

    const nonce = crypto.randomBytes(16).toString("hex");
    if (!jsFile || !wasmFile) {
      return `<!DOCTYPE html>
<html lang="en">
<head>
  <meta charset="UTF-8" />
  <meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline';" />
  <style>
    body { font-family: var(--vscode-font-family, sans-serif); padding: 24px; color: var(--vscode-foreground); background: var(--vscode-editor-background); }
    code { background: var(--vscode-textCodeBlock-background); padding: 2px 6px; border-radius: 4px; }
  </style>
</head>
<body>
  <h2>Syssur WebAssembly bundle not found in <code>vscode-syssur/media/</code></h2>
  <p>Run <code>trunk build crates/syssur-app/index.html --release --public-url "./"</code> and copy <code>dist/*</code> into <code>vscode-syssur/media/</code>, or install a prebuilt <code>.vsix</code> release.</p>
</body>
</html>`;
    }

    const jsUri = webview.asWebviewUri(vscode.Uri.joinPath(this.extensionUri, "media", jsFile));
    const wasmUri = webview.asWebviewUri(vscode.Uri.joinPath(this.extensionUri, "media", wasmFile));

    return `<!DOCTYPE html>
<html lang="en">
<head>
  <meta charset="UTF-8" />
  <meta name="viewport" content="width=device-width, initial-scale=1.0" />
  <meta http-equiv="Content-Security-Policy" content="default-src 'none'; connect-src ${webview.cspSource} https: http: ws: wss:; img-src ${webview.cspSource} data: blob:; style-src ${webview.cspSource} 'unsafe-inline'; script-src 'nonce-${nonce}' 'wasm-unsafe-eval'; font-src ${webview.cspSource} data:; worker-src blob: ${webview.cspSource};" />
  <title>Syssur — SysML v2 Workbench</title>
  <style>
    html, body {
      margin: 0;
      padding: 0;
      width: 100%;
      height: 100%;
      overflow: hidden;
      background: #14181e;
    }
    canvas#syssur_canvas {
      display: block;
      width: 100%;
      height: 100%;
      outline: none;
    }
  </style>
</head>
<body>
  <canvas id="syssur_canvas"></canvas>
  <script nonce="${nonce}" type="module">
    const vscode = acquireVsCodeApi();
    const earlyMessages = [];
    window.__SYSSUR_HOST__ = "vscode";
    window.__syssurVscodeBridge = {
      postMessage(raw) {
        vscode.postMessage(raw);
      }
    };
    window.__syssurDrainEarlyHostMessages = function () {
      return earlyMessages.splice(0, earlyMessages.length);
    };
    window.addEventListener("message", (event) => {
      const payload = typeof event.data === "string" ? event.data : JSON.stringify(event.data);
      if (typeof window.__syssurOnHostMessage === "function") {
        window.__syssurOnHostMessage(payload);
      } else {
        earlyMessages.push(payload);
      }
    });

    import init from "${jsUri.toString()}";
    await init({ module_or_path: "${wasmUri.toString()}" });
  </script>
</body>
</html>`;
  }

  public dispose(): void {
    SyssurPanel.currentPanel = undefined;
    if (this.workspaceSyncTimer) {
      clearTimeout(this.workspaceSyncTimer);
    }
    for (const cts of this.activeLmRequests.values()) {
      cts.cancel();
      cts.dispose();
    }
    this.activeLmRequests.clear();
    this.panel.dispose();
    while (this.disposables.length > 0) {
      const d = this.disposables.pop();
      d?.dispose();
    }
  }
}
