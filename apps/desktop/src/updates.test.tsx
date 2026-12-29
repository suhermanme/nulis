import { act, cleanup, renderHook, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import tauriConfig from "../src-tauri/tauri.conf.json";
import shellSource from "../src-tauri/src/lib.rs?raw";
import { isNewer, LATEST_RELEASE_URL, useUpdateNotice } from "./updates";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn(() => Promise.resolve()) }));

const answer = (body: unknown, ok = true) => Promise.resolve({ ok, status: ok ? 200 : 403, json: async () => body } as Response);
const request = vi.fn<typeof fetch>();
const setStatus = vi.fn();
const notice = (checkAtStartup: boolean, version: string | undefined = "0.9.0") =>
  renderHook((props) => useUpdateNotice({ ...props, setStatus }), { initialProps: { version, checkAtStartup } });

beforeEach(() => {
  vi.clearAllMocks();
  window.localStorage.clear();
  request.mockImplementation(() => answer({ tag_name: "v0.10.0" }));
  vi.stubGlobal("fetch", request);
});
afterEach(() => { cleanup(); vi.unstubAllGlobals(); });

test("versions are compared as numbers, and anything else is never newer", () => {
  expect(isNewer("v0.10.0", "0.9.9")).toBe(true);
  expect(isNewer("1.0.0", "0.99.99")).toBe(true);
  expect(isNewer("0.9.0", "0.9.0")).toBe(false);
  expect(isNewer("0.8.9", "0.9.0")).toBe(false);
  expect(isNewer("1.0.0-beta", "0.9.0")).toBe(false);
  expect(isNewer("latest", "0.9.0")).toBe(false);
});

test("nothing is asked until the user switches the check on, then once a day", async () => {
  const { rerender, result, unmount } = notice(false);
  await act(async () => undefined);
  expect(request).not.toHaveBeenCalled();

  rerender({ version: "0.9.0", checkAtStartup: true });
  await waitFor(() => expect(result.current.available).toBe("0.10.0"));
  expect(request).toHaveBeenCalledTimes(1);
  expect(request).toHaveBeenCalledWith(LATEST_RELEASE_URL, expect.objectContaining({ credentials: "omit", referrerPolicy: "no-referrer" }));
  expect(setStatus).not.toHaveBeenCalled();

  unmount();
  notice(true);
  await act(async () => undefined);
  expect(request).toHaveBeenCalledTimes(1);
});

test("a failed check at startup is silent and is tried again next time", async () => {
  request.mockImplementationOnce(() => Promise.reject(new TypeError("offline")));
  const first = notice(true);
  await act(async () => undefined);
  expect(first.result.current.available).toBeNull();
  expect(setStatus).not.toHaveBeenCalled();
  first.unmount();

  const { result } = notice(true);
  await waitFor(() => expect(result.current.available).toBe("0.10.0"));
});

test("Check for Updates always answers", async () => {
  const { result } = notice(false);
  await act(() => result.current.checkNow());
  expect(setStatus).toHaveBeenLastCalledWith("Nulis 0.10.0 is available");

  request.mockImplementation(() => answer({ tag_name: "v0.9.0" }));
  await act(() => result.current.checkNow());
  expect(setStatus).toHaveBeenLastCalledWith("Nulis 0.9.0 is the latest version");
  expect(result.current.available).toBeNull();

  request.mockImplementation(() => answer({}, false));
  await act(() => result.current.checkNow());
  expect(setStatus).toHaveBeenLastCalledWith("Could not check for updates: GitHub answered 403");
  request.mockImplementation(() => answer({ message: "moved" }));
  await act(() => result.current.checkNow());
  expect(setStatus).toHaveBeenLastCalledWith("Could not check for updates: GitHub's answer names no version");
});

test("the page may reach GitHub's API and nothing else, and the shell opens only the download page", () => {
  const connect = tauriConfig.app.security.csp.split("; ").find((rule) => rule.startsWith("connect-src"));
  expect(connect).toBe(`connect-src 'self' ipc: http://ipc.localhost ${new URL(LATEST_RELEASE_URL).origin}`);
  expect(shellSource).toContain('const DOWNLOAD_PAGE: &str = "https://github.com/suhermanme/nulis/releases/latest";');
});
