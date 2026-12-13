import { useState } from "react";
import { Redirect, useHistory, useLocation } from "react-router-dom";
import { useAuthState } from "../common/useAuthContext";
import { loginUser } from "../common/actions";
import Logo from "../ui/Logo";

export default function Login() {
  const history = useHistory();
  const location = useLocation();
  const [username, setUsername] = useState("");
  const [password, setPassword] = useState("");
  const { state: { user, errorMessage, loading }, dispatch } = useAuthState();
  if (user) return <Redirect to="/documents" />;

  const submit = async (e) => {
    e.preventDefault();
    await loginUser(dispatch, { email: username, password });
    if (localStorage.getItem("authToken")) history.push(location.state?.from?.pathname || "/documents");
  };

  return (
    <div className="login">
      <form onSubmit={submit}>
        <h1 className="brand-title"><Logo size={36} />rmfakecloud</h1>
        <p>Your own cloud for your reMarkable.</p>
        {errorMessage && <div className="notice error" role="alert">That user name and password do not match. Try again.</div>}
        <label className="field">
          <span>User name</span>
          <input type="text" id="username" value={username} autoFocus autoComplete="username" disabled={loading}
            onChange={(e) => setUsername(e.target.value)} />
        </label>
        <label className="field">
          <span>Password</span>
          <input type="password" id="password" value={password} autoComplete="current-password" disabled={loading}
            onChange={(e) => setPassword(e.target.value)} />
        </label>
        <button type="submit" className="btn primary" disabled={loading || !username || !password}>{loading ? "Signing in" : "Sign in"}</button>
      </form>
    </div>
  );
}
