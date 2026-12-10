import * as vscode from "vscode";
import { SyssurPanel } from "./syssurPanel";

export function activate(context: vscode.ExtensionContext): void {
  const pkg = context.extension.packageJSON as { version?: string } | undefined;
  const extensionVersion = typeof pkg?.version === "string" ? pkg.version : undefined;

  context.subscriptions.push(
    vscode.commands.registerCommand("syssur.openWorkbench", () => {
      SyssurPanel.createOrShow(
        context.extensionUri,
        vscode.window.activeTextEditor?.document.uri,
        extensionVersion
      );
    }),
    vscode.commands.registerCommand("syssur.openActiveFile", (resourceUri?: vscode.Uri) => {
      const targetUri = resourceUri ?? vscode.window.activeTextEditor?.document.uri;
      SyssurPanel.createOrShow(context.extensionUri, targetUri, extensionVersion);
    }),
    vscode.commands.registerCommand("syssur.syncWorkspace", async () => {
      await SyssurPanel.syncNow();
    })
  );
}

export function deactivate(): void {
  SyssurPanel.currentPanel?.dispose();
}
