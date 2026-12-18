/* rmfakecloud, round three: the core of the prototype. Icons, small builders, state, routing, the action pattern,
   dialogs, toasts and quick jump. Screens live in screens-*.js. Placeholders only, nothing is saved. */

/* ---------- icons: one set, 24 grid, 1.75 stroke, round joins ---------- */
const ICONS = {
  tablet: '<rect x="5" y="2.5" width="14" height="19" rx="2"/><path d="M10 18h4"/>',
  files: '<path d="M3 6a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v9a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z"/>',
  plug: '<path d="M9 2v5M15 2v5M6 7h12v4a6 6 0 0 1-12 0zM12 17v5"/>',
  gear: '<circle cx="12" cy="12" r="3"/><path d="M12 2v3M12 19v3M4.9 4.9l2.1 2.1M17 17l2.1 2.1M2 12h3M19 12h3M4.9 19.1L7 17M17 7l2.1-2.1"/>',
  cloud: '<path d="M7 18a5 5 0 1 1 1-9.9A6 6 0 0 1 19 10a4 4 0 0 1-1 8z"/>',
  archive: '<rect x="3" y="4" width="18" height="4" rx="1"/><path d="M5 8v10a2 2 0 0 0 2 2h10a2 2 0 0 0 2-2V8M10 12h4"/>',
  disk: '<rect x="3" y="4" width="18" height="16" rx="2"/><path d="M3 14h18M7 17h.01"/>',
  box: '<path d="M3 7l9-4 9 4-9 4zM3 7v10l9 4 9-4V7M12 11v10"/>',
  wrench: '<path d="M14.7 6.3a4 4 0 0 0-5.4 5.4L3 18l3 3 6.3-6.3a4 4 0 0 0 5.4-5.4l-2.6 2.6-2.4-2.4z"/>',
  chev: '<path d="M9 6l6 6-6 6"/>',
  search: '<circle cx="11" cy="11" r="7"/><path d="M20 20l-4-4"/>',
  plus: '<path d="M12 5v14M5 12h14"/>',
  x: '<path d="M6 6l12 12M18 6L6 18"/>',
  check: '<path d="M5 12.5l4.5 4.5L19 7.5"/>',
  alert: '<path d="M12 3l10 18H2zM12 10v4M12 17.5h.01"/>',
  info: '<circle cx="12" cy="12" r="9"/><path d="M12 11v6M12 7.5h.01"/>',
  clock: '<circle cx="12" cy="12" r="9"/><path d="M12 7v5l3 2"/>',
  battery: '<rect x="2.5" y="7" width="17" height="10" rx="2"/><path d="M22 11v2M6 10v4M9.5 10v4"/>',
  moon: '<path d="M20 14.5A8 8 0 0 1 9.5 4a8 8 0 1 0 10.5 10.5z"/>',
  sun: '<circle cx="12" cy="12" r="4"/><path d="M12 2v2M12 20v2M2 12h2M20 12h2M5 5l1.5 1.5M17.5 17.5L19 19M5 19l1.5-1.5M17.5 6.5L19 5"/>',
  refresh: '<path d="M20 11a8 8 0 1 0-2.3 5.7M20 4v7h-7"/>',
  download: '<path d="M12 4v11M7 10l5 5 5-5M5 20h14"/>',
  upload: '<path d="M12 20V9M7 14l5-5 5 5M5 4h14"/>',
  power: '<path d="M12 3v9M6.3 6.3a8 8 0 1 0 11.4 0"/>',
  folder: '<path d="M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z"/>',
  note: '<path d="M6 3h9l4 4v14H6zM14 3v5h5"/>',
  pdf: '<path d="M6 3h9l4 4v14H6zM14 3v5h5M9 13h6M9 17h4"/>',
  more: '<circle cx="5" cy="12" r="1.3"/><circle cx="12" cy="12" r="1.3"/><circle cx="19" cy="12" r="1.3"/>',
  user: '<circle cx="12" cy="8" r="4"/><path d="M4 21a8 8 0 0 1 16 0"/>',
  users: '<circle cx="9" cy="8" r="3.5"/><path d="M2.5 20a6.5 6.5 0 0 1 13 0M16 4.5a3.5 3.5 0 0 1 0 7M18 14a6 6 0 0 1 3.5 6"/>',
  screen: '<rect x="3" y="4" width="18" height="12" rx="2"/><path d="M8 20h8M12 16v4"/>',
  link: '<path d="M10 14a4 4 0 0 0 5.7 0l3-3a4 4 0 0 0-5.7-5.7l-1 1M14 10a4 4 0 0 0-5.7 0l-3 3a4 4 0 0 0 5.7 5.7l1-1"/>',
  home: '<path d="M3 11l9-7 9 7v9a1 1 0 0 1-1 1h-5v-6h-6v6H4a1 1 0 0 1-1-1z"/>',
  layers: '<path d="M12 3l9 5-9 5-9-5zM3 13l9 5 9-5"/>',
  vault: '<path d="M12 2l8 5v10l-8 5-8-5V7z"/>',
  recipe: '<path d="M6 3h12v18H6zM9 8h6M9 12h6M9 16h3"/>',
  nas: '<rect x="3" y="4" width="18" height="7" rx="1.5"/><rect x="3" y="13" width="18" height="7" rx="1.5"/><path d="M7 7.5h.01M7 16.5h.01"/>',
  font: '<path d="M5 20l6-16h2l6 16M8 14h8"/>',
  grid: '<rect x="4" y="4" width="16" height="16" rx="1"/><path d="M4 10h16M4 15h16M10 4v16"/>',
  calendar: '<rect x="3" y="5" width="18" height="16" rx="2"/><path d="M3 10h18M8 3v4M16 3v4"/>',
  chat: '<path d="M4 5h16v11H9l-5 4z"/>',
  pulse: '<path d="M3 12h4l3-7 4 14 3-7h4"/>',
  shield: '<path d="M12 3l8 3v6c0 5-3.5 8-8 9-4.5-1-8-4-8-9V6z"/>',
  key: '<circle cx="8" cy="15" r="4"/><path d="M11 12l9-9M16 7l3 3"/>',
  history: '<path d="M3 12a9 9 0 1 0 3-6.7M3 4v5h5M12 8v4l3 2"/>',
  star: '<path d="M12 3l2.8 5.8 6.2.9-4.5 4.4 1 6.3L12 17.5 6.5 20.4l1-6.3L3 9.7l6.2-.9z"/>',
  sleep: '<path d="M4 18h16M7 14h4l-4 0 4-4H7M14 8h3l-3 3h3"/>',
  menu: '<path d="M4 7h16M4 12h16M4 17h16"/>',
  trash: '<path d="M4 7h16M9 7V4h6v3M6 7l1 13h10l1-13"/>',
  activity: '<path d="M3 12h4l3-7 4 14 3-7h4"/>',
  bolt: '<path d="M13 2L4 14h7l-1 8 9-12h-7z"/>',
  update: '<path d="M12 3v12M7 8l5-5 5 5M5 21h14"/>',
};
const ic = (n, c) => `<svg class="icon ${c || ""}" viewBox="0 0 24 24" aria-hidden="true">${ICONS[n] || ""}</svg>`;
const CHEV = `<svg class="chev icon" viewBox="0 0 24 24" aria-hidden="true">${ICONS.chev}</svg>`;
const esc = (s) => String(s).replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/"/g, "&quot;");
const jq = (s) => String(s).replace(/\\/g, "\\\\").replace(/'/g, "\\'");

/* ---------- builders: one function per component, so every screen uses the same parts ---------- */
const btn = (t, cls = "", on = "", attrs = "") => `<button type="button" class="btn ${cls}"${on ? ` onclick="${on}"` : ""} ${attrs}>${t}</button>`;
const link = (t, href, cls = "") => `<a class="btn ${cls}" href="${href}">${t}</a>`;
const st = (cls, t) => `<span class="status"><span class="dot ${cls}"></span>${t}</span>`;
const tag = (t, cls = "") => `<span class="tag ${cls}">${t}</span>`;
const sw = (on, label) => `<label class="switch"><input type="checkbox"${on ? " checked" : ""} aria-label="${esc(label || "Switch")}" onchange="toast(this.checked ? 'Turned on' : 'Turned off')"><span></span></label>`;
const sel = (opts, label, cls = "", on = "") => `<label class="select ${cls}">${label ? `<span class="lbl">${label}</span>` : ""}<select aria-label="${esc(label || opts[0])}"${on ? ` onchange="${on}"` : ""}>${opts.map((o) => Array.isArray(o) ? `<option value="${o[0]}">${o[1]}</option>` : `<option>${o}</option>`).join("")}</select></label>`;
const field = (label, value = "", help = "", opts = {}) => `<label class="field${opts.error ? " error" : ""}"><span>${label}</span><input class="input${opts.mono ? " mono" : ""}" ${opts.type ? `type="${opts.type}"` : ""} value="${esc(value)}" placeholder="${esc(opts.ph || "")}">${help || opts.error ? `<small>${opts.error || help}</small>` : ""}</label>`;
const search = (ph) => `<label class="search">${ic("search")}<input placeholder="${ph}" aria-label="${ph}"></label>`;
/* a row: icon, title, second line, then meta and actions on the right */
function row(t, s, right = "", o = {}) {
  const tagName = o.href ? "a" : "div";
  return `<${tagName} class="row${o.keep ? " keep" : ""}"${o.href ? ` href="${o.href}"` : ""}${o.host ? " data-host" : ""}${o.id ? ` id="${o.id}"` : ""}>
    ${o.icon ? `<span class="ri">${ic(o.icon)}</span>` : ""}
    <div class="main">${o.who ? `<div class="who">${o.who}</div>` : ""}<div class="t">${t}</div>${s ? `<div class="s">${s}</div>` : ""}</div>
    ${right ? `<div class="${o.href ? "m" : "x"}">${right}</div>` : ""}${o.href ? CHEV : ""}</${tagName}>`;
}
/* a folder row: opens in place */
const fold = (t, s, right, inside, o = {}) => `<details${o.open ? " open" : ""}><summary class="row">
    ${o.icon ? `<span class="ri">${ic(o.icon)}</span>` : ""}<div class="main"><div class="t">${t}</div>${s ? `<div class="s">${s}</div>` : ""}</div>
    ${right ? `<div class="m">${right}</div>` : ""}${CHEV}</summary><div class="inside${o.icon ? "" : " flush"}">${inside}</div></details>`;
const group = (...rows) => `<div class="group">${rows.join("")}</div>`;
const label = (t) => `<div class="label">${t}</div>`;
const notice = (cls, icon, main, right = "") => `<div class="notice ${cls}">${ic(icon)}<div class="main">${main}</div>${right}</div>`;
const empty = (icon, t, s, action = "") => `<div class="empty"><div class="big">${ic(icon, "lg")}</div><h3>${t}</h3><p>${s}</p>${action}</div>`;
const skeleton = (n = 3) => group(...Array.from({ length: n }, () => `<div class="row"><div class="main"><span class="sk w60"></span><span class="sk w40" style="margin-top:8px"></span></div></div>`));
const errorBox = (what) => group(empty("alert", `Could not read ${what}`, "The server did not answer in time. Your data is safe.", btn("Try again", "", "toast('Read again')")));
const pagehead = (t, lead, right = "") => `<div class="pagehead"><div><h1>${t}</h1>${lead ? `<p class="lead">${lead}</p>` : ""}</div>${right}</div>`;
const backlink = (t, href) => `<a class="back" href="${href}">${ic("chev")}${t}</a>`;

/* ---------- prototype state: which tablet, what state it is in, who is signed in ---------- */
const S = Object.assign({ t: "ppm", st: "normal", role: "admin" }, JSON.parse(sessionStorage.getItem("c3") || "{}"));
const q = new URLSearchParams(location.search);
if (q.get("st")) S.st = q.get("st");
if (q.get("role")) S.role = q.get("role");
if (q.has("light")) document.documentElement.dataset.theme = "light";
else if (sessionStorage.getItem("c3theme")) document.documentElement.dataset.theme = sessionStorage.getItem("c3theme");
const save = () => sessionStorage.setItem("c3", JSON.stringify(S));
const STATES = [["normal", "Normal"], ["busy", "Busy"], ["need", "Needs you"], ["away", "Away"], ["empty", "Empty"], ["loading", "Loading"], ["error", "Error"]];
function setSt(s) { S.st = s; save(); render(); }
function setRole(r) { S.role = r; save(); render(); }
function setTablet(t) { S.t = t; S.st = t === "rm2" ? "away" : "normal"; save(); closeDialog(); location.hash = "overview"; render(); }
function theme(t) { document.documentElement.dataset.theme = t; sessionStorage.setItem("c3theme", t); }
const TABLETS = { ppm: { name: "Paper Pro Move", model: "reMarkable Paper Pro Move", sw: "3.30.0.1" }, rm2: { name: "reMarkable 2", model: "reMarkable 2", sw: "3.29.1.0" } };
const T = () => TABLETS[S.t];
const admin = () => S.role === "admin";

/* ---------- routing: #page; each page knows its place in the top bar ---------- */
const ROUTES = {};
function route(id, nav, title, fn, o = {}) { ROUTES[id] = Object.assign({ nav, title, fn }, o); }
function render() {
  const id = (location.hash || "#overview").slice(1).split("?")[0];
  let r = ROUTES[id] || ROUTES.notfound;
  if (r.admin && !admin()) r = ROUTES.notallowed;
  document.title = r.title + " · rmfakecloud";
  document.getElementById("main").innerHTML = r.fn();
  document.querySelectorAll("[data-nav]").forEach((a) => a.classList.toggle("on", a.dataset.nav === r.nav));
  const n = needsList().length;
  document.querySelectorAll("[data-needcount]").forEach((b) => { b.textContent = n; b.classList.toggle("hidden", !n); });
  document.querySelectorAll(".proto [data-s]").forEach((b) => b.classList.toggle("on", b.dataset.s === S.st));
  document.querySelectorAll(".proto [data-r]").forEach((b) => b.classList.toggle("on", b.dataset.r === S.role));
  document.querySelectorAll(".proto [data-t]").forEach((b) => b.classList.toggle("on", b.dataset.t === S.t));
  if (r.after) r.after();
}
window.addEventListener("hashchange", () => { render(); window.scrollTo(0, 0); document.getElementById("main").focus({ preventScroll: true }); });

/* ---------- dialogs and toasts ---------- */
let lastFocus = null;
function dialog(html, wide) {
  lastFocus = document.activeElement;
  const s = document.getElementById("scrim");
  s.innerHTML = `<div class="dialog${wide ? " wide" : ""}" role="dialog" aria-modal="true">${html}</div>`;
  s.classList.add("open");
  const f = s.querySelector("[data-go]") || s.querySelector("input,select,button");
  if (f) f.focus();
}
function closeDialog() { const s = document.getElementById("scrim"); if (!s) return; s.classList.remove("open"); s.innerHTML = ""; if (lastFocus && lastFocus.focus) lastFocus.focus(); }
document.addEventListener("keydown", (e) => {
  if (e.key === "Escape") { closeDialog(); closeJump(); }
  if ((e.key === "k" && (e.ctrlKey || e.metaKey)) || (e.key === "/" && !/INPUT|TEXTAREA|SELECT/.test(document.activeElement.tagName))) { e.preventDefault(); openJump(); }
});
function ask(title, text, go, danger) {
  dialog(`<h3>${title}</h3><p>${text}</p><div class="actions">${btn("Cancel", "quiet", "closeDialog()")}${btn(go, danger ? "danger solid" : "primary", `closeDialog();toast('${jq(go)}: done')`, "data-go")}</div>`);
}
function toast(text, bad) {
  const host = document.getElementById("toasts");
  const t = document.createElement("div");
  t.className = "toast" + (bad ? " bad" : "");
  t.setAttribute("role", bad ? "alert" : "status");
  t.innerHTML = `<span>${text}</span>${bad ? '<button onclick="this.parentNode.remove()">Close</button>' : ""}`;
  host.appendChild(t);
  if (!bad) setTimeout(() => t.remove(), 3500);
}

/* ---------- the action pattern ----------
   Ask: the question, one line on what it does, one line on what the tablet will do.
   If the tablet cannot do it now, say when it can and offer to run it then.
   Then: progress where the button was, and a result line that stays. */
let PEND = null;
function act(el, key, over) {
  const a = Object.assign({}, ACTS[key], over || {});
  PEND = { el, a };
  if (a.confirm === false && !blocker(a)) return run(el, a);
  const b = blocker(a);
  dialog(`<h3>${a.q}</h3><p>${a.does}</p>
    <div class="what">${ic(a.restart ? "power" : "tablet")}<span>${a.tablet || "No restart"}</span></div>
    ${b ? `<div class="what warn">${ic("clock")}<span>${b.why}</span></div>` : ""}
    ${a.extra || ""}
    <div class="actions">${btn("Cancel", "quiet", "closeDialog()")}
    ${b ? btn(b.go, "primary", "closeDialog();later(PEND.el,PEND.a)", "data-go") : btn(a.go, a.danger ? "danger solid" : "primary", "closeDialog();run(PEND.el,PEND.a)", "data-go")}</div>`);
}
/* "safe to do now?": what stops the tablet from doing it, and when it can */
function blocker(a) {
  if (!a.tablet || a.offline) return null;
  if (S.st === "away") return { why: `${T().name} is asleep or away. This runs by itself when it is back.`, go: "Run when it is back", when: "when it is back" };
  if (a.restart && S.st === "need") return { why: "It restarted 5 times in 10 minutes and waits until 14:32 to stay safe. You can leave it queued.", go: "Run it at 14:32", when: "at 14:32" };
  if (a.long && S.st === "need") return { why: "Battery is at 14%. Plug it in first, or queue it for when it charges.", go: "Run when it charges", when: "when it charges" };
  return null;
}
function later(el, a) {
  const b = blocker(a);
  const host = el.closest("[data-host]") || el.closest(".row") || el.parentNode;
  host.innerHTML = `<div class="result"><span class="tick" style="background:var(--c-accent-soft);color:var(--c-accent)">${ic("clock")}</span><div class="main"><b>Queued: ${a.go.toLowerCase()} ${b.when}</b><div class="s muted">Kept on this server. Cancel it any time.</div></div>${btn("Cancel", "quiet sm", "this.closest('.result').outerHTML='<div class=&quot;result&quot;><span class=&quot;muted&quot;>Cancelled</span></div>'")}</div>`;
  toast(`Queued: runs ${b.when}`);
}
function run(el, a) {
  const host = el.closest("[data-host]") || el.closest(".row") || el.parentNode;
  const steps = a.steps || ["Working"];
  let i = 0;
  const draw = () => {
    const pct = Math.round(((i + 0.6) / steps.length) * 100);
    host.innerHTML = `<div class="progress" role="status" aria-live="polite"><div class="top"><span>${steps[i]}</span><span class="pct">${a.indet ? "" : pct + "%"}</span></div>
      <div class="bar${a.indet ? " indet" : ""}"><i style="width:${pct}%"></i></div>${a.detail || a.time ? `<div class="detail"><span>${a.detail || ""}</span><span>${a.time || ""}</span></div>` : ""}
      ${steps.length > 1 ? `<ul class="steps">${steps.map((s, k) => `<li class="${k < i ? "done" : k === i ? "now" : ""}">${s}</li>`).join("")}</ul>` : ""}</div>`;
  };
  draw();
  const tm = setInterval(() => {
    i++;
    if (i < steps.length) return draw();
    clearInterval(tm);
    host.innerHTML = a.failed
      ? `<div class="result failed"><span class="tick">${ic("x")}</span><div class="main"><b>${a.failed}</b></div>${btn("Try again", "sm")}</div>`
      : `<div class="result"><span class="tick">${ic("check")}</span><div class="main"><b>${a.done}</b>${a.doneSub ? `<div class="s muted">${a.doneSub}</div>` : ' <span class="muted">· just now</span>'}</div>${a.after || ""}</div>`;
    if (a.failed) toast(a.failed, true); else toast(a.done.split(" · ")[0]);
  }, a.speed || 1000);
}

/* ---------- quick jump: tablets, mods, documents, settings and actions in one box ---------- */
const JUMP = [
  ["tablet", "Paper Pro Move", "Tablet", "#overview"], ["tablet", "reMarkable 2", "Tablet", "javascript:setTablet('rm2')"],
  ["archive", "Back up now", "Action on Paper Pro Move", "#backups"], ["power", "Restart its app", "Action on Paper Pro Move", "#tools"],
  ["disk", "Software 3.31.0.12", "Install or switch back", "#software"], ["update", "Update everything", "Mods, extras and software", "#overview"],
  ["box", "Bookmarks", "Mod · update waiting", "#mods"], ["box", "Calendar pages", "Mod", "#mods"], ["font", "Fonts", "Mods", "#fonts"], ["grid", "Page templates", "Mods", "#templates"],
  ["note", "Meeting notes", "Document · My files / Work", "#reader"], ["pdf", "Annual report.pdf", "Document · My files / Work", "#docs"],
  ["vault", "Obsidian", "Connection · 1 note to choose", "#obsidian"], ["recipe", "Paprika", "Connection", "#paprika"], ["nas", "Home NAS", "Connection", "#nas"],
  ["sun", "Keep awake", "Tools", "#tools"], ["pulse", "Health check", "Tools", "#tools"], ["users", "Users", "Settings", "#users"], ["gear", "Server log", "Settings · Server", "#server"],
  ["key", "Change password", "Settings · Your account", "#account"], ["disk", "Storage", "Settings · Server", "#server"],
];
let jumpI = 0;
function openJump() {
  const j = document.getElementById("jump");
  j.classList.add("open");
  const inp = j.querySelector("input"); inp.value = ""; jumpFill(""); inp.focus();
}
function closeJump() { const j = document.getElementById("jump"); if (j) j.classList.remove("open"); }
function jumpFill(v) {
  const res = JUMP.filter((r) => (r[1] + " " + r[2]).toLowerCase().includes(v.toLowerCase())).slice(0, 9);
  jumpI = 0;
  document.querySelector("#jump .res").innerHTML = res.length ? res.map((r, k) => `<a class="row${k === 0 ? " on" : ""}" href="${r[3]}" onclick="closeJump()"><span class="ri">${ic(r[0])}</span><div class="main"><div class="t">${r[1]}</div><div class="s">${r[2]}</div></div></a>`).join("")
    : `<div class="empty" style="padding:24px">Nothing matches "${esc(v)}".</div>`;
}
function jumpKey(e) {
  const rows = [...document.querySelectorAll("#jump .res .row")];
  if (e.key === "ArrowDown" || e.key === "ArrowUp") { e.preventDefault(); jumpI = (jumpI + (e.key === "ArrowDown" ? 1 : rows.length - 1)) % rows.length; rows.forEach((r, k) => r.classList.toggle("on", k === jumpI)); }
  if (e.key === "Enter" && rows[jumpI]) { rows[jumpI].click(); location.href = rows[jumpI].getAttribute("href"); }
}

/* ---------- the frame ---------- */
function frame() {
  document.body.insertAdjacentHTML("afterbegin", `<a class="skip" href="#main" onclick="event.preventDefault();document.getElementById('main').focus()">Skip to the page</a>
  <header class="top"><div class="in">
    <a class="brand" href="#overview"><span class="logo">${ic("cloud")}</span><span>rmfakecloud</span></a>
    <nav class="mainnav" aria-label="Main">
      <a href="#overview" data-nav="tablet">Tablet <span class="badge" data-needcount></span></a>
      <a href="#docs" data-nav="docs">Documents</a>
      <a href="#connections" data-nav="conn">Connections</a>
      <a href="#settings" data-nav="settings">Settings</a>
    </nav><span class="spacer"></span>
    <button class="jump" onclick="openJump()" aria-label="Find anything">${ic("search")}<span>Find anything</span><kbd>Ctrl K</kbd></button>
    <a class="btn quiet sm" href="#account" aria-label="Your account">${ic("user")}</a>
  </div></header>
  <nav class="bottomnav" aria-label="Main">
    <a href="#overview" data-nav="tablet">${ic("tablet", "lg")}Tablet<span class="badge" data-needcount></span></a>
    <a href="#docs" data-nav="docs">${ic("files", "lg")}Documents</a>
    <a href="#connections" data-nav="conn">${ic("plug", "lg")}Connections</a>
    <a href="#settings" data-nav="settings">${ic("gear", "lg")}Settings</a>
  </nav>
  <main class="wrap" id="main" tabindex="-1"></main>`);
  document.body.insertAdjacentHTML("beforeend", `<div class="scrim" id="scrim" onclick="if(event.target===this)closeDialog()"></div><div class="toasts" id="toasts" aria-live="polite"></div>
  <div class="jumpbox" id="jump" onclick="if(event.target===this)closeJump()"><div class="box" role="dialog" aria-label="Find anything"><input placeholder="Find a tablet, mod, document, setting or action" oninput="jumpFill(this.value)" onkeydown="jumpKey(event)" aria-label="Find anything"><div class="res"></div></div></div>
  <details class="proto"><summary>Prototype &#9662;</summary>
    <div class="pr"><b>State</b>${STATES.map(([k, t]) => `<button data-s="${k}" onclick="setSt('${k}')">${t}</button>`).join("")}</div>
    <div class="pr"><b>Tablet</b><button data-t="ppm" onclick="setTablet('ppm')">Paper Pro Move</button><button data-t="rm2" onclick="setTablet('rm2')">reMarkable 2</button></div>
    <div class="pr"><b>Signed in</b><button data-r="admin" onclick="setRole('admin')">Admin</button><button data-r="user" onclick="setRole('user')">Not admin</button></div>
    <div class="pr"><b>Theme</b><button onclick="theme('dark')">Dark</button><button onclick="theme('light')">Light</button></div>
    <div class="pr"><b>Pages</b><a href="notes.html">Notes</a><a href="spec.html">Spec</a><a href="checklist.html">Checklist</a><a href="signin.html">Sign in</a><a href="glance.html">Glance</a><a href="#welcome">First run</a></div>
  </details>`);
}
