import { expect, test } from "vitest";
import type { DocumentSummary, StructureKind } from "./contracts";
import { displayOf, restoredModes, savedViewMode } from "./documentDisplay";

const doc = (kind?: StructureKind): DocumentSummary => ({
  documentId: "d", name: "d", byteLen: "0", revision: "0", encoding: "utf8",
  ...(kind ? { capabilities: { structure: { kind, defaultMode: kind === "xml" ? "raw" : "tree" } } } : {}),
  ...(kind === "bplist" ? { binaryFormat: "binary property list", readOnly: true } : {}),
});

test("a UTF-16 file never shows Hex, whatever was chosen or saved", () => {
  const wide: DocumentSummary = { ...doc(), fileEncoding: "utf16Le" };
  expect(displayOf(wide, "hex", null)).toBe("text");
  expect(displayOf({ ...doc("xml"), fileEncoding: "utf16Be" }, "hex", "tree")).toBe("tree");
  expect(restoredModes(wide, "hex", undefined)).toEqual({ viewMode: "text" });
});

test("a pane shows Tree, text or Hex by the kind of document", () => {
  // Property list and XML: Hex when asked, else Tree or Raw text.
  for (const kind of ["plist", "xml"] as const) {
    expect(displayOf(doc(kind), "text", "tree")).toBe("tree");
    expect(displayOf(doc(kind), "text", "raw")).toBe("text");
    expect(displayOf(doc(kind), "hex", "tree")).toBe("hex");
    expect(displayOf(doc(kind), undefined, "raw")).toBe("text");
  }
  // A binary property list: Tree, else Hex; "hex" in viewModes does not hide Tree.
  expect(displayOf(doc("bplist"), "hex", "tree")).toBe("tree");
  expect(displayOf(doc("bplist"), "hex", "raw")).toBe("hex");
  expect(displayOf(doc("bplist"), undefined, "raw")).toBe("hex");
  expect(displayOf(doc("bplist"), "text", "raw")).toBe("text");
  // Anything else: viewModes alone.
  expect(displayOf(doc(), "hex", null)).toBe("hex");
  expect(displayOf(doc(), "text", null)).toBe("text");
  expect(displayOf(doc(), undefined, null)).toBe("text");
});

test("restoring a session follows one precedence per kind of document", () => {
  // Property list and XML: structureModes decides Tree or Raw, viewModes decides text or Hex.
  for (const kind of ["plist", "xml"] as const) {
    expect(restoredModes(doc(kind), "hex", "raw")).toEqual({ viewMode: "hex", structureMode: "raw" });
    expect(restoredModes(doc(kind), "text", "tree")).toEqual({ viewMode: "text", structureMode: "tree" });
    expect(restoredModes(doc(kind), undefined, undefined)).toEqual({ viewMode: "text" });
  }
  // A binary property list: structureModes decides; viewModes is ignored.
  expect(restoredModes(doc("bplist"), "hex", undefined)).toEqual({ viewMode: "hex" });
  expect(restoredModes(doc("bplist"), "text", undefined)).toEqual({ viewMode: "hex" });
  expect(restoredModes(doc("bplist"), "hex", "raw")).toEqual({ viewMode: "hex", structureMode: "raw" });
  expect(restoredModes(doc("bplist"), "text", "tree")).toEqual({ viewMode: "hex", structureMode: "tree" });
  // An existing session with hex and no structureModes entry opens in Tree.
  const restored = restoredModes(doc("bplist"), "hex", undefined);
  expect(displayOf(doc("bplist"), restored.viewMode, restored.structureMode ?? "tree")).toBe("tree");
  // Every other document: viewModes alone, and a structure mode is ignored.
  expect(restoredModes(doc(), "hex", "tree")).toEqual({ viewMode: "hex" });
  expect(restoredModes(doc(), "bogus", "bogus")).toEqual({ viewMode: "text" });
});

test("a binary property list is always saved as hex, so older versions open it in hex", () => {
  expect(savedViewMode(doc("bplist"), "text")).toBe("hex");
  expect(savedViewMode(doc("bplist"), undefined)).toBe("hex");
  expect(savedViewMode(doc("plist"), "text")).toBe("text");
  expect(savedViewMode(doc(), undefined)).toBe("text");
});
