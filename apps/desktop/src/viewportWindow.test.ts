import { describe, expect, test } from "vitest";
import { anchorIndex, backwardProbeByte, forwardWindowStart, slideDirection } from "./viewportWindow";

const lines = [
  { line: "10", startByte: "100", endByte: "110", continuation: false },
  { line: "11", startByte: "110", endByte: "125", continuation: false },
  { line: "11", startByte: "125", endByte: "140", continuation: true },
];

describe("forwardWindowStart", () => {
  test("starts at the kept line", () => {
    expect(forwardWindowStart(lines, 1)).toEqual({ byteOffset: "110", line: "11", lineContinuation: false });
    expect(forwardWindowStart(lines, 2)).toEqual({ byteOffset: "125", line: "11", lineContinuation: true });
  });
  test("does not move a window from its own first line", () => {
    expect(forwardWindowStart(lines, 0)).toBeNull();
    expect(forwardWindowStart(lines, 9)).toBeNull();
  });
});

describe("backwardProbeByte", () => {
  test("reveals half a window back, and never before the document", () => {
    expect(backwardProbeByte("40000", 32768)).toBe("23616");
    expect(backwardProbeByte("1000", 32768)).toBe("0");
    expect(backwardProbeByte("0", 32768)).toBeNull();
  });
});

describe("slideDirection", () => {
  const view = { scrollTop: 1000, scrollHeight: 5000, clientHeight: 500, hasNext: true, atDocumentStart: false };
  test("slides only near an edge with more document beyond it", () => {
    expect(slideDirection(view)).toBeNull();
    expect(slideDirection({ ...view, scrollTop: 3900 })).toBe("next");
    expect(slideDirection({ ...view, scrollTop: 3900, hasNext: false })).toBeNull();
    expect(slideDirection({ ...view, scrollTop: 600 })).toBe("previous");
    expect(slideDirection({ ...view, scrollTop: 600, atDocumentStart: true })).toBeNull();
  });
  test("a hidden view never slides", () => {
    expect(slideDirection({ ...view, scrollTop: 0, clientHeight: 0 })).toBeNull();
  });
});

describe("anchorIndex", () => {
  test("finds the line starting at, or else containing, the anchor", () => {
    expect(anchorIndex(lines, "110")).toBe(1);
    expect(anchorIndex(lines, "130")).toBe(2);
    expect(anchorIndex(lines, "999")).toBe(-1);
  });
});
