import * as crypto from "crypto";
import * as fs from "fs";
import * as path from "path";
import * as vscode from "vscode";

import { buildWorkbenchCsp } from "./webviewCsp";

function missingBundleHtml(nonce: string): string {
  return `<!DOCTYPE html>
<html lang="en">
<head>
  <meta charset="UTF-8" />
  <meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'nonce-${nonce}';" />
  <style nonce="${nonce}">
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

/**
 * Builds the workbench document and resolves the extension's WASM assets.
 *
 * The panel lifecycle owns when this runs; CSP and bootstrap details stay in this module.
 */
export function buildWorkbenchHtml(
  webview: vscode.Webview,
  extensionUri: vscode.Uri,
  insecureHosts: readonly string[]
): string {
  const mediaDir = path.join(extensionUri.fsPath, "media");
  let jsFile: string | undefined;
  let wasmFile: string | undefined;
  if (fs.existsSync(mediaDir)) {
    const files = fs.readdirSync(mediaDir);
    jsFile =
      files.find((file) => /^syssur[-_]app.*\.js$/i.test(file)) ||
      files.find((file) => file.endsWith(".js"));
    wasmFile =
      files.find((file) => /^syssur[-_]app.*_bg\.wasm$/i.test(file)) ||
      files.find((file) => file.endsWith(".wasm"));
  }

  const nonce = crypto.randomBytes(16).toString("hex");
  if (!jsFile || !wasmFile) {
    return missingBundleHtml(nonce);
  }

  const jsUri = webview.asWebviewUri(vscode.Uri.joinPath(extensionUri, "media", jsFile));
  const wasmUri = webview.asWebviewUri(vscode.Uri.joinPath(extensionUri, "media", wasmFile));
  const csp = buildWorkbenchCsp(webview.cspSource, nonce, insecureHosts);

  return `<!DOCTYPE html>
<html lang="en">
<head>
  <meta charset="UTF-8" />
  <meta name="viewport" content="width=device-width, initial-scale=1.0" />
  <meta http-equiv="Content-Security-Policy" content="${csp}" />
  <title>Syssur — SysML v2 Workbench</title>
  <style nonce="${nonce}">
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
