import { useState } from "react";
import apiService from "../../services/api.service";
import { useAuthState } from "../../common/useAuthContext";
import { logout } from "../../common/actions";

export default function Account() {
  const { state: { user }, dispatch } = useAuthState();
  const [form, setForm] = useState({ userid: user.UserID, currentPassword: "", newPassword: "", confirmNewPassword: "" });
  const [error, setError] = useState("");
  const [saving, setSaving] = useState(false);
  const set = (e) => setForm({ ...form, [e.target.name]: e.target.value });

  const submit = async (e) => {
    e.preventDefault();
    if (form.newPassword !== form.confirmNewPassword) return setError("The two new passwords are not the same.");
    setSaving(true);
    try {
      const r = await apiService.resetPassword(form);
      if (r.ok) return logout(dispatch); // signing in again with the new password proves it works
      const body = await r.json().catch(() => ({}));
      setError(body.error || `The password was not changed (the server answered ${r.status}).`);
    } catch (err) {
      setError(String(err));
    } finally {
      setSaving(false);
    }
  };

  const field = (name, label, autoComplete) => (
    <label className="field">
      <span>{label}</span>
      <input type="password" name={name} value={form[name]} onChange={set} autoComplete={autoComplete} />
    </label>
  );

  return (
    <div className="page narrow">
      <div className="page-head">
        <div>
          <h1>Account</h1>
          <p>Signed in as {user.UserID}{user.scopes === "sync15" ? ", using the current sync protocol." : "."}</p>
        </div>
      </div>
      <form onSubmit={submit}>
        <h2 style={{ marginBottom: "0.75rem" }}>Change password</h2>
        {error && <div className="notice error" role="alert">{error}</div>}
        {field("currentPassword", "Current password", "current-password")}
        {field("newPassword", "New password", "new-password")}
        {field("confirmNewPassword", "New password again", "new-password")}
        <button type="submit" className="btn primary" disabled={saving || !form.currentPassword || !form.newPassword}>Change password</button>
        <p className="muted" style={{ marginTop: "0.75rem" }}>You are signed out afterwards and sign in with the new password. Paired tablets stay paired.</p>
      </form>
    </div>
  );
}
