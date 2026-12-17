import { confirm } from "./Dialog";
import { Row, UpdateDot } from "./integration";

export { UpdateDot };

// One piece the tablet link installs, in one of four states, with the one button that state needs: Not installed
// (Install), Installed (none), Update available (Update), Changed on the tablet (Reinstall, which asks first). The
// server works the state out from what the tablet has against its pins; a piece it does not know yet shows `desc`.
export const pieceText = (p) => ({
  none: "Not installed.",
  current: `Installed, ${p?.installed}.`,
  update: p?.installed ? `Update available: ${p.installed} to ${p.pinned}.` : `Update available: ${p?.pinned}.`,
  changed: "Changed on the tablet.",
}[p?.state]);

const BUTTON = { none: "Install", update: "Update", changed: "Reinstall" };

// `onRun(replace)` installs; `replace` is true for Reinstall. `desc` is the row's why, shown while nothing waits;
// `extra` follows any state. `button` names the button while the state is not known, `current` once it is installed
// (none by default). Without `onRun` (the link is older than this server's) the row shows its state only.
export default function PieceRow({ name, piece, desc, extra, busy, onRun, button, current }) {
  const state = pieceText(piece);
  const text = !piece ? desc : ["none", "current"].includes(piece.state) && desc ? `${state} ${desc}` : state;
  const label = !piece ? button : piece.state === "current" ? current : BUTTON[piece.state];
  const run = async () => {
    if (piece?.state === "changed" && !await confirm({ title: `Reinstall ${name}?`, text: "Replaces what was changed on the tablet.", action: "Reinstall" })) return;
    onRun(piece?.state === "changed");
  };
  return (
    <Row name={<>{name}{piece && (piece.state === "update" || piece.state === "changed") && <UpdateDot />}</>} desc={[text, extra].filter(Boolean).join(" ")}>
      {onRun && label && <button type="button" className="btn" disabled={!!busy} onClick={run}>{label}</button>}
    </Row>
  );
}
