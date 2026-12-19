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
// Whether now is a good time for changes on a tablet, GET /ui/api/tablets/{id}/readiness: { reachable, lastSeen,
// battery: { percent, charging } | null, restarts: { count, windowMin, nextOkAt }, busy: { what } | null, goodTime,
// reason }. The server reads the tablet at most every 20 seconds and changes nothing on it.
export const readiness = (device) => apiService.tabletLink("GET", `/${encodeURIComponent(device)}/readiness`, undefined, true);
// What happened on a tablet, newest first: GET /ui/api/tablets/{id}/events?before=&limit=: [{ at, kind, title, cause,
// mood, ref? }]. `before` is the oldest `at` already shown, for the page before it.
export const events = (device, before, limit = 50) => apiService.tabletLink("GET",
  `/${encodeURIComponent(device)}/events?limit=${limit}${before ? `&before=${encodeURIComponent(before)}` : ""}`, undefined, true);

// The actions waiting on the server for a tablet (docs/usage/tablet-queue.md). `when` is back, charged or
// at:<RFC 3339 time>; an action whose press asks for a confirmation carries args.confirmed = its own name.
// POST /ui/api/tablets/{id}/queue { action, args, when } answers { id, runAt }; GET lists the entries
// [{ id, action, args, label, when, runAt, state, note, queuedAt }]; DELETE .../queue/{n} cancels one.
export const queueAction = (device, action, args, when) => apiService.tabletLink("POST", `/${encodeURIComponent(device)}/queue`, { action, args, when }, true);
export const queued = (device) => apiService.tabletLink("GET", `/${encodeURIComponent(device)}/queue`, undefined, true);
export const cancelQueued = (device, id) => apiService.tabletLink("DELETE", `/${encodeURIComponent(device)}/queue/${encodeURIComponent(id)}`, undefined, true);
