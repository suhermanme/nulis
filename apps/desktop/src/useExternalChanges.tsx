import { useEffect, useRef, useState, type ReactNode } from "react";
import type { DocumentSummary, ExternalChange } from "./contracts";
import { keepFocusInDialog } from "./dialogFocus";
import { errorMessage } from "./errors";
import { executeCommand } from "./ipc";

const EXTERNAL_CHECK_INTERVAL_MS = 3000;

/**
 * Files changed or removed by other programs: the check while the window is in
 * front, File ▸ Reload from Disk, and the dialog that asks what to keep.
 */
export function useExternalChanges({ desktopShell, sessionReady, documents, upsertDocument, closeDocument, setStatus }: {
  desktopShell: boolean;
  sessionReady: boolean;
  documents: DocumentSummary[];
  upsertDocument: (updated: DocumentSummary) => void;
  closeDocument: (documentId: string) => void;
  setStatus: (status: string) => void;
}): {
  /** Bumped per document on reload, so its views read it afresh. */
  documentEpochs: Record<string, number>;
  requestReload: (document: DocumentSummary | null | undefined) => void;
  externalDialog: ReactNode;
} {
  const documentsRef = useRef(documents);
  documentsRef.current = documents;
  // Bumped when a document is reloaded from disk, so its views read it afresh.
  const [documentEpochs, setDocumentEpochs] = useState<Record<string, number>>({});
  const [externalPrompt, setExternalPrompt] = useState<{
    kind: "modified" | "deleted" | "confirmReload"; document: DocumentSummary;
  } | null>(null);
  // Outside changes already asked about, so each is asked once and a later one again.
  const promptedChanges = useRef(new Set<string>());
  const externalPromptRef = useRef(externalPrompt);
  externalPromptRef.current = externalPrompt;
  const checkExternalRef = useRef<() => Promise<void>>(async () => undefined);
  // Other programs may change open files: check when the window comes back
  // to the front and every few seconds while it is in front.
  useEffect(() => {
    if (!desktopShell || !sessionReady) return;
    const check = () => { void checkExternalRef.current(); };
    const timer = window.setInterval(() => { if (document.hasFocus()) check(); }, EXTERNAL_CHECK_INTERVAL_MS);
    window.addEventListener("focus", check);
    check();
    return () => { window.clearInterval(timer); window.removeEventListener("focus", check); };
  }, [desktopShell, sessionReady]);

  const promptKey = (change: ExternalChange) => `${change.documentId}:${change.kind}:${change.stamp}`;
  const forgetPrompts = (documentId: string) => {
    for (const key of [...promptedChanges.current]) if (key.startsWith(`${documentId}:`)) promptedChanges.current.delete(key);
  };

  /** Replaces a document's text with its file as it is now. */
  const reloadDocument = async (documentId: string, discard: boolean) => {
    try {
      const reloaded = await executeCommand<DocumentSummary>({
        id: "file.reload", context: { windowId: "main", documentId }, arguments: { discard },
      });
      if (reloaded) upsertDocument(reloaded);
      forgetPrompts(documentId);
      setDocumentEpochs((current) => ({ ...current, [documentId]: (current[documentId] ?? 0) + 1 }));
      setStatus(`Reloaded ${reloaded?.name ?? "the file"} from disk`);
    } catch (error: unknown) {
      setStatus(errorMessage(error, "Could not reload the file"));
    }
  };

  /** File ▸ Reload from Disk: asks first when unsaved edits would be lost. */
  const requestReload = (document: DocumentSummary | null | undefined) => {
    if (!document?.sourcePath) { setStatus("Only a file on this computer can be reloaded"); return; }
    if (document.dirty) setExternalPrompt({ kind: "confirmReload", document });
    else void reloadDocument(document.documentId, false);
  };

  const keepEditorVersion = async (documentId: string) => {
    try {
      const kept = await executeCommand<DocumentSummary>({
        id: "editor.keepExternalVersion", context: { windowId: "main", documentId }, arguments: {},
      });
      if (kept) upsertDocument(kept);
      setStatus("Kept the version in the editor; saving will replace the file");
    } catch (error: unknown) {
      setStatus(errorMessage(error, "Could not keep the editor's version"));
    }
  };

  const decideExternal = async (choice: "reload" | "keep" | "close" | "cancel") => {
    const prompt = externalPrompt;
    setExternalPrompt(null);
    if (!prompt || choice === "cancel") return;
    const { documentId } = prompt.document;
    if (choice === "reload") await reloadDocument(documentId, true);
    else if (choice === "keep") await keepEditorVersion(documentId);
    else closeDocument(documentId);
  };

  /** Asks the core which open files were changed by other programs. */
  const checkExternalChanges = async () => {
    if (externalPromptRef.current || !sessionReady) return;
    try {
      const changes = await executeCommand<ExternalChange[]>({
        id: "editor.externalChanges", context: { windowId: "main" }, arguments: {},
      });
      if (!Array.isArray(changes)) return;
      const next = changes.find((change) => !promptedChanges.current.has(promptKey(change)));
      const document = next && documentsRef.current.find((item) => item.documentId === next.documentId);
      if (!next || !document) return;
      promptedChanges.current.add(promptKey(next));
      setExternalPrompt({ kind: next.kind, document: { ...document, dirty: next.dirty } });
    } catch {
      // A failed check is retried on the next focus or tick.
    }
  };
  checkExternalRef.current = checkExternalChanges;

  const externalDialog = externalPrompt ? <div className="decision-backdrop">
    <section className="decision-dialog" role="dialog" aria-modal="true" aria-labelledby="external-title"
      aria-describedby="external-detail"
      onKeyDown={(event) => {
        keepFocusInDialog(event);
        if (event.key === "Escape") void decideExternal(externalPrompt.kind === "confirmReload" ? "cancel" : "keep");
      }}>
      {externalPrompt.kind === "deleted" ? <>
        <h2 id="external-title">{externalPrompt.document.name} was deleted or moved</h2>
        <p id="external-detail">Another program removed the file. Keep it open to save it again, or close it.</p>
        <div className="decision-actions">
          <button type="button" onClick={() => void decideExternal("close")}>Close</button>
          <button autoFocus className="primary" type="button" onClick={() => void decideExternal("keep")}>Keep Open</button>
        </div>
      </> : externalPrompt.kind === "modified" ? <>
        <h2 id="external-title">{externalPrompt.document.name} was changed by another program</h2>
        <p id="external-detail">{externalPrompt.document.dirty
          ? "Reloading shows the new version and discards your unsaved edits. Keeping yours means saving will replace the other program's changes."
          : "Reload to show the new version, or keep the version in the editor."}</p>
        <div className="decision-actions">
          <button type="button" onClick={() => void decideExternal("keep")}>Keep Mine</button>
          <button autoFocus className="primary" type="button" onClick={() => void decideExternal("reload")}>
            {externalPrompt.document.dirty ? "Discard Edits and Reload" : "Reload"}</button>
        </div>
      </> : <>
        <h2 id="external-title">Reload {externalPrompt.document.name} from disk?</h2>
        <p id="external-detail">Your unsaved edits will be lost.</p>
        <div className="decision-actions">
          <button autoFocus type="button" onClick={() => void decideExternal("cancel")}>Cancel</button>
          <button className="primary" type="button" onClick={() => void decideExternal("reload")}>Discard Edits and Reload</button>
        </div>
      </>}
    </section>
  </div> : null;
  return { documentEpochs, requestReload, externalDialog };
}
