import { useEffect, useRef, useState } from "react";
import type { MarkdownPreviewSource } from "./contracts";
import { getMarkdownPreviewSource } from "./ipc";

export type MarkdownMode = "edit" | "view";

/** The preview's own limit; a longer document opens as text instead of an error. */
const MAX_PREVIEW_BYTES = 1024 * 1024;

/**
 * How a document opens: a Markdown file formatted, anything else as text. A
 * new document has no file yet and is there to be written, so it opens as text.
 */
function openingMode({ previewKind, sourcePath, byteLen }: {
  previewKind: string | undefined; sourcePath: string | undefined; byteLen: string;
}): MarkdownMode {
  return previewKind === "markdown" && sourcePath && Number(byteLen) <= MAX_PREVIEW_BYTES ? "view" : "edit";
}

/**
 * A view's Markdown Edit/View switch and the formatted preview it shows,
 * fetched a little after each change while View is on.
 */
export function useMarkdownPreview({
  documentId, revision, previewKind, sourcePath, byteLen, initialMode, onMode, onMarkdownView,
}: {
  documentId: string;
  revision: string;
  /** The document's preview capability; the switch exists only for "markdown". */
  previewKind: string | undefined;
  sourcePath: string | undefined;
  byteLen: string;
  /** The mode this view had before it was rebuilt; without one the document opens in its own. */
  initialMode?: MarkdownMode;
  /** Told each mode, so a rebuilt view can be given it back. */
  onMode?: (mode: MarkdownMode) => void;
  /** Told whether the formatted preview is showing, so Print can print it. */
  onMarkdownView?: (viewing: boolean) => void;
}) {
  const [markdownMode, setMarkdownMode] = useState<MarkdownMode>(
    () => initialMode ?? openingMode({ previewKind, sourcePath, byteLen }));
  const [previewSource, setPreviewSource] = useState<MarkdownPreviewSource | null>(null);
  const [previewError, setPreviewError] = useState<string | null>(null);
  const shownDocument = useRef(documentId);
  useEffect(() => {
    if (shownDocument.current === documentId) return;
    shownDocument.current = documentId;
    setMarkdownMode(initialMode ?? openingMode({ previewKind, sourcePath, byteLen }));
    setPreviewSource(null);
    setPreviewError(null);
    // Only another document resets the view; saving or editing this one does not.
  }, [documentId]);

  // The Edit/View switch exists while the document has a Markdown preview.
  const markdownPreview = previewKind === "markdown";
  useEffect(() => {
    if (!markdownPreview) setMarkdownMode("edit");
  }, [markdownPreview]);

  const onModeRef = useRef(onMode);
  onModeRef.current = onMode;
  useEffect(() => { onModeRef.current?.(markdownMode); }, [documentId, markdownMode]);

  useEffect(() => {
    onMarkdownView?.(markdownMode === "view");
  }, [markdownMode, onMarkdownView]);

  useEffect(() => {
    if (markdownMode !== "view") return;
    let cancelled = false;
    setPreviewError(null);
    const timer = window.setTimeout(() => {
      void getMarkdownPreviewSource(documentId).then((source) => {
        if (!cancelled) {
          setPreviewSource(source);
          setPreviewError(null);
        }
      }).catch((error: unknown) => {
        if (!cancelled) setPreviewError(error instanceof Error ? error.message : "Markdown preview unavailable");
      });
    }, 120);
    return () => { cancelled = true; window.clearTimeout(timer); };
  }, [documentId, revision, markdownMode]);
  const isMarkdownView = markdownPreview && markdownMode === "view";
  const currentPreview = previewSource?.documentId === documentId
    && previewSource.revision === revision ? previewSource : null;
  return { markdownMode, setMarkdownMode, markdownPreview, isMarkdownView, currentPreview, previewError };
}
