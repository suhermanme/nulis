import { Component, type ErrorInfo, type ReactNode } from "react";
import { reportError } from "./errorReports";

/**
 * Keeps a window usable when something outside an editor pane fails to draw.
 * Without it React removes the whole page and leaves a blank window. The open
 * documents live in the core, so drawing the window again brings them back
 * with their unsaved edits.
 */
export class WindowBoundary extends Component<{ children: ReactNode }, { error: Error | null }> {
  state: { error: Error | null } = { error: null };

  static getDerivedStateFromError(error: unknown) {
    return { error: error instanceof Error ? error : new Error(String(error)) };
  }

  componentDidCatch(error: unknown, info: ErrorInfo) {
    reportError(error, info.componentStack);
  }

  render() {
    const { error } = this.state;
    if (!error) return this.props.children;
    return <main className="window-error" role="alert">
      <h1>This window could not be shown</h1>
      <p>Your open documents are still here, with their unsaved edits.</p>
      <p className="window-error-detail">{error.message}</p>
      <p className="window-error-detail">Details are in the error log: Help ▸ Show Error Log.</p>
      <button autoFocus type="button" onClick={() => this.setState({ error: null })}>Reload Window</button>
    </main>;
  }
}
