export interface LineCharPosition {
  line: number;
  character: number;
}

export function isSysmlPath(filePath: string): boolean {
  const lower = filePath.trim().toLowerCase();
  return lower.endsWith(".sysml") || lower.endsWith(".kerml");
}

/**
 * Converts a UTF-8 byte offset (used by Syssur Rust AST spans) to a zero-based
 * VS Code `{ line, character }` position where `character` counts UTF-16 code units.
 */
export function byteOffsetToLineChar(text: string, byteOffset: number): LineCharPosition {
  if (byteOffset <= 0 || text.length === 0) {
    return { line: 0, character: 0 };
  }
  let bytesSoFar = 0;
  let line = 0;
  let character = 0;

  for (const ch of text) {
    if (bytesSoFar >= byteOffset) {
      break;
    }
    const cp = ch.codePointAt(0) ?? 0;
    const utf8Len = cp <= 0x7f ? 1 : cp <= 0x7ff ? 2 : cp <= 0xffff ? 3 : 4;
    if (bytesSoFar + utf8Len > byteOffset) {
      break;
    }
    bytesSoFar += utf8Len;
    if (ch === "\n") {
      line += 1;
      character = 0;
    } else {
      character += ch.length;
    }
  }

  return { line, character };
}

/**
 * Prevents filesystem / text-document watcher echo loops for a short TTL after
 * Syssur pushes `syncFiles` edits into VS Code workspace files.
 */
export class EchoSuppressor {
  private readonly expiries = new Map<string, number>();
  private readonly ttlMs: number;
  private readonly nowFn: () => number;

  constructor(ttlMs = 1500, nowFn: () => number = () => Date.now()) {
    this.ttlMs = ttlMs;
    this.nowFn = nowFn;
  }

  mark(relativePath: string): void {
    const key = normalizeRelPath(relativePath);
    this.expiries.set(key, this.nowFn() + this.ttlMs);
  }

  shouldSuppress(relativePath: string): boolean {
    const key = normalizeRelPath(relativePath);
    const until = this.expiries.get(key);
    if (until === undefined) {
      return false;
    }
    if (this.nowFn() <= until) {
      return true;
    }
    this.expiries.delete(key);
    return false;
  }
}

export function normalizeRelPath(relPath: string): string {
  return relPath.replaceAll("\\", "/").replace(/^\.\//, "");
}

export function safeWorkspaceRelativePath(relPath: string): string | undefined {
  const normalized = normalizeRelPath(relPath);
  if (
    normalized.length === 0 ||
    normalized.startsWith("/") ||
    /^[A-Za-z]:\//.test(normalized)
  ) {
    return undefined;
  }
  const components = normalized.split("/");
  if (components.some((component) => !component || component === "." || component === "..")) {
    return undefined;
  }
  return components.join("/");
}

export function qualifyWorkspaceRelativePath(
  folderName: string,
  relativePath: string,
  multiRoot: boolean
): string {
  const normalized = normalizeRelPath(relativePath);
  return multiRoot ? `${folderName}/${normalized}` : normalized;
}

export function splitWorkspaceRelativePath(
  relativePath: string,
  folderNames: readonly string[]
): { folderName: string; relativePath: string } | undefined {
  const normalized = safeWorkspaceRelativePath(relativePath);
  if (!normalized) {
    return undefined;
  }
  if (folderNames.length === 0) {
    return undefined;
  }
  if (folderNames.length === 1) {
    return { folderName: folderNames[0], relativePath: normalized };
  }
  for (const folderName of folderNames) {
    const prefix = `${folderName}/`;
    if (normalized.startsWith(prefix)) {
      return {
        folderName,
        relativePath: normalized.slice(prefix.length),
      };
    }
  }
  return undefined;
}

export async function mapWithConcurrency<T, R>(
  items: readonly T[],
  concurrency: number,
  mapper: (item: T, index: number) => Promise<R>
): Promise<R[]> {
  if (!Number.isInteger(concurrency) || concurrency < 1) {
    throw new RangeError("concurrency must be a positive integer");
  }

  const results = new Array<R>(items.length);
  let nextIndex = 0;
  const workerCount = Math.min(concurrency, items.length);
  const workers = Array.from({ length: workerCount }, async () => {
    while (nextIndex < items.length) {
      const index = nextIndex;
      nextIndex += 1;
      results[index] = await mapper(items[index], index);
    }
  });
  await Promise.all(workers);
  return results;
}
