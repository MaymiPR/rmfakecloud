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

// What happened on a tablet, newest first: GET /ui/api/tablets/{id}/events?before=&limit=: [{ at, kind, title, cause,
// mood, ref? }]. `before` is the oldest `at` already shown, for the page before it.
export const events = (device, before, limit = 50) => apiService.tabletLink("GET",
  `/${encodeURIComponent(device)}/events?limit=${limit}${before ? `&before=${encodeURIComponent(before)}` : ""}`, undefined, true);
