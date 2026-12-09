import * as vscode from "vscode";
import { SyssurPanel } from "./syssurPanel";

export function activate(context: vscode.ExtensionContext): void {
  context.subscriptions.push(
    vscode.commands.registerCommand("syssur.openWorkbench", () => {
      SyssurPanel.createOrShow(
        context.extensionUri,
        vscode.window.activeTextEditor?.document.uri
      );
    }),
    vscode.commands.registerCommand("syssur.openActiveFile", (resourceUri?: vscode.Uri) => {
      const targetUri = resourceUri ?? vscode.window.activeTextEditor?.document.uri;
      SyssurPanel.createOrShow(context.extensionUri, targetUri);
    }),
    vscode.commands.registerCommand("syssur.syncWorkspace", async () => {
      await SyssurPanel.syncNow();
    })
  );
}

export function deactivate(): void {
  SyssurPanel.currentPanel?.dispose();
}
