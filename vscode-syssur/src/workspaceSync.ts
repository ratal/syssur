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
