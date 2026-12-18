import React from "react";
import { createRoot } from "react-dom/client";
import App from "./App";
import "./styles.css";

// versions before kept the sign-in token in the page; it lives in the HttpOnly cookie only
localStorage.removeItem("authToken");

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
