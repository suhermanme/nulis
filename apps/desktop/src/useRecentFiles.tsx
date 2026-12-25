import { useState, type ReactNode } from "react";
import { Picker } from "./Picker";
import { loadRecentFiles, saveRecentFiles, withRecentFile } from "./preferences";
import { baseName, folderName } from "./workbenchDefaults";

/** Recent Files: the list kept in local storage and the Open Recent picker. */
export function useRecentFiles({ openPath, requestClear, setStatus }: {
  /** Opens a file by path; false when it could not be opened. */
  openPath: (path: string) => Promise<boolean>;
  /** The picker's Clear Recent Files button, routed through the command. */
  requestClear: () => void;
  setStatus: (status: string) => void;
}): {
  recentFiles: string[];
  rememberRecent: (path: string, replaced?: string) => void;
  openRecent: () => void;
  openRecentPath: (path: string) => Promise<void>;
  clearRecent: () => void;
  recentPicker: ReactNode;
} {
  const [recentFiles, setRecentFiles] = useState(loadRecentFiles);
  const [recentOpen, setRecentOpen] = useState(false);
  const [recentQuery, setRecentQuery] = useState("");
  const rememberRecent = (path: string, replaced?: string) => {
    setRecentFiles((current) => {
      const next = withRecentFile(current, path, replaced);
      saveRecentFiles(next);
      return next;
    });
  };
  const openRecent = () => {
    if (recentFiles.length === 0) { setStatus("No recent files yet"); return; }
    setRecentQuery("");
    setRecentOpen(true);
  };
  const openRecentPath = async (path: string) => {
    setRecentOpen(false);
    if (await openPath(path)) return;
    setRecentFiles((current) => {
      const next = current.filter((item) => item !== path);
      saveRecentFiles(next);
      return next;
    });
    setStatus(`Could not open ${baseName(path)}; it was removed from Recent Files`);
  };
  const clearRecent = () => {
    setRecentFiles([]);
    saveRecentFiles([]);
    setRecentOpen(false);
    setStatus("Recent files cleared");
  };
  const recentNeedle = recentQuery.trim().toLocaleLowerCase();
  const recentMatches = recentNeedle
    ? recentFiles.filter((path) => path.toLocaleLowerCase().includes(recentNeedle)) : recentFiles;
  const recentPicker = recentOpen ? <Picker label="Open Recent" searchLabel="Search recent files" placeholder="Type part of a file name or folder"
    query={recentQuery} onQuery={setRecentQuery} emptyText="No matching files"
    items={recentMatches.map((path) => ({ key: path, title: baseName(path), detail: folderName(path), tooltip: path }))}
    onChoose={(item) => void openRecentPath(item.key)} onClose={() => setRecentOpen(false)}
    footer={<button type="button" onClick={requestClear}>Clear Recent Files</button>} /> : null;
  return { recentFiles, rememberRecent, openRecent, openRecentPath, clearRecent, recentPicker };
}
