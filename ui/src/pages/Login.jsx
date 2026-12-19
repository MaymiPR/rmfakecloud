import { useEffect, useState } from "react";
import { Redirect, useHistory, useLocation } from "react-router-dom";
import { useAuthState } from "../common/useAuthContext";
import { loginUser } from "../common/actions";
import apiService from "../services/api.service";
import Logo from "../ui/Logo";

// account names keep letters, digits and . @ - _ (as the server saves them): "Admin Test" becomes AdminTest
const savedName = (name) => name.replace(/[^a-zA-Z0-9.@-_]/g, "");

export default function Login() {
  const history = useHistory();
  const location = useLocation();
  const [username, setUsername] = useState("");
  const [password, setPassword] = useState("");
  const [again, setAgain] = useState("");
  const [address, setAddress] = useState("");
  const [code, setCode] = useState("");
  // a server with no account yet asks for the first one, which administers it
  const [creating, setCreating] = useState(false);
  const { state: { user, errorMessage, loading }, dispatch } = useAuthState();

  useEffect(() => {
    let live = true;
    apiService.setup().then((s) => live && setCreating(!!s.needs_account));
    return () => { live = false; };
  }, []);

  if (user) return <Redirect to="/documents" />;

  const mismatch = creating && again !== "" && again !== password;
  const ready = username && password && (!creating || (again === password && code.trim()));

  const submit = async (e) => {
    e.preventDefault();
    if (!ready) return;
    await loginUser(dispatch, creating ? { email: username, password, address: address.trim(), setup_code: code.trim() } : { email: username, password });
    if (localStorage.getItem("currentUser")) {
      history.push(location.state?.from?.pathname || "/documents");
    } else {
      // someone else made the first account meanwhile: this is a sign-in page again
      apiService.setup().then((s) => setCreating(!!s.needs_account));
    }
  };

  return (
    <div className="login">
      <form onSubmit={submit}>
        <h1 className="brand-title"><Logo size={36} />rmfakecloud</h1>
        {creating ? (
          <>
            <h2>Create your account</h2>
            <p>This server has no accounts yet. The one you create now is its administrator: it can add other accounts later.</p>
            <label className="field">
              <span>Setup code</span>
              <input type="text" id="setup-code" value={code} autoComplete="off" spellCheck="false" disabled={loading}
                onChange={(e) => setCode(e.target.value)} />
              <small className="field-hint">The server wrote it to its log when it started, for example: <code>docker compose logs rmfakecloud | grep "setup code"</code></small>
            </label>
          </>
        ) : (
          <p>Your own cloud for your reMarkable.</p>
        )}
        {errorMessage && <div className="notice error" role="alert">{creating ? "The account could not be created. Check the setup code and try again." : "That user name and password do not match. Try again."}</div>}
        <label className="field">
          <span>User name</span>
          <input type="text" id="username" value={username} autoFocus autoComplete="username" disabled={loading}
            onChange={(e) => setUsername(e.target.value)} />
          {creating && username && savedName(username) !== username && (
            <small className="field-hint">Your account name will be <strong>{savedName(username)}</strong>: names keep only letters, digits and . @ - _</small>
          )}
        </label>
        {creating && (
          <label className="field">
            <span>Email (optional)</span>
            <input type="email" id="address" value={address} autoComplete="email" disabled={loading}
              onChange={(e) => setAddress(e.target.value)} />
            <small className="field-hint">The reMarkable shows it as your account and sends your documents by email from it. Without one, your user name stands in; an admin can add it later under Settings, Users.</small>
          </label>
        )}
        <label className="field">
          <span>Password</span>
          <input type="password" id="password" value={password} autoComplete={creating ? "new-password" : "current-password"} disabled={loading}
            onChange={(e) => setPassword(e.target.value)} />
        </label>
        {creating && (
          <label className="field">
            <span>Password again</span>
            <input type="password" id="password-again" value={again} autoComplete="new-password" disabled={loading}
              aria-invalid={mismatch} onChange={(e) => setAgain(e.target.value)} />
            {mismatch && <small className="field-error" role="alert">The passwords are not the same.</small>}
          </label>
        )}
        <button type="submit" className="btn primary" disabled={loading || !ready}>
          {creating ? (loading ? "Creating account" : "Create account") : (loading ? "Signing in" : "Sign in")}
        </button>
      </form>
    </div>
  );
}
