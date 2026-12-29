import type { DocumentSummary, StructureMode } from "./contracts";

export type ViewMode = "text" | "hex";
/** What a pane shows for a document. */
export type Display = "tree" | "text" | "hex";

/** Hex shows a file's own bytes; the core holds a UTF-16 file as converted text instead. */
export const canShowHex = (document: DocumentSummary | null | undefined) => !document?.fileEncoding;

const isBinaryPlist = (document: DocumentSummary | null | undefined) =>
  document?.capabilities?.structure?.kind === "bplist";

/**
 * What a pane shows (ADR-0027, change 8). A binary property list shows Tree
 * or, as its other view, Hex (text only if the user asked for it with the
 * hexadecimal switch); `viewModes` keeps "hex" for it so older versions open
 * it in hex. A property list or XML shows Hex when asked, else Tree or Raw
 * text. Every other document: `viewModes` alone.
 */
export function displayOf(
  document: DocumentSummary | null | undefined,
  viewMode: ViewMode | undefined,
  structureMode: StructureMode | null,
): Display {
  if (isBinaryPlist(document)) return structureMode === "tree" ? "tree" : viewMode === "text" ? "text" : "hex";
  if (viewMode === "hex" && canShowHex(document)) return "hex";
  return structureMode === "tree" ? "tree" : "text";
}

/**
 * The view and structure modes a document starts with from a saved session.
 * The precedence is fixed here, per kind of document:
 * - property list and XML: `structureModes` decides Tree or Raw; `viewModes` decides Raw text or Hex;
 * - binary property list: `structureModes` decides; `viewModes` is ignored (it always opens in Hex when not in Tree);
 * - every other document: `viewModes` alone.
 */
export function restoredModes(
  document: DocumentSummary,
  savedView: string | undefined,
  savedStructure: string | undefined,
): { viewMode: ViewMode; structureMode?: StructureMode } {
  const structure = document.capabilities?.structure;
  const chosen = savedStructure === "tree" || savedStructure === "raw" ? savedStructure : undefined;
  const view: ViewMode = savedView === "hex" && canShowHex(document) ? "hex" : "text";
  if (!structure) return { viewMode: view };
  if (structure.kind === "bplist") return chosen ? { viewMode: "hex", structureMode: chosen } : { viewMode: "hex" };
  return chosen ? { viewMode: view, structureMode: chosen } : { viewMode: view };
}

/** The view mode saved for a document: always "hex" for a binary property list, so older versions open it in hex. */
export function savedViewMode(document: DocumentSummary, viewMode: ViewMode | undefined): ViewMode {
  return isBinaryPlist(document) ? "hex" : viewMode ?? "text";
}
