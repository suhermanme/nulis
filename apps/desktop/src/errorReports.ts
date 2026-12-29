import { invoke, isTauri } from "@tauri-apps/api/core";

/** The error's message and stack; WebKit leaves the message out of the stack. */
export function errorDetail(error: unknown, components?: string | null): string {
  const parts = error instanceof Error
    ? [`${error.name}: ${error.message}`, error.stack?.replace(`${error.name}: ${error.message}`, "")]
    : [String(error)];
  return [...parts, components].map((part) => part?.trim()).filter(Boolean).join("\n");
}

/** Writes an unexpected error to the local error log. Never fails itself. */
export function reportError(error: unknown, components?: string | null): void {
  if (!isTauri()) return;
  void invoke("log_error", { detail: errorDetail(error, components) }).catch(() => undefined);
}

/** Logs what nothing else catches, in every window. */
export function reportUncaughtErrors(): void {
  window.addEventListener("error", (event) => reportError(event.error ?? event.message));
  window.addEventListener("unhandledrejection", (event) => reportError(event.reason));
}

/** The error log's path, or null while nothing has been logged. */
export function errorLogPath(): Promise<string | null> {
  return invoke<string | null>("error_log_path");
}
