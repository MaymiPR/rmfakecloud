// The tablet Overview's reads. Needs you is GET /ui/api/needs: [{ id, who, kind, title, why, fix, tabletId? }], where
// fix is { action, label, args? } or { href, label }.
import apiService from "./api.service";

export const needs = () => apiService.getJson("needs");

// An href the page follows: a path of this site only (one leading slash, no scheme, no second slash, and no space or
// control character, which a browser drops from a URL and so could make a second slash).
export const sitePath = (href) => typeof href === "string" && /^\/(?![/\\])/.test(href) && !/^\/[^?#]*:/.test(href) && !/[\s\x00-\x1f\x7f]/.test(href);

// The health check: one read-only pass over the tablet, POST /ui/api/tablets/{id}/health: { checkedAt, problems:
// [{ id, title, cause, fix }] }, where fix is { action, label, args? } or null. It changes nothing on the tablet.
export const health = (device) => apiService.tabletLink("POST", `/${encodeURIComponent(device)}/health`, undefined, true);

// Find anything by name, GET /ui/api/find?q=&limit=: [{ kind, title, sub, href }], best match first; the caller's own
// tablets, connections and documents, and for an administrator the mods. An empty query finds nothing.
export const find = (q, limit = 20) => apiService.getJson(`find?q=${encodeURIComponent(q)}&limit=${limit}`);
