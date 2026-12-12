import { useEffect, useState } from "react";
import { Button } from "react-bootstrap";
import { toast } from "react-toastify";
import apiService from "../../services/api.service";

// The newest lines of the server log (kept in memory by the server, gone after a restart).
export default function ServerLog() {
  const [lines, setLines] = useState(null);
  const [problemsOnly, setProblemsOnly] = useState(false);
  const load = () => apiService.serverLog().then(setLines).catch((e) => toast.error(String(e)));
  useEffect(() => { if (lines !== null) load(); }, []);
  const shown = (lines || []).filter((l) => !problemsOnly || /level=(warning|error)/.test(l));
  return (
    <div style={{ marginTop: 30 }}>
      <h5>Server log</h5>
      <Button size="sm" onClick={load}>{lines === null ? "Show" : "Refresh"}</Button>{" "}
      {lines !== null && (
        <label style={{ marginLeft: 10 }}>
          <input type="checkbox" checked={problemsOnly} onChange={(e) => setProblemsOnly(e.target.checked)} /> warnings and errors only
        </label>
      )}
      {lines !== null && (
        <pre style={{ marginTop: 10, maxHeight: "50vh", overflow: "auto", fontSize: 12, whiteSpace: "pre-wrap" }}>
          {shown.length ? shown.join("\n") : "Nothing to show."}
        </pre>
      )}
    </div>
  );
}
