// The tablet Overview's reads. Needs you is GET /ui/api/needs: [{ id, who, kind, title, why, fix, tabletId? }], where
// fix is { action, label, args? } or { href, label }.
import apiService from "./api.service";

export const needs = () => apiService.getJson("needs");

// An href the page follows: a path of this site only (one leading slash, no scheme, no second slash).
export const sitePath = (href) => typeof href === "string" && /^\/(?![/\\])/.test(href) && !/^\/[^?#]*:/.test(href);
