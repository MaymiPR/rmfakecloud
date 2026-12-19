// What the Connections pages share and the ui kit does not have yet: the back link, a field, a line to copy, and the
// numbered steps of a setup. Their styles are in connections.css.
import { Link } from "react-router-dom";
import Icon from "../../ui/Icon";
import { Button } from "../../ui/kit";
import { toast } from "../../ui/toast";
import "./connections.css";

export function Back({ to = "/connections", children = "Connections" }) {
  return <Link className="cn-back" to={to}><Icon name="left" />{children}</Link>;
}

// A field: label above, help below.
export function Field({ label, help, children }) {
  return <label className="field"><span>{label}</span>{children}{help && <small>{help}</small>}</label>;
}

export function Copy({ text, label = "Copy" }) {
  const copy = () => navigator.clipboard.writeText(text)
    .then(() => toast.success("Copied"))
    .catch(() => toast.error("The browser did not allow copying. Select the text and copy it instead."));
  return <Button small onClick={copy}>{label}</Button>;
}

// The numbered steps of a setup page.
export const Steps = ({ children }) => <ol className="cn-steps">{children}</ol>;
export const Step = ({ title, children }) => <li><h3>{title}</h3>{children}</li>;

// A section head inside a page.
export const Section = ({ children }) => <h2 className="cn-h2">{children}</h2>;
