import React from "react";
import { createRoot } from "react-dom/client";
import App from "./App";
import "./tokens.css";
import "./styles.css";

// versions before kept the sign-in token in the page; it lives in the HttpOnly cookie only
localStorage.removeItem("authToken");
// every request of this page to its server's api carries the page's own header: the server takes a change only with it
// (or JSON), which a page of another site cannot send without asking first
const ownFetch = window.fetch.bind(window);
window.fetch = (input, init = {}) => {
  const url = typeof input === "string" ? input : input instanceof URL ? input.href : input.url;
  if (!new URL(url, window.location.href).pathname.startsWith("/ui/api/") || new URL(url, window.location.href).origin !== window.location.origin) return ownFetch(input, init);
  const headers = new Headers(init.headers || (input instanceof Request ? input.headers : undefined));
  headers.set("X-RM-Request", "web");
  return ownFetch(input, { ...init, headers });
};

// the theme is applied before the first paint so the page does not flash
const saved = localStorage.getItem("theme");
if (saved === "light" || saved === "dark") document.documentElement.dataset.theme = saved;

class ErrorBoundary extends React.Component {
  state = { error: null };
  static getDerivedStateFromError(error) {
    return { error: String(error) };
  }
  render() {
    if (!this.state.error) return this.props.children;
    return (
      <div className="page narrow">
        <h1>This page stopped working</h1>
        <p className="muted" style={{ margin: "0.5rem 0 1rem" }}>{this.state.error}</p>
        <button className="btn primary" onClick={() => window.location.reload()}>Reload</button>
      </div>
    );
  }
}

createRoot(document.getElementById("root")).render(
  <React.StrictMode>
    <ErrorBoundary>
      <App />
    </ErrorBoundary>
  </React.StrictMode>
);
