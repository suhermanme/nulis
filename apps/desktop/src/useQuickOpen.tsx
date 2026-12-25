import { useState, type ReactNode } from "react";
import type { DocumentSummary, WorkspaceEntry, WorkspaceFileList, WorkspaceSummary } from "./contracts";
import { errorMessage } from "./errors";
import { executeCommand } from "./ipc";
import { Picker, type PickerItem } from "./Picker";
import { rankMatches } from "./quickOpen";
import { baseName, folderName } from "./workbenchDefaults";

const MAX_QUICK_OPEN_RESULTS = 50;

/** Quick Open: one picker over the open files, the folder's files, and recent files. */
export function useQuickOpen({ documents, workspace, recentFiles, showDocument, openWorkspaceFile, openRecentPath, setStatus }: {
  documents: DocumentSummary[];
  workspace: WorkspaceSummary | null;
  recentFiles: string[];
  showDocument: (documentId: string) => void;
  openWorkspaceFile: (entry: WorkspaceEntry) => Promise<void>;
  openRecentPath: (path: string) => Promise<void>;
  setStatus: (status: string) => void;
}): { openQuickOpen: () => void; quickPicker: ReactNode } {
  const [quickOpen, setQuickOpen] = useState<{ files: string[]; truncated: boolean; loading: boolean } | null>(null);
  const [quickQuery, setQuickQuery] = useState("");
  const openQuickOpen = () => {
    setQuickQuery("");
    setQuickOpen({ files: [], truncated: false, loading: Boolean(workspace) });
    if (!workspace) return;
    void executeCommand<WorkspaceFileList>({ id: "workspace.listFiles", context: { windowId: "main" }, arguments: {} })
      .then((listing) => setQuickOpen((current) => current && {
        files: listing?.files ?? [], truncated: listing?.truncated ?? false, loading: false,
      }))
      .catch((error: unknown) => {
        setQuickOpen((current) => current && { ...current, loading: false });
        setStatus(errorMessage(error, "Could not list the folder"));
      });
  };
  // Quick Open: open files first, then the folder's files, then recent files.
  const quickCandidates = quickOpen ? (() => {
    const seen = new Set<string>();
    const entries: Array<PickerItem & { name: string; path: string; open(): Promise<unknown> | void }> = [];
    for (const document of documents) {
      const path = document.sourcePath ?? document.name;
      seen.add(path);
      entries.push({ key: `open:${document.documentId}`, title: document.name, detail: "Open", tooltip: path,
        name: document.name, path, open: () => showDocument(document.documentId) });
    }
    if (workspace) {
      const separator = workspace.root.includes("\\") ? "\\" : "/";
      for (const relative of quickOpen.files) {
        const path = `${workspace.root.replace(/[\\/]$/, "")}${separator}${relative}`;
        if (seen.has(path)) continue;
        seen.add(path);
        const name = baseName(relative);
        entries.push({ key: `folder:${relative}`, title: name, detail: folderName(relative) === relative ? workspace.name : folderName(relative),
          tooltip: path, name, path: relative,
          open: () => openWorkspaceFile({ name, relativePath: relative, kind: "file" }) });
      }
    }
    for (const path of recentFiles) {
      if (seen.has(path)) continue;
      seen.add(path);
      entries.push({ key: `recent:${path}`, title: baseName(path), detail: `Recent · ${folderName(path)}`, tooltip: path,
        name: baseName(path), path, open: () => openRecentPath(path) });
    }
    return entries;
  })() : [];
  const quickMatches = rankMatches(quickCandidates, quickQuery, (entry) => entry, MAX_QUICK_OPEN_RESULTS);
  const quickPicker = quickOpen ? <Picker label="Quick Open" searchLabel="Search files" placeholder="Type part of a file name"
    query={quickQuery} onQuery={setQuickQuery} items={quickMatches}
    emptyText={quickOpen.loading ? "Listing the folder…" : "No matching files"}
    onChoose={(item) => { setQuickOpen(null); void item.open(); }} onClose={() => setQuickOpen(null)}
    footer={quickOpen.truncated ? <small>Only the first {quickOpen.files.length.toLocaleString()} files of the folder are listed</small> : undefined} /> : null;
  return { openQuickOpen, quickPicker };
}
