import { useEffect } from "react";
import { BrowserRouter as Router, Redirect, Route, Switch } from "react-router-dom";
import { pdfjs } from "react-pdf";
// the worker that reads PDFs off the main thread, bundled as a file of its own
import pdfWorker from "pdfjs-dist/build/pdf.worker.min.mjs?url";

import apiService from "./services/api.service";
import { AuthProvider, useAuthState } from "./common/useAuthContext";
import { logout } from "./common/actions";
import Role from "./common/Role";
import Shell from "./ui/Shell";
import LiveEvents from "./ui/live";
import { Toasts } from "./ui/toast";
import { ConfirmHost } from "./ui/Dialog";

import Login from "./pages/Login";
import Documents from "./pages/Documents";
import Archive from "./pages/Archive";
import Activity from "./pages/Activity";
import Devices from "./pages/Devices";
import Integrations from "./pages/Integrations";
import Obsidian from "./pages/Obsidian";
import Paprika from "./pages/Paprika";
import Mods from "./pages/Mods";
import Account from "./pages/Account";
import Admin from "./pages/Admin";
import ScreenShare from "./pages/ScreenShare";
import Design from "./pages/Design";

pdfjs.GlobalWorkerOptions.workerSrc = pdfWorker;

// Pages for signed-in people; `roles` narrows a page to admins.
function Private({ component: Component, roles, ...rest }) {
  const { state: { user }, dispatch } = useAuthState();
  return (
    <Route {...rest} render={(props) => {
      if (!user) return <Redirect to={{ pathname: "/login", state: { from: props.location } }} />;
      if (roles && user.Roles && roles.indexOf(user.Roles[0]) === -1) {
        logout(dispatch);
        return <Redirect to="/login" />;
      }
      return <Shell><Component {...props} /></Shell>;
    }} />
  );
}

function NotFound() {
  return (
    <div className="page narrow">
      <h1>There is nothing at this address</h1>
      <p className="muted" style={{ margin: "0.5rem 0 1rem" }}>The link may be old, or the document was deleted.</p>
      <a className="btn primary" href="/documents">Go to My files</a>
    </div>
  );
}

export default function App() {
  useEffect(() => {
    apiService.checkLogin();
  }, []);
  return (
    <AuthProvider>
      <Router>
        <LiveEvents />
        <Switch>
          <Redirect exact from="/" to="/documents" />
          <Private path="/documents/:itemId?" component={Documents} />
          <Private path="/trash" component={Documents} />
          <Private path="/archive" component={Archive} />
          <Private path="/activity" component={Activity} />
          <Private path="/devices/:deviceId?/:section?" component={Devices} />
          <Redirect from="/connect" to="/devices" />
          <Redirect from="/pair" to="/devices" />
          <Private path="/screenshare" component={ScreenShare} />
          <Private path="/integrations/obsidian/:page?" component={Obsidian} />
          <Private path="/integrations/paprika/:page?" component={Paprika} />
          <Private path="/integrations/mods/:page?" component={Mods} />
          <Private path="/integrations" component={Integrations} />
          <Redirect from="/obsidian" to="/integrations/obsidian" />
          <Private path="/account" component={Account} />
          <Redirect from="/profile" to="/account" />
          <Private path="/admin" roles={[Role.Admin]} component={Admin} />
          <Private path="/design" roles={[Role.Admin]} component={Design} />
          <Route path="/login" component={Login} />
          <Private component={NotFound} />
        </Switch>
      </Router>
      <Toasts />
      <ConfirmHost />
    </AuthProvider>
  );
}
