import type { AppToHostMessage, HostToAppMessage } from "./protocol";

export interface AlmBridgeConfig {
  enabled: boolean;
  allowedHosts: string[];
  timeoutMs: number;
}

export type AlmHttpRequestMsg = Extract<AppToHostMessage, { type: "almHttpRequest" }>;
export type AlmHttpResultMsg = Extract<HostToAppMessage, { type: "almHttpResult" }>;
const MAX_ALM_REDIRECTS = 5;
const MAX_ALM_RESPONSE_BYTES = 16 * 1024 * 1024;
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
  if (parsed.username || parsed.password) {
    return {
      ok: false,
      error: "ALM request URLs must not contain credentials.",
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
  } else if (!isLocalHostname(parsed.hostname)) {
    return {
      ok: false,
      error: `Host '${parsed.hostname}' is public; list it explicitly in 'syssur.almBridge.allowedHosts'.`,
    };
  }
  return { ok: true, url: parsed };
}

function isLocalHostname(rawHostname: string): boolean {
  const hostname = rawHostname.toLowerCase().replace(/^\[|\]$/g, "");
  if (
    hostname === "localhost" ||
    hostname.endsWith(".localhost") ||
    hostname.endsWith(".local")
  ) {
    return true;
  }

  const ipv4 = hostname.split(".");
  if (ipv4.length === 4 && ipv4.every((part) => /^\d+$/.test(part))) {
    const octets = ipv4.map(Number);
    if (octets.every((part) => Number.isInteger(part) && part >= 0 && part <= 255)) {
      return (
        octets[0] === 0 ||
        octets[0] === 10 ||
        octets[0] === 127 ||
        (octets[0] === 169 && octets[1] === 254) ||
        (octets[0] === 172 && octets[1] >= 16 && octets[1] <= 31) ||
        (octets[0] === 192 && octets[1] === 168)
      );
    }
  }
  return (
    hostname === "::1" ||
    (hostname.includes(":") && hostname.startsWith("fc")) ||
    (hostname.includes(":") && hostname.startsWith("fd")) ||
    /^fe[89ab]:/i.test(hostname)
  );
}

function validateAlmRequestLimits(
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
  let total = 0;
  for (const [rawName, rawValue] of headers) {
    const name = rawName.trim().toLowerCase();
    const nameBytes = new TextEncoder().encode(rawName.trim()).byteLength;
    const valueBytes = new TextEncoder().encode(rawValue).byteLength;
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
    total += nameBytes + valueBytes;
  }
  if (total > MAX_ALM_TOTAL_HEADER_BYTES) {
    return `ALM request headers exceed ${MAX_ALM_TOTAL_HEADER_BYTES} bytes.`;
  }
  if (
    body !== undefined &&
    new TextEncoder().encode(body).byteLength > MAX_ALM_REQUEST_BODY_BYTES
  ) {
    return `ALM request body exceeds ${MAX_ALM_REQUEST_BODY_BYTES} bytes.`;
  }
  return undefined;
}

async function readBoundedText(response: Response): Promise<string> {
  const declared = Number(response.headers.get("content-length"));
  if (Number.isFinite(declared) && declared > MAX_ALM_RESPONSE_BYTES) {
    throw new Error(`ALM response exceeds ${MAX_ALM_RESPONSE_BYTES} bytes.`);
  }
  if (!response.body) {
    return "";
  }
  const reader = response.body.getReader();
  const decoder = new TextDecoder();
  let total = 0;
  let text = "";
  while (true) {
    const { done, value } = await reader.read();
    if (done) {
      break;
    }
    total += value.byteLength;
    if (total > MAX_ALM_RESPONSE_BYTES) {
      await reader.cancel();
      throw new Error(`ALM response exceeds ${MAX_ALM_RESPONSE_BYTES} bytes.`);
    }
    text += decoder.decode(value, { stream: true });
  }
  return text + decoder.decode();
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
    const requestError = validateAlmRequestLimits(req.method, req.headers, req.body);
    if (requestError) {
      throw new Error(requestError);
    }
    const headers = new Headers();
    for (const [k, v] of req.headers) {
      headers.append(k, v);
    }
    let method = req.method.toUpperCase();
    let requestBody = method === "GET" || method === "HEAD" ? undefined : req.body;
    const timeoutMs = Math.min(300_000, Math.max(1000, config.timeoutMs || 45_000));
    const signal = AbortSignal.timeout(timeoutMs);
    let url = validation.url;
    let resp: Response | undefined;
    for (let redirect = 0; redirect <= MAX_ALM_REDIRECTS; redirect += 1) {
      resp = await fetchImpl(url.toString(), {
        method,
        headers,
        body: requestBody,
        redirect: "manual",
        signal,
      });
      if (![301, 302, 303, 307, 308].includes(resp.status)) {
        break;
      }
      const location = resp.headers.get("location");
      if (!location) {
        throw new Error(`ALM redirect response is missing a Location header.`);
      }
      if (redirect === MAX_ALM_REDIRECTS) {
        throw new Error(`ALM request exceeded ${MAX_ALM_REDIRECTS} redirects.`);
      }
      const next = validateAlmUrl(new URL(location, url).toString(), config);
      if (!next.ok) {
        throw new Error(`ALM redirect rejected: ${next.error}`);
      }
      if (resp.body) {
        await resp.body.cancel();
      }
      if (url.origin !== next.url.origin) {
        throw new Error(
          `ALM cross-origin redirect from '${url.origin}' to '${next.url.origin}' is not permitted.`
        );
      }
      url = next.url;
      if (
        ((resp.status === 301 || resp.status === 302) && method === "POST") ||
        (resp.status === 303 && method !== "GET" && method !== "HEAD")
      ) {
        method = "GET";
        requestBody = undefined;
      }
    }
    if (!resp) {
      throw new Error("ALM request produced no response.");
    }
    const body = await readBoundedText(resp);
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
