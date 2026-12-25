import { useState, type ReactNode } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import type { DocumentSummary, WorkspaceDirectory, WorkspaceEntry, WorkspaceSummary } from "./contracts";
import { errorMessage } from "./errors";
import { executeCommand } from "./ipc";
import { comparablePath } from "./workbenchDefaults";

/** The most entries listed for one folder of the tree. */
export const EXPLORER_ENTRY_LIMIT = 500;
const MAX_LOADED_WORKSPACE_DIRECTORIES = 256;

/**
 * The open folder: its listing, which folders of the tree are expanded, the
 * documents opened from it, and the tree drawn in the Files panel.
 */
export function useWorkspaceFolder({ sessionReady, documents, showDocument, addDocument, showFolderPanel, setStatus }: {
  sessionReady: boolean;
  documents: DocumentSummary[];
  showDocument: (documentId: string) => void;
  addDocument: (created: DocumentSummary) => void;
  /** Shows the Files panel on its Folder tab. */
  showFolderPanel: () => void;
  setStatus: (status: string) => void;
}) {
  const [workspace, setWorkspace] = useState<WorkspaceSummary | null>(null);
  const [workspaceDirectories, setWorkspaceDirectories] = useState<Record<string, WorkspaceDirectory>>({});
  const [expandedDirectories, setExpandedDirectories] = useState<string[]>([]);
  const [workspaceDocumentIds, setWorkspaceDocumentIds] = useState<Record<string, string>>({});

  const openWorkspace = async () => {
    if (!sessionReady) { setStatus("Restoring the previous session…"); return; }
    try {
      const selected = await open({ multiple: false, directory: true });
      if (typeof selected !== "string") return;
      setStatus("Opening workspace…");
      const openedWorkspace = await executeCommand<WorkspaceSummary>({
        id: "workspace.open", context: { windowId: "main" }, arguments: { root: selected },
      });
      const listing = await executeCommand<WorkspaceDirectory>({
        id: "workspace.list", context: { windowId: "main" },
        arguments: { path: "", maxEntries: EXPLORER_ENTRY_LIMIT },
      });
      setWorkspace(openedWorkspace);
      setWorkspaceDirectories({ "": listing });
      setExpandedDirectories([]);
      setWorkspaceDocumentIds({});
      showFolderPanel();
      setStatus(`Opened ${openedWorkspace.name}`);
    } catch (error: unknown) {
      setStatus(errorMessage(error, "Could not open workspace"));
    }
  };

  const closeWorkspace = async () => {
    try {
      await executeCommand({
        id: "workspace.close", context: { windowId: "main" }, arguments: {},
      });
      setWorkspace(null);
      setWorkspaceDirectories({});
      setExpandedDirectories([]);
      setWorkspaceDocumentIds({});
      setStatus("Workspace closed");
    } catch (error: unknown) {
      setStatus(errorMessage(error, "Could not close workspace"));
    }
  };

  const toggleWorkspaceDirectory = async (path: string) => {
    if (expandedDirectories.includes(path)) {
      setExpandedDirectories((current) => current.filter((entry) => entry !== path));
      return;
    }
    if (!workspaceDirectories[path]
      && Object.keys(workspaceDirectories).length >= MAX_LOADED_WORKSPACE_DIRECTORIES) {
      setStatus(`Explorer directory limit (${MAX_LOADED_WORKSPACE_DIRECTORIES}) reached`);
      return;
    }
    setExpandedDirectories((current) => [...current, path]);
    if (workspaceDirectories[path]) return;
    try {
      const listing = await executeCommand<WorkspaceDirectory>({
        id: "workspace.list", context: { windowId: "main" },
        arguments: { path, maxEntries: EXPLORER_ENTRY_LIMIT },
      });
      setWorkspaceDirectories((current) => ({ ...current, [path]: listing }));
    } catch (error: unknown) {
      setExpandedDirectories((current) => current.filter((entry) => entry !== path));
      setStatus(errorMessage(error, "Could not list folder"));
    }
  };

  const openWorkspaceFile = async (entry: WorkspaceEntry) => {
    const existingId = workspaceDocumentIds[entry.relativePath];
    if (existingId && documents.some((document) => document.documentId === existingId)) {
      showDocument(existingId);
      return;
    }
    const expectedPath = workspace
      ? `${comparablePath(workspace.root)}/${comparablePath(entry.relativePath)}`
      : null;
    const restoredDocument = expectedPath ? documents.find(
      (document) => document.sourcePath && comparablePath(document.sourcePath) === expectedPath,
    ) : undefined;
    if (restoredDocument) {
      setWorkspaceDocumentIds((current) => ({
        ...current,
        [entry.relativePath]: restoredDocument.documentId,
      }));
      showDocument(restoredDocument.documentId);
      return;
    }
    try {
      const opened = await executeCommand<DocumentSummary>({
        id: "workspace.openFile", context: { windowId: "main" },
        arguments: { path: entry.relativePath },
      });
      setWorkspaceDocumentIds((current) => ({ ...current, [entry.relativePath]: opened.documentId }));
      addDocument(opened);
      setStatus(`Opened ${entry.name}`);
    } catch (error: unknown) {
      setStatus(errorMessage(error, "Could not open workspace file"));
    }
  };

  /** A closed document is no longer the one a tree entry opens. */
  const forgetWorkspaceDocument = (documentId: string) => {
    setWorkspaceDocumentIds((current) => Object.fromEntries(
      Object.entries(current).filter(([, value]) => value !== documentId),
    ));
  };

  const renderWorkspaceEntries = (path: string, depth = 0): ReactNode => {
    const directory = workspaceDirectories[path];
    if (!directory) {
      return <div className="tree-loading" style={{ paddingLeft: 12 + depth * 14 }}>Loading…</div>;
    }
    return <>
      {directory.entries.map((entry) => {
        const isDirectory = entry.kind === "directory";
        const expanded = isDirectory && expandedDirectories.includes(entry.relativePath);
        return <div key={entry.relativePath}>
          <button
            className={`tree-row ${entry.kind}`}
            type="button"
            style={{ paddingLeft: 8 + depth * 14 }}
            disabled={entry.kind === "symlink" || entry.kind === "other"}
            aria-expanded={isDirectory ? expanded : undefined}
            title={entry.kind === "symlink" ? "Symlinks are shown but not traversed" : entry.relativePath}
            onClick={() => {
              if (isDirectory) void toggleWorkspaceDirectory(entry.relativePath);
              if (entry.kind === "file") void openWorkspaceFile(entry);
            }}
          >
            <span className="tree-icon" aria-hidden="true">{isDirectory ? (expanded ? "▾" : "▸") : entry.kind === "file" ? "·" : "↗"}</span>
            <span className="tree-name">{entry.name}</span>
            {entry.byteLen ? <span className="tree-size">{entry.byteLen}</span> : null}
          </button>
          {expanded ? renderWorkspaceEntries(entry.relativePath, depth + 1) : null}
        </div>;
      })}
      {directory.truncated ? <p className="tree-limit">First {EXPLORER_ENTRY_LIMIT} entries shown</p> : null}
    </>;
  };

  return {
    workspace, setWorkspace, setWorkspaceDirectories,
    openWorkspace, closeWorkspace, openWorkspaceFile, forgetWorkspaceDocument, renderWorkspaceEntries,
  };
}
