const HOST_PATTERN = /^(\*\.)?[a-z0-9]([a-z0-9.-]*[a-z0-9])?$/i;

/**
 * Builds the workbench Content-Security-Policy.
 *
 * TLS endpoints are unrestricted because users choose their own collaboration server, ALM
 * and LLM provider. Plain-text connections are limited to this machine and to
 * `insecureHosts`. Entries that are not bare hostnames are ignored, so a setting cannot
 * inject further directives.
 */
export function buildWorkbenchCsp(
  cspSource: string,
  nonce: string,
  insecureHosts: readonly string[] = []
): string {
  const plainText = ["localhost", "127.0.0.1", ...insecureHosts.map((host) => host.trim())]
    .filter((host) => HOST_PATTERN.test(host))
    .flatMap((host) => [`http://${host}:*`, `ws://${host}:*`]);
  return [
    "default-src 'none'",
    `connect-src ${[cspSource, "https:", "wss:", ...plainText].join(" ")}`,
    `img-src ${cspSource} data: blob:`,
    `style-src ${cspSource} 'nonce-${nonce}'`,
    // eframe positions its overlay elements through `style` attributes.
    "style-src-attr 'unsafe-inline'",
    `script-src 'nonce-${nonce}' 'wasm-unsafe-eval'`,
    `font-src ${cspSource} data:`,
    `worker-src blob: ${cspSource}`,
  ].join("; ");
}
