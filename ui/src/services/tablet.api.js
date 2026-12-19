// The tablet Overview's reads. Needs you is GET /ui/api/needs: [{ id, who, kind, title, why, fix, tabletId? }], where
// fix is { action, label, args? } or { href, label }.
import apiService from "./api.service";

export const needs = () => apiService.getJson("needs");

// An href the page follows: a path of this site only (one leading slash, no scheme, no second slash, and no space or
// control character, which a browser drops from a URL and so could make a second slash).
export const sitePath = (href) => typeof href === "string" && /^\/(?![/\\])/.test(href) && !/^\/[^?#]*:/.test(href) && !/[\s\x00-\x1f\x7f]/.test(href);
