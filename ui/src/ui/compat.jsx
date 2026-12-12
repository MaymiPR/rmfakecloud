// The few pieces the screen share page was written against, drawn in this app's style.
import Icon from "./Icon";

export const Container = ({ children }) => (
  <div className="page">
    <div className="page-head">
      <div>
        <h1>Screen share</h1>
        <p>Start screen sharing on the tablet and its screen shows up here.</p>
      </div>
    </div>
    {children}
  </div>
);
export const Alert = ({ children }) => <div className="notice">{children}</div>;
export const Spinner = () => <><span className="spinner" />{" "}</>;
export const Button = ({ variant, size, className = "", children, style, ...rest }) => (
  <button type="button" className="btn small" style={{ marginLeft: className.includes("ms-") ? "0.6rem" : undefined, ...style }} {...rest}>{children}</button>
);
export const BsGearFill = () => <Icon name="gear" />;
export const BsFullscreenExit = () => <Icon name="shrink" />;
export const BsArrowCounterclockwise = () => <Icon name="ccw" />;
export const BsArrowClockwise = () => <Icon name="cw" />;
