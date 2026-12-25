/**
 * The editor shows a bounded window of the document (at most
 * `VIEWPORT_BYTES`), never the whole file. Scrolling near either edge of the
 * window slides it: a new window is fetched that overlaps the visible lines,
 * and the scroll position is restored on the line that was on screen, so the
 * document reads as one continuous surface. These helpers decide when and
 * where to slide; EditorViewport does the fetching and the scrolling.
 */
import type { ViewportCursor } from "./contracts";

export const VIEWPORT_BYTES = 32 * 1024;
/** Slide when fewer than this many screens of text remain past an edge. */
export const SLIDE_MARGIN_SCREENS = 1.5;

export type SlideDirection = "previous" | "next";

interface WindowLine {
  line: string;
  startByte: string;
  endByte: string;
  continuation: boolean;
}

/** Where a forward slide starts: at `keepFromIndex`, so that line and the ones
 * after it stay in the window. `null` when the window would not move. */
export function forwardWindowStart(lines: readonly WindowLine[], keepFromIndex: number): ViewportCursor | null {
  if (keepFromIndex <= 0) return null;
  const line = lines[keepFromIndex];
  if (!line) return null;
  return { byteOffset: line.startByte, line: line.line, lineContinuation: line.continuation };
}

/** The byte a backward slide reveals: half a window before the current start,
 * so the fetched window ends around the lines now on screen. `null` at the
 * start of the document. */
export function backwardProbeByte(firstStartByte: string, viewportBytes = VIEWPORT_BYTES): string | null {
  const first = BigInt(firstStartByte);
  if (first === 0n) return null;
  const half = BigInt(Math.floor(viewportBytes / 2));
  return (first > half ? first - half : 0n).toString();
}

/** Which edge, if any, the view is close enough to that the window should slide. */
export function slideDirection(view: {
  scrollTop: number;
  scrollHeight: number;
  clientHeight: number;
  hasNext: boolean;
  atDocumentStart: boolean;
}): SlideDirection | null {
  const margin = view.clientHeight * SLIDE_MARGIN_SCREENS;
  if (margin <= 0) return null;
  if (view.hasNext && view.scrollHeight - view.scrollTop - view.clientHeight < margin) return "next";
  if (!view.atDocumentStart && view.scrollTop < margin) return "previous";
  return null;
}

/** The index of the line an anchor byte belongs to: the line that starts there,
 * else the line that contains it, else -1. */
export function anchorIndex(lines: readonly Pick<WindowLine, "startByte" | "endByte">[], anchorByte: string): number {
  const exact = lines.findIndex((line) => line.startByte === anchorByte);
  if (exact >= 0) return exact;
  const anchor = BigInt(anchorByte);
  return lines.findIndex((line) => BigInt(line.startByte) <= anchor && anchor < BigInt(line.endByte));
}
