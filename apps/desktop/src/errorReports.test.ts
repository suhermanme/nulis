import { beforeEach, expect, test, vi } from "vitest";
import { invoke, isTauri } from "@tauri-apps/api/core";
import { errorDetail, reportError, reportUncaughtErrors } from "./errorReports";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn(() => Promise.resolve()), isTauri: vi.fn(() => true) }));
beforeEach(() => { vi.clearAllMocks(); });

test("an error is logged with its message once, its stack and its components", () => {
  const error = new RangeError("Not an integer");
  error.stack = "RangeError: Not an integer\n    at draw (app.js:1:2)";
  expect(errorDetail(error, "\n    at Toolbar")).toBe("RangeError: Not an integer\nat draw (app.js:1:2)\nat Toolbar");
  error.stack = "draw@app.js:1:2";
  expect(errorDetail(error)).toBe("RangeError: Not an integer\ndraw@app.js:1:2");
  expect(errorDetail("plain")).toBe("plain");
});

test("uncaught errors are logged, and a log that fails is not another error", async () => {
  reportUncaughtErrors();
  vi.mocked(invoke).mockRejectedValueOnce(new Error("no log"));
  window.dispatchEvent(new ErrorEvent("error", { error: new Error("lost") }));
  expect(invoke).toHaveBeenCalledWith("log_error", { detail: expect.stringContaining("Error: lost") });
  await Promise.resolve();

  vi.mocked(isTauri).mockReturnValueOnce(false);
  reportError(new Error("in a browser"));
  expect(invoke).toHaveBeenCalledTimes(1);
});
