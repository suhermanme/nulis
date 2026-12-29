import { invoke } from "@tauri-apps/api/core";
import { useCallback, useEffect, useRef, useState } from "react";
import { errorMessage } from "./errors";

/** The only address Nulis itself asks for updates; the CSP allows this host alone. */
export const LATEST_RELEASE_URL = "https://api.github.com/repos/suhermanme/nulis/releases/latest";
const LAST_CHECK_KEY = "nulis.updates.lastCheck.v1";
const CHECK_INTERVAL_MS = 24 * 60 * 60 * 1000;
const TIMEOUT_MS = 10_000;

/** The three numbers of `1.2.3` or `v1.2.3`; null for anything else, a pre-release included. */
function versionParts(version: string): number[] | null {
  const match = /^v?(\d{1,6})\.(\d{1,6})\.(\d{1,6})$/.exec(version);
  return match ? match.slice(1).map(Number) : null;
}

/** Whether `candidate` is a later version than `current`. */
export function isNewer(candidate: string, current: string): boolean {
  const [next, now] = [versionParts(candidate), versionParts(current)];
  if (!next || !now) return false;
  const index = next.findIndex((part, position) => part !== now[position]);
  return index >= 0 && next[index]! > now[index]!;
}

/** Asks GitHub for the latest release; its version when it is newer than `current`, else null. */
export async function newerRelease(current: string): Promise<string | null> {
  const response = await fetch(LATEST_RELEASE_URL, {
    headers: { Accept: "application/vnd.github+json" },
    cache: "no-store", credentials: "omit", referrerPolicy: "no-referrer", signal: AbortSignal.timeout(TIMEOUT_MS),
  });
  if (!response.ok) throw new Error(`GitHub answered ${response.status}`);
  const tag = (await response.json() as { tag_name?: unknown } | null)?.tag_name;
  if (typeof tag !== "string" || !versionParts(tag)) throw new Error("GitHub's answer names no version");
  return isNewer(tag, current) ? tag.replace(/^v/, "") : null;
}

/** Whether the last automatic check was a day ago or more (or the clock went back). */
function checkIsDue(now: number): boolean {
  const last = Number(window.localStorage.getItem(LAST_CHECK_KEY) ?? 0);
  return !(last > 0 && last <= now && now - last < CHECK_INTERVAL_MS);
}

/**
 * Tells about a newer Nulis; it downloads and installs nothing. At startup it
 * asks at most once a day, only when the user switched that on, and says
 * nothing when it fails.
 */
export function useUpdateNotice({ version, checkAtStartup, setStatus }: {
  version: string | undefined;
  checkAtStartup: boolean;
  setStatus: (status: string) => void;
}) {
  const [available, setAvailable] = useState<string | null>(null);
  const checked = useRef(false);

  useEffect(() => {
    if (!version || !checkAtStartup || checked.current) return;
    checked.current = true;
    const now = Date.now();
    if (!checkIsDue(now)) return;
    newerRelease(version).then((next) => {
      window.localStorage.setItem(LAST_CHECK_KEY, String(now));
      setAvailable(next);
    }).catch(() => undefined);
  }, [checkAtStartup, version]);

  const checkNow = useCallback(async () => {
    if (!version) return;
    setStatus("Checking for updates…");
    try {
      const next = await newerRelease(version);
      setAvailable(next);
      setStatus(next ? `Nulis ${next} is available` : `Nulis ${version} is the latest version`);
    } catch (error: unknown) {
      setStatus(`Could not check for updates: ${errorMessage(error, "no answer")}`);
    }
  }, [setStatus, version]);

  const openDownloads = useCallback(() => {
    void invoke("open_download_page").catch((error: unknown) => {
      setStatus(typeof error === "string" ? error : errorMessage(error, "Could not open the download page"));
    });
  }, [setStatus]);

  return { available, checkNow, openDownloads };
}
