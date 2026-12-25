import * as vscode from "vscode";
import { HostFileEntry } from "./protocol";
import { isSysmlPath, mapWithConcurrency, normalizeRelPath } from "./workspaceSync";

interface WorkspaceScanConfig {
  maxFiles: number;
  maxFileBytes: number;
  maxTotalBytes: number;
  readConcurrency: number;
}

type WorkspaceReadResult =
  | { ok: true; entry: HostFileEntry; byteLength: number }
  | {
      ok: false;
      kind: "read" | "too-large" | "file-limit" | "total-limit";
      path: string;
      error: string;
    };

interface CachedWorkspaceFile {
  entry: HostFileEntry;
  byteLength: number;
}

export interface WorkspaceSnapshot {
  workspaceName: string;
  files: HostFileEntry[];
  activeFile?: string;
}

export interface WorkspaceFileChanges {
  updates: HostFileEntry[];
  deleted: string[];
  activeFile?: string;
}

function getWorkspaceScanConfig(): WorkspaceScanConfig {
  const cfg = vscode.workspace.getConfiguration("syssur.workspace");
  const positiveInteger = (name: string, fallback: number, maximum: number): number => {
    const configured = cfg.get<number>(name, fallback);
    return Number.isInteger(configured) && configured > 0
      ? Math.min(configured, maximum)
      : fallback;
  };
  return {
    maxFiles: positiveInteger("maxFiles", 10_000, 50_000),
    maxFileBytes: positiveInteger("maxFileBytes", 8 * 1024 * 1024, 128 * 1024 * 1024),
    maxTotalBytes: positiveInteger("maxTotalBytes", 256 * 1024 * 1024, 1024 * 1024 * 1024),
    readConcurrency: positiveInteger("readConcurrency", 8, 32),
  };
}

export class WorkspaceFileScanner {
  private cachedFiles: Map<string, CachedWorkspaceFile> | undefined;
  private lastScanWarning: string | undefined;

  constructor(private readonly toWorkspaceRelativePath: (uri: vscode.Uri) => string) {}

  public hasSnapshot(): boolean {
    return this.cachedFiles !== undefined;
  }

  public contains(path: string, content: string): boolean {
    return this.cachedFiles?.get(normalizeRelPath(path))?.entry.content === content;
  }

  public async collect(
    refresh: boolean,
    lastKnownActiveFile: string | undefined
  ): Promise<WorkspaceSnapshot> {
    const folders = vscode.workspace.workspaceFolders ?? [];
    const workspaceName =
      folders.length === 1 ? folders[0].name : folders.length > 1 ? "VS Code Workspace" : "VS Code";
    const config = getWorkspaceScanConfig();
    const needsFullScan = refresh || !this.cachedFiles;
    const openEntries = this.collectOpenFiles();
    const entriesByPath = new Map<string, CachedWorkspaceFile>();
    let totalBytes = 0;
    let skippedFileCount = 0;
    let skippedTotalBytes = 0;
    let skippedPerFileBytes = 0;
    const diskResults: WorkspaceReadResult[] = [];
    let scanReachedFileLimit = false;

    const addCandidate = (candidate: CachedWorkspaceFile): void => {
      if (entriesByPath.has(candidate.entry.path)) {
        return;
      }
      if (candidate.byteLength > config.maxFileBytes) {
        skippedPerFileBytes += 1;
        return;
      }
      if (entriesByPath.size >= config.maxFiles) {
        skippedFileCount += 1;
        return;
      }
      if (totalBytes + candidate.byteLength > config.maxTotalBytes) {
        skippedTotalBytes += 1;
        return;
      }
      entriesByPath.set(candidate.entry.path, candidate);
      totalBytes += candidate.byteLength;
    };

    for (const candidate of openEntries) {
      addCandidate(candidate);
    }

    if (needsFullScan) {
      const openUris = new Set(
        vscode.workspace.textDocuments
          .filter((doc) => isSysmlPath(doc.uri.fsPath))
          .map((doc) => doc.uri.toString())
      );
      const uris = await vscode.workspace.findFiles(
        "**/*.{sysml,kerml}",
        "**/{node_modules,target,.git}/**",
        config.maxFiles
      );
      scanReachedFileLimit = uris.length >= config.maxFiles;
      let reservedFiles = entriesByPath.size;
      let reservedBytes = totalBytes;
      diskResults.push(
        ...(await mapWithConcurrency(
          uris.filter((uri) => !openUris.has(uri.toString())),
          config.readConcurrency,
          async (uri): Promise<WorkspaceReadResult> => {
            const rel = this.toWorkspaceRelativePath(uri);
            try {
              const stat = await vscode.workspace.fs.stat(uri);
              if (stat.size > config.maxFileBytes) {
                return {
                  ok: false,
                  kind: "too-large",
                  path: rel,
                  error: `${stat.size} bytes exceeds ${config.maxFileBytes}`,
                };
              }
              if (reservedFiles >= config.maxFiles) {
                return {
                  ok: false,
                  kind: "file-limit",
                  path: rel,
                  error: `workspace file limit ${config.maxFiles} reached`,
                };
              }
              if (reservedBytes + stat.size > config.maxTotalBytes) {
                return {
                  ok: false,
                  kind: "total-limit",
                  path: rel,
                  error: `${stat.size} bytes exceeds the remaining total byte budget`,
                };
              }

              reservedFiles += 1;
              reservedBytes += stat.size;
              let bytes: Uint8Array;
              try {
                bytes = await vscode.workspace.fs.readFile(uri);
              } catch (error) {
                reservedFiles -= 1;
                reservedBytes -= stat.size;
                throw error;
              }
              if (
                bytes.byteLength > config.maxFileBytes ||
                reservedBytes - stat.size + bytes.byteLength > config.maxTotalBytes
              ) {
                reservedFiles -= 1;
                reservedBytes -= stat.size;
                return {
                  ok: false,
                  kind:
                    bytes.byteLength > config.maxFileBytes ? "too-large" : "total-limit",
                  path: rel,
                  error: `${bytes.byteLength} bytes exceeds the configured file budget`,
                };
              }
              reservedBytes += bytes.byteLength - stat.size;
              return {
                ok: true,
                entry: { path: rel, content: new TextDecoder("utf-8").decode(bytes) },
                byteLength: bytes.byteLength,
              };
            } catch (error) {
              return {
                ok: false,
                kind: "read",
                path: rel,
                error: error instanceof Error ? error.message : String(error),
              };
            }
          }
        ))
      );
      for (const result of diskResults) {
        if (result.ok) {
          addCandidate(result);
        } else if (result.kind === "file-limit") {
          skippedFileCount += 1;
        } else if (result.kind === "total-limit") {
          skippedTotalBytes += 1;
        } else if (result.kind === "too-large") {
          skippedPerFileBytes += 1;
        }
      }
    } else if (this.cachedFiles) {
      for (const cached of this.cachedFiles.values()) {
        addCandidate(cached);
      }
    }

    const cachedEntries = [...entriesByPath.values()].sort((left, right) =>
      left.entry.path.localeCompare(right.entry.path)
    );
    this.cachedFiles = new Map(
      cachedEntries.map(({ entry, byteLength }) => [entry.path, { entry, byteLength }])
    );
    const files = cachedEntries.map(({ entry }) => entry);
    const readFailures = diskResults.filter((result) => !result.ok && result.kind === "read");
    this.reportScanWarnings({
      fileCount: skippedFileCount,
      fileLimitReached: scanReachedFileLimit,
      perFileBytes: skippedPerFileBytes,
      totalBytes: skippedTotalBytes,
      readFailures,
    });

    let activeFile = lastKnownActiveFile;
    const editor = vscode.window.activeTextEditor;
    if (editor && isSysmlPath(editor.document.uri.fsPath)) {
      activeFile = this.toWorkspaceRelativePath(editor.document.uri);
    }
    if (!activeFile || !this.cachedFiles.has(activeFile)) {
      activeFile = files[0]?.path;
    }

    return { workspaceName, files, activeFile };
  }

  public applyUpdates(
    updates: HostFileEntry[],
    deleted: string[],
    lastKnownActiveFile: string | undefined
  ): WorkspaceFileChanges {
    const accepted = this.cacheUpdates(updates, deleted);
    const activeFile = this.activeFile(lastKnownActiveFile);
    return { updates: accepted.updates, deleted: accepted.deleted, activeFile };
  }

  private cacheUpdates(
    updates: HostFileEntry[],
    deleted: string[]
  ): Pick<WorkspaceFileChanges, "updates" | "deleted"> {
    if (!this.cachedFiles) {
      return {
        updates: [],
        deleted: [...new Set(deleted.map(normalizeRelPath))],
      };
    }

    const config = getWorkspaceScanConfig();
    const entries = new Map(this.cachedFiles);
    const removed = new Set(deleted.map(normalizeRelPath));
    let totalBytes = 0;
    for (const cached of entries.values()) {
      totalBytes += cached.byteLength;
    }
    for (const path of removed) {
      const previous = entries.get(path);
      if (previous) {
        totalBytes -= previous.byteLength;
      }
      entries.delete(path);
    }

    const acceptedUpdates: HostFileEntry[] = [];
    let fileLimitSkips = 0;
    let perFileSkips = 0;
    let totalLimitSkips = 0;
    for (const update of updates) {
      const path = normalizeRelPath(update.path);
      const entry = { path, content: update.content };
      const byteLength = this.utf8ByteLength(entry.content);
      const previous = entries.get(path);
      const withoutPrevious = totalBytes - (previous?.byteLength ?? 0);
      if (byteLength > config.maxFileBytes) {
        perFileSkips += 1;
      } else if (!previous && entries.size >= config.maxFiles) {
        fileLimitSkips += 1;
      } else if (withoutPrevious + byteLength > config.maxTotalBytes) {
        totalLimitSkips += 1;
      } else {
        entries.set(path, { entry, byteLength });
        totalBytes = withoutPrevious + byteLength;
        removed.delete(path);
        acceptedUpdates.push(entry);
        continue;
      }
      if (previous) {
        totalBytes = withoutPrevious;
        entries.delete(path);
      }
      removed.add(path);
    }
    this.cachedFiles = new Map(
      [...entries.entries()].sort(([left], [right]) => left.localeCompare(right))
    );
    this.reportScanWarnings({
      fileCount: fileLimitSkips,
      fileLimitReached: false,
      perFileBytes: perFileSkips,
      totalBytes: totalLimitSkips,
      readFailures: [],
    });
    return { updates: acceptedUpdates, deleted: [...removed] };
  }

  public activeFile(lastKnownActiveFile: string | undefined): string | undefined {
    let activeFile = lastKnownActiveFile;
    const editor = vscode.window.activeTextEditor;
    if (editor && isSysmlPath(editor.document.uri.fsPath)) {
      activeFile = this.toWorkspaceRelativePath(editor.document.uri);
    }
    if (!activeFile || !this.cachedFiles?.has(activeFile)) {
      activeFile = this.cachedFiles?.keys().next().value;
    }
    return activeFile;
  }

  private collectOpenFiles(): CachedWorkspaceFile[] {
    const activeUri = vscode.window.activeTextEditor?.document.uri.toString();
    const openDocs = vscode.workspace.textDocuments
      .filter((doc) => isSysmlPath(doc.uri.fsPath))
      .sort((left, right) => {
        if (left.uri.toString() === activeUri) {
          return -1;
        }
        if (right.uri.toString() === activeUri) {
          return 1;
        }
        return 0;
      });
    return openDocs.map((doc) => {
      const content = doc.getText();
      return {
        entry: { path: this.toWorkspaceRelativePath(doc.uri), content },
        byteLength: this.utf8ByteLength(content),
      };
    });
  }

  private utf8ByteLength(value: string): number {
    return new TextEncoder().encode(value).byteLength;
  }

  private reportScanWarnings(warnings: {
    fileCount: number;
    fileLimitReached: boolean;
    perFileBytes: number;
    totalBytes: number;
    readFailures: WorkspaceReadResult[];
  }): void {
    const parts: string[] = [];
    if (warnings.fileCount > 0) {
      parts.push(`${warnings.fileCount} file-limit omission(s)`);
    }
    if (warnings.fileLimitReached) {
      parts.push("the workspace file limit was reached");
    }
    if (warnings.perFileBytes > 0) {
      parts.push(`${warnings.perFileBytes} oversized file(s)`);
    }
    if (warnings.totalBytes > 0) {
      parts.push(`${warnings.totalBytes} total-size omission(s)`);
    }
    if (warnings.readFailures.length > 0) {
      parts.push(`${warnings.readFailures.length} unreadable file(s)`);
    }
    if (parts.length === 0) {
      this.lastScanWarning = undefined;
      return;
    }

    const signature = parts.join("|");
    if (signature === this.lastScanWarning) {
      return;
    }
    this.lastScanWarning = signature;
    const examples = warnings.readFailures
      .flatMap((result) => (!result.ok ? [`${result.path}: ${result.error}`] : []))
      .slice(0, 3);
    console.warn("Syssur workspace scan skipped content", {
      summary: parts,
      examples,
    });
    void vscode.window.showWarningMessage(
      `Syssur skipped ${parts.join(", ")}. Adjust the syssur.workspace limits if needed.`
    );
  }
}
