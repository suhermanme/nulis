import { useEffect, useState } from "react";
import type { MarkdownPreviewSource } from "./contracts";
import { getMarkdownPreviewSource } from "./ipc";

/**
 * A view's Markdown Edit/View switch and the formatted preview it shows,
 * fetched a little after each change while View is on.
 */
export function useMarkdownPreview({ documentId, revision, previewKind, onMarkdownView }: {
  documentId: string;
  revision: string;
  /** The document's preview capability; the switch exists only for "markdown". */
  previewKind: string | undefined;
  /** Told whether the formatted preview is showing, so Print can print it. */
  onMarkdownView?: (viewing: boolean) => void;
}) {
  const [markdownMode, setMarkdownMode] = useState<"edit" | "view">("edit");
  const [previewSource, setPreviewSource] = useState<MarkdownPreviewSource | null>(null);
  const [previewError, setPreviewError] = useState<string | null>(null);
  useEffect(() => {
    setMarkdownMode("edit");
    setPreviewSource(null);
    setPreviewError(null);
  }, [documentId]);

  // The Edit/View switch exists while the document has a Markdown preview.
  const markdownPreview = previewKind === "markdown";
  useEffect(() => {
    if (!markdownPreview) setMarkdownMode("edit");
  }, [markdownPreview]);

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
