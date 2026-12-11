import type { APIResponse, Route } from '@playwright/test'

/**
 * Sends an intercepted request on with a rewritten body, and hands back the
 * server's answer in a form the harness can read (#1031).
 *
 * **Why `Accept-Encoding` is pinned to `gzip`.** `route.fetch` sends the
 * browser's own headers, and Firefox advertises `zstd`. The release stack's
 * Caddy compresses with it (`deploy/staging/Caddyfile`, `encode zstd gzip`),
 * and Playwright's fetch decodes `gzip`, `deflate` and `br` but not `zstd`, so
 * in Firefox `response.json()` was reading compressed bytes and threw
 * `SyntaxError … is not valid JSON`. Only Firefox's intercepted request
 * carried `zstd`; Chromium, Chrome and Edge did not hit it. Caddy keeps `zstd` (product owner, 2026-12-11):
 * the test is what changes, not what a real browser receives.
 *
 * Only that header changes. Every other header is the browser's, as
 * `route.fetch` sends them by default, and the response is still the one to
 * pass on with `route.fulfill({ response })`: the page gets it decoded.
 */
export async function fetchRewritten(route: Route, postData: string): Promise<APIResponse> {
  return route.fetch({
    postData,
    headers: { ...route.request().headers(), 'accept-encoding': 'gzip' },
  })
}
