import { Component, type ErrorInfo, type ReactNode } from "react";
import { reportError } from "./errorReports";

/**
 * Keeps a view that fails to draw inside its own pane. Without it React
 * removes the whole window, and only restarting the application brings it back.
 */
export class PaneBoundary extends Component<{ children: ReactNode }, { error: Error | null }> {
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
    return <div className="pane-error" role="alert">
      <p>This view could not be shown: {error.message}</p>
      <button type="button" onClick={() => this.setState({ error: null })}>Reload view</button>
    </div>;
  }
}
