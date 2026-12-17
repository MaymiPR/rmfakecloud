// How each integration with a page of its own is doing, said once: the dot before its name on its page and in
// Integrations, with `title` as the dot's words. mood is "ok", "warn", "paused" or "" while it starts.

const clock = (seconds) => new Date(seconds * 1000).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });

// `o` is the answer of /ui/api/obsidian.
export function obsidianState(o) {
  const st = o.status && o.status.version ? o.status : null;
  if (o.error || (st && !st.ok)) return { mood: "warn", title: "The last sync failed" };
  if (st?.paused) return { mood: "paused", title: "Paused" };
  if (st?.waiting || st?.conflicts?.length) return { mood: "warn", title: "Waiting for you" };
  if (st) return { mood: "ok", title: "On" };
  return { mood: "", title: "Starting" };
}

// `o` is the answer of /ui/api/mods.
export function modsState(o) {
  if (o.checkError) return { mood: "warn", title: "The last check failed" };
  if (o.checkedAt) return { mood: "ok", title: "On" };
  return { mood: "", title: "Starting" };
}

// `o` is the answer of /ui/api/paprika.
export function paprikaState(o) {
  const st = o.status || {};
  const paused = st.pausedUntil * 1000 > Date.now();
  if (st.error && !paused) return { mood: "warn", title: "The last check failed" };
  if (paused) return { mood: "paused", title: `Paprika asked for a pause until ${clock(st.pausedUntil)}` };
  if (st.loaded) return { mood: "ok", title: "On" };
  return { mood: "", title: "Starting" };
}
