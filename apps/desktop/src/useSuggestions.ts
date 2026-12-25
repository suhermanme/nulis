import { useCallback, useEffect, useLayoutEffect, useRef, useState, type RefObject } from "react";
import type { CompletionList, SuggestSettings, ViewportSnapshot } from "./contracts";
import { executeCommand } from "./ipc";

/**
 * The suggestions list of one editor view: asking the core after typing has
 * been applied, keeping the list for the revision it was asked for, accepting
 * an entry as an edit, and placing the list under the primary caret.
 */
export function useSuggestions({
  documentId, readOnly, suggest, viewDomId, editChainRef, editRevisionRef, queueEdit, onStatus,
  surfaceRef, snapshot, scrollTop,
}: {
  documentId: string;
  readOnly: boolean;
  suggest: SuggestSettings;
  viewDomId: string;
  /** The typed-edit queue; a request waits for the edits before it. */
  editChainRef: RefObject<Promise<unknown>>;
  /** The revision the last applied edit produced. */
  editRevisionRef: RefObject<string | null>;
  queueEdit: (id: "completion.accept", details: Record<string, unknown>) => Promise<unknown>;
  onStatus: (message: string) => void;
  surfaceRef: RefObject<HTMLDivElement | null>;
  /** The list follows the caret when the view redraws or scrolls. */
  snapshot: ViewportSnapshot | null;
  scrollTop: number;
}) {
  // Suggestions: one list at a time, for the revision it was asked for.
  const [completion, setCompletion] = useState<{ list: CompletionList; index: number } | null>(null);
  const [completionAt, setCompletionAt] = useState<{ left: number; top: number }>({ left: 0, top: 0 });
  const completionRequestRef = useRef(0);
  const completionTimerRef = useRef<number | null>(null);
  const completionListId = `${viewDomId}-suggestions`;
  const closeCompletion = useCallback(() => {
    completionRequestRef.current += 1;
    if (completionTimerRef.current !== null) window.clearTimeout(completionTimerRef.current);
    completionTimerRef.current = null;
    setCompletion(null);
  }, []);
  /**
   * Asks the core for suggestions once pending typing has been applied.
   * `shortcut`: always, even for no typed word. `typing`: only for a word of
   * `minChars`. `refresh`: the list is open; it closes when the word is gone.
   */
  const requestCompletion = useCallback((mode: "shortcut" | "typing" | "refresh") => {
    if (readOnly) return;
    const id = completionRequestRef.current + 1;
    completionRequestRef.current = id;
    void editChainRef.current.then(async () => {
      const revision = editRevisionRef.current;
      if (id !== completionRequestRef.current || revision === null) return;
      try {
        const list = await executeCommand<CompletionList>({
          id: "completion.request",
          context: { windowId: "main", documentId: documentId },
          arguments: { expectedRevision: revision, requestId: id, explicit: mode !== "typing", minPrefix: suggest.minChars },
        });
        // An answer for an older request or revision is dropped.
        if (id !== completionRequestRef.current || list.revision !== editRevisionRef.current) return;
        const keep = list.items.length > 0 && (mode === "shortcut" || list.prefix.length > 0);
        setCompletion(keep ? { list, index: 0 } : null);
        if (mode === "shortcut" && list.items.length === 0) onStatus("No suggestions");
      } catch {
        // The document changed while asking; the next keystroke asks again.
      }
    });
  }, [documentId, onStatus, readOnly, suggest.minChars]);
  const scheduleCompletion = useCallback((mode: "typing" | "refresh") => {
    if (completionTimerRef.current !== null) window.clearTimeout(completionTimerRef.current);
    completionTimerRef.current = window.setTimeout(() => {
      completionTimerRef.current = null;
      requestCompletion(mode);
    }, mode === "refresh" ? 0 : suggest.delayMs);
  }, [requestCompletion, suggest.delayMs]);
  const acceptCompletion = useCallback(async (index: number) => {
    const current = completion;
    const item = current?.list.items[index];
    closeCompletion();
    if (!current || !item) return;
    if (current.list.revision !== editRevisionRef.current) {
      requestCompletion("refresh");
      return;
    }
    try {
      await queueEdit("completion.accept", {
        replaceStart: current.list.replaceStart, replaceEnd: current.list.replaceEnd,
        text: item.insert, ...(item.snippet ? { snippet: true } : {}),
      });
      onStatus(item.snippet ? `Inserted ${item.label}; Tab moves to the next placeholder` : `Inserted ${item.label}`);
    } catch (error: unknown) {
      onStatus(error instanceof Error ? error.message : "Could not insert the suggestion");
    }
  }, [closeCompletion, completion, onStatus, queueEdit, requestCompletion]);
  useEffect(() => closeCompletion, [closeCompletion, documentId]);
  // The list sits under the primary caret, in window coordinates.
  useLayoutEffect(() => {
    if (!completion) return;
    const caret = surfaceRef.current?.querySelector(".caret");
    const bounds = caret?.getBoundingClientRect();
    if (bounds) setCompletionAt({ left: bounds.left, top: bounds.bottom + 2 });
  }, [completion, snapshot, scrollTop]);
  return {
    completion, setCompletion, completionAt, completionListId,
    closeCompletion, requestCompletion, scheduleCompletion, acceptCompletion,
  };
}
