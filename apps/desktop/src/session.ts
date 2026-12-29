import type { DocumentSummary, StructureMode, WorkbenchSession } from "./contracts";
import { executeCommand } from "./ipc";
import { restoredModes, savedViewMode } from "./documentDisplay";
import {
  PENDING_PREFIX, documentReference, documentTab, nextPaneId, nextTabId, tabsFromSession, tabsToSession, viewCount,
  type WorkTab,
} from "./layout";

/**
 * Reopens a session's files, each on its own: one that is gone is left out and
 * the rest still open. An untitled tab keeps a pending place until its
 * checkpoint is restored or discarded.
 */
export async function reopenSessionDocuments(restored: WorkbenchSession): Promise<{
  /** The files reopened, once each. */
  reopened: DocumentSummary[];
  /** Each reference that resolved, to its document ID or pending placeholder. */
  resolved: Map<string, string>;
  /** How many references named a file on disk. */
  pathCount: number;
}> {
  // Each reference restores independently; only missing leaves are removed.
  const reopened: DocumentSummary[] = [];
  const resolved = new Map<string, string>();
  const references = [...new Set(restored.documents)];
  // The core has documents open already when the window is drawn again after
  // it failed. They are shown as they are, unsaved edits included.
  const alreadyOpen = await executeCommand<DocumentSummary[]>({
    id: "editor.summaries", context: { windowId: "main" }, arguments: {},
  }).then((summaries) => Array.isArray(summaries) ? summaries : [], () => []);
  for (const reference of references) {
    if (reference.startsWith("recovery:")) {
      const open = alreadyOpen.find((document) => documentReference(document) === reference);
      if (open) {
        reopened.push(open);
        resolved.set(reference, open.documentId);
        continue;
      }
      // An untitled tab keeps its place until its checkpoint is restored or discarded.
      resolved.set(reference, `${PENDING_PREFIX}${reference.slice("recovery:".length)}`);
      continue;
    }
    if (!reference.startsWith("path:")) continue;
    try {
      let opened = await executeCommand<DocumentSummary>({
        id: "file.open", context: { windowId: "main" }, arguments: { path: reference.slice("path:".length) },
      });
      const chosenLanguage = restored.languages?.[reference];
      if (chosenLanguage && chosenLanguage !== opened.languageId) {
        // A language that is no longer available leaves detection in place.
        const updated = await executeCommand<DocumentSummary>({
          id: "language.set", context: { windowId: "main", documentId: opened.documentId },
          arguments: { languageId: chosenLanguage },
        }).catch(() => null);
        if (updated) opened = updated;
      }
      if (!reopened.some((document) => document.documentId === opened.documentId)) reopened.push(opened);
      resolved.set(reference, opened.documentId);
    } catch {
      // One unavailable file does not prevent the remaining session from restoring.
    }
  }
  for (const open of alreadyOpen) {
    if (!reopened.some((document) => document.documentId === open.documentId)) reopened.push(open);
  }
  const pathCount = references.filter((reference) => reference.startsWith("path:")).length;
  return { reopened, resolved, pathCount };
}

/**
 * The tabs, active tab and view modes a restored session starts with. A
 * reopened file that no saved layout shows gets a tab of its own.
 */
export function restoredLayout(
  restored: WorkbenchSession, reopened: readonly DocumentSummary[], resolved: ReadonlyMap<string, string>,
): {
  tabs: WorkTab[];
  activeTabId: string | null;
  viewModes: Record<string, "text" | "hex">;
  /** Tree or Raw, only for documents whose mode the user chose. */
  structureModes: Record<string, StructureMode>;
} {
  // The precedence of viewModes and structureModes is fixed in `restoredModes`.
  const modesOf = (document: DocumentSummary) => {
    const reference = documentReference(document) ?? "";
    return restoredModes(document, restored.viewModes[reference], restored.structureModes?.[reference]);
  };
  let restoredTabs = tabsFromSession(restored, (reference) => resolved.get(reference) ?? null);
  for (const document of reopened) {
    if (viewCount(restoredTabs, document.documentId) > 0) continue;
    restoredTabs = [...restoredTabs,
      documentTab(nextTabId(restoredTabs), nextPaneId(restoredTabs), document.documentId)];
  }
  return {
    tabs: restoredTabs,
    activeTabId: restoredTabs.find((tab) => tab.id === restored.activeLayout)?.id ?? restoredTabs[0]?.id ?? null,
    viewModes: Object.fromEntries(reopened.map((document) => [document.documentId, modesOf(document).viewMode])),
    structureModes: Object.fromEntries(reopened.flatMap((document) => {
      const mode = modesOf(document).structureMode;
      return mode ? [[document.documentId, mode]] : [];
    })),
  };
}

/** The session to save for the workbench as it is now. */
export function sessionToSave({
  tabs, documents, activeTabId, workspaceRoot, sidebarVisible, sidebarWidth, activePanel, viewModes,
  structureModes = {},
}: {
  tabs: readonly WorkTab[];
  documents: readonly DocumentSummary[];
  activeTabId: string | null;
  workspaceRoot: string | null;
  sidebarVisible: boolean;
  sidebarWidth: number;
  activePanel: WorkbenchSession["activePanel"];
  viewModes: Record<string, "text" | "hex">;
  /** Explicit Tree or Raw choices by document ID; a temporary reveal is not one. */
  structureModes?: Record<string, StructureMode>;
}): WorkbenchSession {
  const stored = tabsToSession(tabs, documents);
  const session: WorkbenchSession = {
    schemaVersion: 2,
    workspaceRoot,
    documents: stored.documents,
    layouts: stored.layouts,
    activeLayout: stored.layouts.some((tab) => tab.id === activeTabId)
      ? activeTabId : stored.layouts[0]?.id ?? null,
    sidebarVisible,
    sidebarWidth,
    activePanel,
    viewModes: Object.fromEntries(documents.flatMap((document) => {
      const reference = documentReference(document);
      return reference && stored.documents.includes(reference)
        ? [[reference, savedViewMode(document, viewModes[document.documentId])]] : [];
    })),
  };
  // Languages chosen with View As come back on the next start.
  const languages = Object.fromEntries(documents.flatMap((document) => {
    const reference = documentReference(document);
    return reference && document.languageOverride && document.languageId && stored.documents.includes(reference)
      ? [[reference, document.languageId]] : [];
  }));
  if (Object.keys(languages).length > 0) session.languages = languages;
  // Only a mode the user chose with the switch is remembered.
  const modes = Object.fromEntries(documents.flatMap((document) => {
    const reference = documentReference(document);
    const mode = structureModes[document.documentId];
    return reference && mode && document.capabilities?.structure && stored.documents.includes(reference)
      ? [[reference, mode]] : [];
  }));
  if (Object.keys(modes).length > 0) session.structureModes = modes;
  return session;
}
