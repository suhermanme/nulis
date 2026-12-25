import { act, renderHook } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import type { DocumentSummary } from "./contracts";
import { structureModeOf, useStructureModes } from "./useStructureModes";

const plist: DocumentSummary = {
  documentId: "info", name: "Info.plist", byteLen: "0", revision: "0", encoding: "utf8",
  capabilities: { structure: { kind: "plist", defaultMode: "tree" } },
} as DocumentSummary;
const xml: DocumentSummary = { ...plist, documentId: "feed", capabilities: { structure: { kind: "xml", defaultMode: "raw" } } };

test("the mode is a reveal, else the explicit choice, else the default; other documents have none", () => {
  expect(structureModeOf(plist, {}, {})).toBe("tree");
  expect(structureModeOf(xml, {}, {})).toBe("raw");
  expect(structureModeOf(xml, { feed: "tree" }, {})).toBe("tree");
  expect(structureModeOf(plist, { info: "tree" }, { info: true })).toBe("raw");
  expect(structureModeOf({ ...plist, capabilities: {} }, {}, {})).toBeNull();
  // A binary property list opens in Tree (M59); its other view, "raw", is Hex. Other binary files have no tree.
  const binary = { ...plist, binaryFormat: "binary property list", capabilities: { structure: { kind: "bplist", defaultMode: "tree" } } } as DocumentSummary;
  expect(structureModeOf(binary, {}, {})).toBe("tree");
  expect(structureModeOf(binary, { info: "raw" }, {})).toBe("raw");
  expect(structureModeOf({ ...plist, binaryFormat: "compiled AppleScript", capabilities: {} }, {}, {})).toBeNull();
});

test("a request for the text waits until Tree has given way to Raw, and a reveal is not a choice", () => {
  const { result, rerender } = renderHook(({ document }) => useStructureModes(document), { initialProps: { document: plist } });
  const deliver = vi.fn();
  act(() => result.current.inRaw(plist, deliver));
  // Delivered after the render that shows Raw, not before.
  expect(result.current.modeOf(plist)).toBe("raw");
  expect(deliver).toHaveBeenCalledOnce();
  expect(result.current.chosenModes).toEqual({});

  act(() => result.current.chooseMode("info", "tree"));
  expect(result.current.modeOf(plist)).toBe("tree");
  expect(result.current.chosenModes).toEqual({ info: "tree" });

  // Already in Raw: delivered at once.
  rerender({ document: xml });
  const direct = vi.fn();
  act(() => result.current.inRaw(xml, direct));
  expect(direct).toHaveBeenCalledOnce();
});

test("nothing is delivered while Tree still shows", () => {
  const { result } = renderHook(() => useStructureModes(plist));
  const deliver = vi.fn();
  let calledDuringCall = false;
  act(() => {
    result.current.inRaw(plist, deliver);
    calledDuringCall = deliver.mock.calls.length > 0;
  });
  expect(calledDuringCall).toBe(false);
  expect(deliver).toHaveBeenCalledOnce();
});
