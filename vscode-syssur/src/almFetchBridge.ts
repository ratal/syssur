import type { AppToHostMessage, HostToAppMessage } from "./protocol";

export interface AlmBridgeConfig {
  enabled: boolean;
  allowedHosts: string[];
  timeoutMs: number;
}

export type AlmHttpRequestMsg = Extract<AppToHostMessage, { type: "almHttpRequest" }>;
export type AlmHttpResultMsg = Extract<HostToAppMessage, { type: "almHttpResult" }>;

function hostMatchesPattern(hostname: string, pattern: string): boolean {
  const host = hostname.trim().toLowerCase();
  const pat = pattern.trim().toLowerCase();
  if (!pat) {
    return false;
  }
  if (pat.startsWith("*.")) {
    const suffix = pat.slice(1); // ".example.com"
    return host.endsWith(suffix) && host.length > suffix.length;
  }
  return host === pat;
}

export function validateAlmUrl(
  rawUrl: string,
  config: AlmBridgeConfig
): { ok: true; url: URL } | { ok: false; error: string } {
  if (!config.enabled) {
    return {
      ok: false,
      error: "VS Code ALM HTTP bridge is disabled via setting `syssur.almBridge.enabled`.",
    };
  }
  let parsed: URL;
  try {
    parsed = new URL(rawUrl);
  } catch {
    return { ok: false, error: `Invalid ALM request URL: ${rawUrl}` };
  }
  if (parsed.protocol !== "http:" && parsed.protocol !== "https:") {
    return {
      ok: false,
      error: `Unsupported URL scheme '${parsed.protocol}'. Only http: and https: are allowed.`,
    };
  }
  if (config.allowedHosts.length > 0) {
    const allowed = config.allowedHosts.some((p) => hostMatchesPattern(parsed.hostname, p));
    if (!allowed) {
      return {
        ok: false,
        error: `Host '${parsed.hostname}' is not listed in setting 'syssur.almBridge.allowedHosts'.`,
      };
    }
  }
  return { ok: true, url: parsed };
}

export async function executeAlmHttpRequest(
  req: AlmHttpRequestMsg,
  config: AlmBridgeConfig,
  fetchImpl: typeof fetch = globalThis.fetch
): Promise<AlmHttpResultMsg> {
  const validation = validateAlmUrl(req.url, config);
  if (!validation.ok) {
    return {
      type: "almHttpResult",
      requestId: req.requestId,
      ok: false,
      status: 0,
      body: "",
      error: validation.error,
    };
  }

  try {
    const headers = new Headers();
    for (const [k, v] of req.headers || []) {
      headers.append(k, v);
    }
    const method = (req.method || "GET").toUpperCase();
    const timeoutMs = Math.max(1000, config.timeoutMs || 45000);
    const resp = await fetchImpl(validation.url.toString(), {
      method,
      headers,
      body: method === "GET" || method === "HEAD" ? undefined : req.body,
      signal: AbortSignal.timeout(timeoutMs),
    });
    const body = await resp.text();
    const contentType = resp.headers.get("content-type") ?? undefined;
    return {
      type: "almHttpResult",
      requestId: req.requestId,
      ok: true,
      status: resp.status,
      body,
      contentType,
    };
  } catch (err) {
    return {
      type: "almHttpResult",
      requestId: req.requestId,
      ok: false,
      status: 0,
      body: "",
      error: err instanceof Error ? err.message : String(err),
    };
  }
}
