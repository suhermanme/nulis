import { useEffect, useRef, useState } from "react";
import type { DocumentSummary, StructureMode } from "./contracts";

/**
 * Tree or Raw for each document with a tree view (ADR-0027). For a binary
 * property list, "raw" is its other view, Hex.
 *
 * The mode shown is a temporary Raw reveal when one is active, else the
 * user's explicit choice, else the language's default. Only explicit choices
 * are remembered in the session; a reveal lasts until the user clicks Tree.
 */
export function structureModeOf(
  document: DocumentSummary | null | undefined,
  chosen: Readonly<Record<string, StructureMode>>,
  revealed: Readonly<Record<string, true>>,
): StructureMode | null {
  const structure = document?.capabilities?.structure;
  if (!document || !structure) return null;
  if (revealed[document.documentId]) return "raw";
  return chosen[document.documentId] ?? structure.defaultMode;
}

export function useStructureModes(activeDocument: DocumentSummary | null) {
  const [chosenModes, setChosenModes] = useState<Record<string, StructureMode>>({});
  const [revealed, setRevealed] = useState<Record<string, true>>({});
  // Requests for the text editor, held until it has mounted in place of Tree.
  const pending = useRef<{ documentId: string; deliver: () => void }[]>([]);

  const modeOf = (document: DocumentSummary | null | undefined) => structureModeOf(document, chosenModes, revealed);

  /** An explicit choice, from the switch or its command: remembered, and it ends a reveal. */
  const chooseMode = (documentId: string, mode: StructureMode) => {
    setChosenModes((current) => current[documentId] === mode ? current : { ...current, [documentId]: mode });
    setRevealed((current) => {
      if (!current[documentId]) return current;
      const rest = { ...current };
      delete rest[documentId];
      return rest;
    });
  };

  /** Shows Raw for now, without remembering it. */
  const revealRaw = (documentId: string) => {
    setRevealed((current) => current[documentId] ? current : { ...current, [documentId]: true });
  };

  /**
   * Runs `deliver` once the document's text editor is showing: at once in
   * Raw, or after a temporary switch from Tree. The text editor ignores a
   * request that is already there when it mounts, so it is sent afterwards.
   */
  const inRaw = (document: DocumentSummary, deliver: () => void) => {
    if (modeOf(document) !== "tree") { deliver(); return; }
    pending.current.push({ documentId: document.documentId, deliver });
    revealRaw(document.documentId);
  };

  const activeId = activeDocument?.documentId;
  const activeMode = modeOf(activeDocument);
  // Runs after the text editor's own mount effects, so it sees the requests as new.
  useEffect(() => {
    if (activeMode === "tree" || pending.current.length === 0) return;
    const ready = pending.current.filter((item) => item.documentId === activeId);
    pending.current = pending.current.filter((item) => item.documentId !== activeId);
    for (const item of ready) item.deliver();
  }, [activeId, activeMode]);

  return { chosenModes, setChosenModes, modeOf, chooseMode, revealRaw, inRaw };
}
