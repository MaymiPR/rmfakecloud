import { confirm } from "./Dialog";
import { StateRow, UpdateDot } from "./integration";

export { UpdateDot };

// One piece the tablet link installs, in one of four states, each a word with its colour and the one button that
// state needs: Not installed (red, Install), Installed (green, no button), Update (yellow, Update), Changed on the
// tablet (yellow, Reinstall, which asks first). The server works the state out from what the tablet has against its
// pins; a piece it does not know yet shows `desc` and its `button`.
const MARK = { none: ["bad", "Not installed"], current: ["good", "Installed"], update: ["warn", "Update"], changed: ["warn", "Changed"] };
const BUTTON = { none: "Install", update: "Update", changed: "Reinstall" };

// A piece's state as [tone, word]; grey and empty while it is not known.
export const pieceMark = (piece) => MARK[piece?.state] || ["unknown", ""];

// The line under the name: the why while it is not there, the version once it is, what moves on an update.
const detail = (p, desc) => ({
  none: desc,
  current: p?.installed ? `Version ${p.installed}.` : desc,
  update: p?.installed ? `${p.installed} to ${p.pinned}.` : p?.pinned ? `To ${p.pinned}.` : desc,
  changed: "Changed on the tablet.",
}[p?.state]);

// `onRun(replace)` installs; `replace` is true for Reinstall. `extra` follows any state. `button` names the button
// while the state is not known; `current` is a quiet button kept once it is installed (none by default). Without
// `onRun` (the link is older than this server's) the row shows its state only.
export default function PieceRow({ name, piece, desc, extra, busy, onRun, button, current }) {
  const mark = MARK[piece?.state];
  const text = piece ? detail(piece, desc) : desc;
  const label = !piece ? button : piece.state === "current" ? current : BUTTON[piece.state];
  const quiet = piece?.state === "current";
  const run = async () => {
    if (piece?.state === "changed" && !await confirm({ title: `Reinstall ${name}?`, text: "Replaces what was changed on the tablet.", action: "Reinstall" })) return;
    onRun(piece?.state === "changed");
  };
  return (
    <StateRow name={name} desc={[text, extra].filter(Boolean).join(" ")} tone={mark?.[0]} word={mark?.[1]}>
      {onRun && label && <button type="button" className={`btn${quiet ? " small quiet" : ""}`} disabled={!!busy} onClick={run}>{label}</button>}
    </StateRow>
  );
}
