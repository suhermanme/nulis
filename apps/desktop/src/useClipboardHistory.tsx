import { useState, type ReactNode } from "react";
import type { DocumentSummary } from "./contracts";
import { Picker } from "./Picker";

const MAX_CLIPBOARD_HISTORY = 20;
/** Longer copies are left out of the history to keep its memory small. */
const MAX_HISTORY_TEXT = 1024 * 1024;

/** The first line of copied text, shortened for a list. */
function clipPreview(text: string): string {
  const line = text.trim().split(/\r\n|\r|\n/, 1)[0] ?? "";
  const preview = line.length > 80 ? `${line.slice(0, 80)}…` : line;
  return preview || "(spaces only)";
}

/**
 * Paste from History: what was copied in this session, the picker that lists
 * it, and the request that inserts a chosen entry into the active editor.
 */
export function useClipboardHistory({ activeDocument, viewModes, setStatus }: {
  activeDocument: DocumentSummary | undefined;
  viewModes: Record<string, "text" | "hex">;
  setStatus: (status: string) => void;
}): {
  rememberClipboard: (text: string) => void;
  openClipboardHistory: () => void;
  insertRequest: { id: number; text: string } | undefined;
  historyPicker: ReactNode;
} {
  const [clipboardHistory, setClipboardHistory] = useState<string[]>([]);
  const [historyOpen, setHistoryOpen] = useState(false);
  const [historyQuery, setHistoryQuery] = useState("");
  const [insertRequest, setInsertRequest] = useState<{ id: number; text: string } | undefined>(undefined);
  const rememberClipboard = (text: string) => {
    if (!text || text.length > MAX_HISTORY_TEXT) return;
    setClipboardHistory((current) => [text, ...current.filter((item) => item !== text)].slice(0, MAX_CLIPBOARD_HISTORY));
  };
  const openClipboardHistory = () => {
    if (!activeDocument || viewModes[activeDocument.documentId] === "hex") { setStatus("Open a text document first"); return; }
    if (clipboardHistory.length === 0) { setStatus("Nothing copied in this session yet"); return; }
    setHistoryQuery("");
    setHistoryOpen(true);
  };
  const pasteFromHistory = (text: string) => {
    setHistoryOpen(false);
    setInsertRequest((current) => ({ id: (current?.id ?? 0) + 1, text }));
  };
  const historyPicker = historyOpen ? <Picker label="Paste from History" searchLabel="Search clipboard history" placeholder="Type part of the text"
    query={historyQuery} onQuery={setHistoryQuery} emptyText="Nothing copied in this session yet"
    items={clipboardHistory
      .map((text, index) => ({ key: String(index), text, title: clipPreview(text),
        detail: `${text.length.toLocaleString()} ${text.length === 1 ? "character" : "characters"}` }))
      .filter((item) => item.text.toLocaleLowerCase().includes(historyQuery.trim().toLocaleLowerCase()))}
    onChoose={(item) => pasteFromHistory(item.text)} onClose={() => setHistoryOpen(false)}
    footer={<button type="button" onClick={() => { setClipboardHistory([]); setHistoryOpen(false); setStatus("Clipboard history cleared"); }}>
      Clear History</button>} /> : null;
  return { rememberClipboard, openClipboardHistory, insertRequest, historyPicker };
}
