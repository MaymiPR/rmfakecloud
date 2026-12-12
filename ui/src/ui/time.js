// "3 minutes ago" in the browser's language.
const units = [["year", 31536000], ["month", 2592000], ["day", 86400], ["hour", 3600], ["minute", 60]];
const rel = new Intl.RelativeTimeFormat(undefined, { numeric: "auto" });

export function ago(t) {
  const then = new Date(t).getTime();
  if (!t || Number.isNaN(then)) return "";
  const secs = Math.round((then - Date.now()) / 1000);
  for (const [unit, size] of units) {
    if (Math.abs(secs) >= size) return rel.format(Math.round(secs / size), unit);
  }
  return "just now";
}

export const fullDate = (t) => (t ? new Date(t).toLocaleString() : "");

export function size(bytes) {
  if (!bytes) return "";
  const names = ["B", "KB", "MB", "GB"];
  const i = Math.min(names.length - 1, Math.floor(Math.log(bytes) / Math.log(1024)));
  const n = bytes / Math.pow(1024, i);
  return `${n >= 10 || i === 0 ? Math.round(n) : n.toFixed(1)} ${names[i]}`;
}
