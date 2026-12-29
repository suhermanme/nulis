import {
  type ClipboardEvent,
  type CSSProperties,
  type CompositionEvent,
  type FormEvent,
  type KeyboardEvent,
  type PointerEvent as ReactPointerEvent,
  type UIEvent,
  useCallback,
  useEffect,
  useLayoutEffect,
  useId,
  useRef,
  useState,
} from "react";
import { CompletionPopup, completionOptionId } from "./CompletionPopup";
import { registerEditQueue } from "./editQueues";
import { useSuggestions } from "./useSuggestions";
import { type MarkdownMode, useMarkdownPreview } from "./useMarkdownPreview";
import { readText, writeText } from "@tauri-apps/plugin-clipboard-manager";
import type {
  CaretPosition,
  ClipboardPayload,
  DocumentMapSnapshot,
  DocumentSummary,
  FindResult,
  HorizontalDirection,
  ColumnRange,
  LanguageDescriptor,
  LineChange,
  FoundLine,
  LineEditResult,
  Justify,
  LineEnding,
  LineEndingConversion,
  NumberPadding,
  NumberSum,
  LineOperation,
  TextTransformName,
  RangeMatches,
  RectangularSelection,
  ReplaceAllResult,
  SearchOptions,
  SearchRequest,
  Selection,
  TextEncoding,
  ViewportCursor,
  ViewportSnapshot,
  DocumentProblem,
  RemoteImagePolicy,
  SuggestSettings,
  StructureKind,
  StructureMode,
} from "./contracts";
import { DEFAULT_SUGGEST_SETTINGS } from "./contracts";
import { worstSeverity } from "./ProblemsPanel";
import { Icon, IconButton } from "./icons";
import { ContextMenu, type MenuItem } from "./Toolbar";
import { StructureModeSwitch } from "./StructureModeSwitch";
import { LINE_ENDING_LABELS, type EditorActionName } from "./commands";
import type { ResultList } from "./FindReplacePanel";
import {
  executeCommand, getDocumentMap, getViewport, getViewportAt, getViewportLine,
} from "./ipc";
import { MarkdownPreview } from "./MarkdownPreview";
import { FILE_ENCODING_LABELS } from "./statusLabels";
import {
  byteOffsetForClientX, byteOffsetForUtf16, freezableLine, isDelimitedLanguage, lineHighlights, renderLineText, scalarColumnForByte, scalarColumnForClientX,
  utf16IndexAtPoint, utf16IndexForByte, utf16IndexForScalarColumn, viewportContainsByte,
} from "./viewportText";
import {
  anchorIndex, backwardProbeByte, forwardWindowStart, slideDirection, VIEWPORT_BYTES, type SlideDirection,
} from "./viewportWindow";

export const READ_ONLY_MESSAGE = "Read-only: switch to Edit mode to change this document";
const LINE_HEIGHT = 22;
const OVERSCAN_LINES = 8;
const AUTO_SCROLL_EDGE = 36;
const MAP_ROW_HEIGHT = 4;
const MAX_DIAGNOSTICS_PER_LINE = 50;
const SEVERITY_LABELS: Record<DocumentProblem["severity"], string> = {
  error: "Error", warning: "Warning", information: "Information", hint: "Hint",
};
const LINE_CHANGE_LABELS: Record<LineChange, string> = {
  unsaved: "Unsaved change",
  saved: "Changed and saved in this session",
  unsavedDeletion: "Unsaved deletion",
  savedDeletion: "Deleted and saved in this session",
};
/** Option copies a dragged selection on Apple platforms; Control does elsewhere. */
function isApplePlatform(): boolean {
  return typeof navigator !== "undefined" && /Mac|iPhone|iPad/.test(navigator.platform);
}

/** A shortcut as the platform writes it, for menu hints. */
function chordLabel(chord: string): string {
  const parts = chord.split("+");
  const key = (parts.at(-1) ?? "").replace("ArrowUp", "↑").replace("ArrowDown", "↓");
  if (isApplePlatform()) {
    return `${parts.includes("Alt") ? "⌥" : ""}${parts.includes("Shift") ? "⇧" : ""}${parts.includes("Primary") ? "⌘" : ""}${key}`;
  }
  return [parts.includes("Primary") ? "Ctrl" : "", parts.includes("Alt") ? "Alt" : "",
    parts.includes("Shift") ? "Shift" : "", key].filter(Boolean).join("+");
}

const LINE_OPERATION_STATUS: Record<LineOperation, string> = {
  selectLines: "Selected line",
  deleteLines: "Deleted line",
  duplicateLines: "Duplicated line",
  moveLinesUp: "Moved line up",
  moveLinesDown: "Moved line down",
  deleteToLineStart: "Deleted to line start",
  deleteToLineEnd: "Deleted to line end",
  insertLineBelow: "Inserted line",
  indent: "Indented",
  outdent: "Outdented",
  toggleComment: "Toggled comments",
  trimTrailingSpaces: "Trimmed trailing spaces",
  tabsToSpaces: "Converted tabs to spaces",
  spacesToTabs: "Converted leading spaces to tabs",
  sortAscending: "Sorted lines",
  sortDescending: "Sorted lines in descending order",
  sortUnique: "Sorted lines and removed duplicates",
  alignColumns: "Lined up the columns",
  unalignColumns: "Removed the column padding",
};

type ClipboardMode = "copyAppend" | "cutAppend" | "pasteCopy";

/** `added` after the clipboard's `current` text, on a new line. */
export function appendedClipboard(current: string, added: string): string {
  if (!current) return added;
  return /[\r\n]$/.test(current) ? current + added : `${current}\n${added}`;
}

const TRANSFORM_STATUS: Record<TextTransformName, string> = {
  uppercase: "Changed to upper case",
  lowercase: "Changed to lower case",
  trimWhitespace: "Trimmed the selection",
  invertCase: "Inverted case",
  capitalize: "Capitalized words",
  base64Encode: "Encoded as Base64",
  base64Decode: "Decoded Base64",
};

/** Local date and time as `YYYY-MM-DD HH:MM:SS`. */
export function formatDateTime(date: Date): string {
  const two = (value: number) => String(value).padStart(2, "0");
  return `${date.getFullYear()}-${two(date.getMonth() + 1)}-${two(date.getDate())} `
    + `${two(date.getHours())}:${two(date.getMinutes())}:${two(date.getSeconds())}`;
}

/** What each editor action does: a line operation, a selection transform, or inserted text. */
/** Search and navigation commands the editor carries out itself. */
type NavigationAction =
  | "findNext" | "findPrevious" | "goToLine" | "matchBrace" | "nextChange" | "previousChange"
  | "navigateBack" | "navigateForward" | "nextBookmark" | "previousBookmark" | "toggleBookmark"
  | "listBookmarks" | "clearBookmarks" | "deleteBookmarkedLines";

/** Caret positions remembered for Go Back / Go Forward. */
const MAX_NAVIGATION_HISTORY = 100;


const EDITOR_ACTION_KINDS: Record<EditorActionName,
  { line: LineOperation } | { transform: TextTransformName } | { insertDateTime: true } | { navigate: NavigationAction }
  | { suggest: true }
  | { lineEnding: LineEnding } | { clipboard: ClipboardMode } | { justify: Justify } | { column: "insertNumbers" | "sumNumbers" }> = {
  selectLines: { line: "selectLines" }, duplicateLines: { line: "duplicateLines" }, deleteLines: { line: "deleteLines" },
  moveLinesUp: { line: "moveLinesUp" }, moveLinesDown: { line: "moveLinesDown" }, insertLineBelow: { line: "insertLineBelow" },
  triggerSuggest: { suggest: true },
  uppercase: { transform: "uppercase" }, lowercase: { transform: "lowercase" }, capitalize: { transform: "capitalize" },
  invertCase: { transform: "invertCase" }, trimSelection: { transform: "trimWhitespace" },
  indent: { line: "indent" }, outdent: { line: "outdent" }, toggleComment: { line: "toggleComment" },
  trimTrailingSpaces: { line: "trimTrailingSpaces" }, tabsToSpaces: { line: "tabsToSpaces" }, spacesToTabs: { line: "spacesToTabs" },
  sortAscending: { line: "sortAscending" }, sortDescending: { line: "sortDescending" }, sortUnique: { line: "sortUnique" },
  base64Encode: { transform: "base64Encode" }, base64Decode: { transform: "base64Decode" },
  insertDateTime: { insertDateTime: true },
  lineEndingsLf: { lineEnding: "lf" }, lineEndingsCrlf: { lineEnding: "crlf" }, lineEndingsCr: { lineEnding: "cr" },
  insertNumbers: { column: "insertNumbers" }, sumNumbers: { column: "sumNumbers" },
  justifyLeft: { justify: "left" }, justifyCenter: { justify: "center" }, justifyRight: { justify: "right" },
  alignColumns: { line: "alignColumns" }, unalignColumns: { line: "unalignColumns" },
  copyAppend: { clipboard: "copyAppend" }, cutAppend: { clipboard: "cutAppend" }, pasteCopy: { clipboard: "pasteCopy" },
  findNext: { navigate: "findNext" }, findPrevious: { navigate: "findPrevious" }, goToLine: { navigate: "goToLine" },
  matchBrace: { navigate: "matchBrace" }, nextChange: { navigate: "nextChange" }, previousChange: { navigate: "previousChange" },
  navigateBack: { navigate: "navigateBack" }, navigateForward: { navigate: "navigateForward" },
  nextBookmark: { navigate: "nextBookmark" }, previousBookmark: { navigate: "previousBookmark" },
  toggleBookmark: { navigate: "toggleBookmark" }, listBookmarks: { navigate: "listBookmarks" },
  clearBookmarks: { navigate: "clearBookmarks" }, deleteBookmarkedLines: { navigate: "deleteBookmarkedLines" },
};

function copyModifierHeld(event: { altKey: boolean; ctrlKey: boolean }): boolean {
  return /Mac|iPhone|iPad/.test(navigator.platform) ? event.altKey : event.ctrlKey;
}
/** Said instead of success when an edit could not run yet. */
/** Edits remembered for placing a click made on text drawn before them. */
const MAX_EDIT_SHIFTS = 64;
const NOT_LOADED = "The document is still loading; nothing was changed";

const FIRST_CURSOR: ViewportCursor = {
  byteOffset: "0",
  line: "1",
  lineContinuation: false,
};

interface DragSelection {
  pointerId: number;
  selections: Selection[];
  targetIndex: number;
  rectangularSelection?: RectangularSelection;
  /** The press was on the frozen first line. */
  fromFrozenLine?: boolean;
  move?: {
    startByte: string;
    endByte: string;
    pressByte: string;
    pressX: number;
    pressY: number;
    destinationByte: string;
    started: boolean;
    validDrop: boolean;
  };
}

interface EditorViewportProps {
  document: DocumentSummary;
  languages?: LanguageDescriptor[];
  onDocumentChange(document: DocumentSummary): void;
  onStatus(message: string): void;
  viewId?: string;
  revealOffset?: string;
  lineHeight?: number;
  /** False for a view in an inactive pane, which must not take focus. */
  autoFocus?: boolean;
  /** Whether the line change indicator lane is shown for this document. */
  showLineChanges?: boolean;
  onToggleLineChanges?(): void;
  /** The latest Search panel action; only the focused editor receives one. */
  searchRequest?: SearchRequest;
  /** Reports the caret position whenever it changes; `null` when it is unknown. */
  onCaret?(position: CaretPosition | null): void;
  /** The Edit or View this view had before it was rebuilt. */
  initialMarkdownMode?: MarkdownMode;
  /** Reports Edit or View whenever it is chosen. */
  onMarkdownMode?(mode: MarkdownMode): void;
  /** Reports whether the formatted Markdown preview is showing, so Print can print it. */
  onMarkdownView?(viewing: boolean): void;
  /** Switches the document between Edit and Read-Only mode. */
  onToggleReadOnly?(): void;
  /** Switches the document between the text and hexadecimal editors. */
  onToggleHexMode?(): void;
  /** Tree or Raw, for a document with a tree view; the switch shows only then. */
  structureMode?: StructureMode;
  /** Which tree the switch is for (a binary property list's other view is Hex). */
  structureKind?: StructureKind;
  onChooseStructureMode?(mode: StructureMode): void;
  /** Copies the document's path (or name) to the clipboard. */
  onCopyPath?(): void;
  /** Opens the Find and Replace panel on a tab, seeded with selected text. */
  onOpenFind?(tab: "find" | "replace", seed?: string): void;
  /** Reloads the document from its file. */
  onReload?(): void;
  /** The latest menu or palette editing command; only the focused editor receives one. */
  editorAction?: { id: number; action: EditorActionName };
  /** Shows a list of lines (the bookmarks) in the results window. */
  onShowResults?(list: ResultList): void;
  /** Wraps long lines; the view keeps its own setting when this is absent. */
  wordWrap?: boolean;
  onToggleWordWrap?(): void;
  /** Marks spaces and tabs. */
  showWhitespace?: boolean;
  /** Marks each line's ending (LF, CRLF, or CR). */
  showLineEndings?: boolean;
  showLineNumbers?: boolean;
  /** Keeps the first line of a CSV or TSV document in place while the rest scrolls. */
  freezeFirstLine?: boolean;
  onToggleFreezeFirstLine?(): void;
  /** Draws a vertical guide after this column. */
  columnMarker?: number;
  /** Called with the text of every copy and cut, for the clipboard history. */
  onClipboardText?(text: string): void;
  /** Text to insert as if pasted (from the clipboard history); a new `id` inserts again. */
  insertRequest?: { id: number; text: string };
  /** When suggestions open and how they are accepted. */
  suggest?: SuggestSettings;
  /** `markdown.preview.remoteImages`: whether the Markdown preview fetches `https:` images. */
  remoteImages?: RemoteImagePolicy;
  /** Problems the document's language server reported, drawn in the gutter and underlined. */
  problems?: DocumentProblem[];
}

export function EditorViewport({
  document,
  languages = [
    { id: "plaintext", displayName: "Plain Text" },
    { id: "json", displayName: "JSON" },
    { id: "markdown", displayName: "Markdown" },
    { id: "python", displayName: "Python" },
  ],
  onDocumentChange,
  onStatus,
  viewId,
  revealOffset,
  lineHeight = LINE_HEIGHT,
  autoFocus = true,
  showLineChanges = true,
  onToggleLineChanges,
  searchRequest,
  onCaret,
  initialMarkdownMode,
  onMarkdownMode,
  onMarkdownView,
  onToggleReadOnly,
  onToggleHexMode,
  structureMode,
  structureKind,
  onChooseStructureMode,
  onCopyPath,
  onOpenFind,
  onReload,
  editorAction,
  onShowResults,
  wordWrap: wordWrapSetting,
  onToggleWordWrap,
  showWhitespace = false,
  showLineEndings = false,
  showLineNumbers = true,
  freezeFirstLine = false,
  onToggleFreezeFirstLine,
  columnMarker,
  onClipboardText,
  insertRequest,
  suggest = DEFAULT_SUGGEST_SETTINGS,
  remoteImages,
  problems = [],
}: EditorViewportProps) {
  const rowHeight = Math.max(12, Math.min(100, lineHeight));
  // Several panes can show views at once, so element IDs are per view.
  const viewDomId = useId();
  const instructionsId = `${viewDomId}-instructions`;
  const linesId = `${viewDomId}-lines`;
  const [snapshot, setRenderedSnapshot] = useState<ViewportSnapshot | null>(null);
  // The newest snapshot, before React has drawn it: queued edits and caret
  // moves (see `enqueue`) follow each other faster than the screen does.
  const snapshotRef = useRef<ViewportSnapshot | null>(null);
  const setSnapshot = useCallback((
    next: ViewportSnapshot | null | ((current: ViewportSnapshot | null) => ViewportSnapshot | null),
  ) => {
    snapshotRef.current = typeof next === "function" ? next(snapshotRef.current) : next;
    setRenderedSnapshot(snapshotRef.current);
  }, []);
  const drawnSnapshotRef = useRef<ViewportSnapshot | null>(null);
  useLayoutEffect(() => { drawnSnapshotRef.current = snapshot; }, [snapshot]);
  const [scrollTop, setScrollTop] = useState(0);
  const [viewportHeight, setViewportHeight] = useState(500);
  const [compositionText, setCompositionText] = useState("");
  const [overwrite, setOverwrite] = useState(false);
  const [localWordWrap, setLocalWordWrap] = useState(false);
  const wordWrap = wordWrapSetting ?? localWordWrap;
  const toggleWordWrap = onToggleWordWrap ?? (() => setLocalWordWrap((enabled) => !enabled));
  const [showDocumentMap, setShowDocumentMap] = useState(true);
  const [documentMap, setDocumentMap] = useState<DocumentMapSnapshot | null>(null);
  const [mapHeight, setMapHeight] = useState(800);
  const [contextMenu, setContextMenu] = useState<{ x: number; y: number } | null>(null);
  const [findQuery, setFindQuery] = useState("");
  const [replacement, setReplacement] = useState("");
  const [regexSearch, setRegexSearch] = useState(false);
  const [caseSensitive, setCaseSensitive] = useState(true);
  const [wholeWord, setWholeWord] = useState(false);
  const [searchColumns, setSearchColumns] = useState<ColumnRange | undefined>(undefined);
  const [rangeMatches, setRangeMatches] = useState<Array<{ start: bigint; end: bigint }>>([]);
  const [collapsedFolds, setCollapsedFolds] = useState<string[]>([]);
  const [currentFindMatch, setCurrentFindMatch] = useState<Selection | null>(null);
  const [currentCursor, setCurrentCursor] = useState<ViewportCursor>(FIRST_CURSOR);
  const [dropTargetByte, setDropTargetByte] = useState<string | null>(null);
  // The pointer while the button is down: an I-beam while selecting, and move,
  // copy, or no drop here while selected text is pressed or dragged.
  const [textDragCursor, setTextDragCursor] = useState<"select" | "move" | "copy" | "invalid" | null>(null);
  useEffect(() => {
    if (!textDragCursor) return;
    // On the root, so the pointer keeps its shape outside the editor too.
    const root = window.document.documentElement;
    root.dataset.textDrag = textDragCursor;
    return () => { delete root.dataset.textDrag; };
  }, [textDragCursor]);
  const [highlightMatches, setHighlightMatches] = useState(false);
  const [columnMode, setColumnMode] = useState(false);
  const [goToOpen, setGoToOpen] = useState(false);
  const [goToLine, setGoToLine] = useState("");
  const surfaceRef = useRef<HTMLDivElement>(null);
  const mapRef = useRef<HTMLDivElement>(null);
  const inputRef = useRef<HTMLTextAreaElement>(null);
  const dragSelectionRef = useRef<DragSelection | null>(null);
  const composingRef = useRef(false);
  const suppressedCompositionRef = useRef<string | null>(null);
  const dragPageLoadRef = useRef(false);
  // Sliding the bounded window (see viewportWindow.ts).
  const slidingRef = useRef(false);
  const pendingAnchorRef = useRef<{ startByte: string; offset: number } | null>(null);
  const restoredScrollTopRef = useRef<number | null>(null);
  const lastScrollTopRef = useRef(0);
  const displayedLinesRef = useRef<Array<{ line: ViewportSnapshot["lines"][number]; lineIndex: number }>>([]);
  // The frozen first line. It leaves the scrolling lines, so their positions
  // count from the line after it. Once the window has slid past the start the
  // line comes from the last window that held it (see the effect below).
  const firstLineViewRef = useRef<ViewportSnapshot | null>(null);
  const [, setFirstLineLoads] = useState(0);
  const frozenElementRef = useRef<HTMLDivElement>(null);
  if (snapshot?.lines[0]?.startByte === "0") firstLineViewRef.current = snapshot;
  const canFreeze = isDelimitedLanguage(snapshot?.syntax?.languageId);
  const frozenView = freezeFirstLine && canFreeze && firstLineViewRef.current?.documentId === snapshot?.documentId
    ? firstLineViewRef.current : null;
  const frozenLine = freezableLine(frozenView);
  const frozenLineRef = useRef(frozenLine);
  frozenLineRef.current = frozenLine;
  /** How much of the view's top the frozen line covers. */
  const frozenHeight = useCallback(() => frozenLineRef.current
    ? wordWrap ? frozenElementRef.current?.offsetHeight ?? rowHeight : rowHeight : 0, [rowHeight, wordWrap]);
  const mapNavigationGenerationRef = useRef(0);
  const loadGenerationRef = useRef(0);

  const load = useCallback(
    async (cursor: ViewportCursor = FIRST_CURSOR, resetScroll = true) => {
      const generation = ++loadGenerationRef.current;
      const next = await getViewport({
        documentId: document.documentId,
        startByte: cursor.byteOffset,
        startLine: cursor.line,
        lineContinuation: cursor.lineContinuation,
        maxBytes: VIEWPORT_BYTES,
      });
      if (generation !== loadGenerationRef.current) return next;
      setSnapshot(next);
      setCurrentCursor(cursor);
      if (resetScroll) {
        setScrollTop(0);
        if (surfaceRef.current) surfaceRef.current.scrollTop = 0;
      }
      return next;
    },
    [document.documentId],
  );

  useEffect(() => {
    let cancelled = false;
    void load(FIRST_CURSOR).then(async (initial) => {
      const activeByte = BigInt(initial.selections[0]?.activeByte ?? "0");
      if (cancelled || viewportContainsByte(initial, activeByte)) return;
      const revealed = await getViewportAt({
        documentId: document.documentId,
        byteOffset: activeByte.toString(),
        maxBytes: VIEWPORT_BYTES,
      });
      if (cancelled) return;
      const first = revealed.lines[0];
      setSnapshot(revealed);
      setCurrentCursor({
        byteOffset: first?.startByte ?? activeByte.toString(),
        line: first?.line ?? "1",
        lineContinuation: first?.continuation ?? false,
      });
      setScrollTop(0);
      if (surfaceRef.current) surfaceRef.current.scrollTop = 0;
    }).catch((error: unknown) => {
      if (!cancelled) {
        onStatus(error instanceof Error ? error.message : "Viewport unavailable");
      }
    });
    return () => {
      cancelled = true;
    };
  }, [load, onStatus]);

  useEffect(() => {
    if (revealOffset === undefined) return;
    void getViewportAt({
      documentId: document.documentId,
      byteOffset: revealOffset,
      maxBytes: VIEWPORT_BYTES,
    }).then((revealed) => {
      const first = revealed.lines[0];
      setSnapshot(revealed);
      setCurrentCursor({
        byteOffset: first?.startByte ?? revealOffset,
        line: first?.line ?? "1",
        lineContinuation: first?.continuation ?? false,
      });
      setScrollTop(0);
      if (surfaceRef.current) surfaceRef.current.scrollTop = 0;
    }).catch((error: unknown) => {
      onStatus(error instanceof Error ? error.message : "Could not reveal search result");
    });
  }, [document.documentId, onStatus, revealOffset]);

  useEffect(() => {
    setCurrentFindMatch(null);
  }, [caseSensitive, document.documentId, findQuery, regexSearch, wholeWord]);

  useEffect(() => {
    setCollapsedFolds([]);
  }, [document.documentId]);

  const { markdownMode, setMarkdownMode, markdownPreview, isMarkdownView, currentPreview, previewError } =
    useMarkdownPreview({
      documentId: document.documentId, revision: document.revision,
      previewKind: document.capabilities?.preview, sourcePath: document.sourcePath, byteLen: document.byteLen,
      initialMode: initialMarkdownMode, onMode: onMarkdownMode, onMarkdownView,
    });

  // A place to show, a search, or an edit needs the text itself.
  useEffect(() => {
    if (revealOffset !== undefined) setMarkdownMode("edit");
  }, [revealOffset, setMarkdownMode]);

  // An edit elsewhere can change the first line while the window is past it.
  useEffect(() => {
    if (!freezeFirstLine || !canFreeze || !snapshot || snapshot.lines[0]?.startByte === "0") return;
    const held = firstLineViewRef.current;
    if (held?.documentId === snapshot.documentId && held.revision === snapshot.revision
      && held.syntax?.languageId === snapshot.syntax?.languageId) return;
    let cancelled = false;
    void getViewport({
      documentId: snapshot.documentId, startByte: "0", startLine: "1", lineContinuation: false, maxBytes: VIEWPORT_BYTES,
    }).then((view) => {
      if (cancelled) return;
      firstLineViewRef.current = view;
      setFirstLineLoads((count) => count + 1);
    }).catch(() => undefined);
    return () => { cancelled = true; };
  }, [canFreeze, freezeFirstLine, snapshot]);

  useEffect(() => {
    if (!showDocumentMap) return;
    let cancelled = false;
    const timer = window.setTimeout(() => {
      void getDocumentMap(document.documentId).then((next) => {
        if (!cancelled) setDocumentMap(next);
      }).catch((error: unknown) => {
        if (!cancelled) onStatus(error instanceof Error ? error.message : "Document map unavailable");
      });
    }, 200);
    return () => { cancelled = true; window.clearTimeout(timer); };
  }, [document.dirty, document.documentId, document.revision, onStatus, showDocumentMap]);

  useEffect(() => {
    const surface = surfaceRef.current;
    if (!surface) return;
    setViewportHeight(surface.clientHeight);
    const observer = new ResizeObserver(([entry]) => {
      if (entry) setViewportHeight(entry.contentRect.height);
    });
    observer.observe(surface);
    return () => observer.disconnect();
  }, [document.documentId, markdownMode, snapshot?.documentId]);

  useEffect(() => {
    const map = mapRef.current;
    if (!map) return;
    if (map.clientHeight > 0) setMapHeight(map.clientHeight);
    const observer = new ResizeObserver(([entry]) => {
      if (entry && entry.contentRect.height > 0) setMapHeight(entry.contentRect.height);
    });
    observer.observe(map);
    return () => observer.disconnect();
  }, [showDocumentMap, snapshot?.documentId]);

  useEffect(() => {
    const map = mapRef.current;
    if (!map || map.clientHeight <= 0 || !snapshot || !showDocumentMap) return;
    const complete = !snapshot.next && snapshot.lines[0]?.startByte === "0";
    const lineCount = documentMap?.documentId === document.documentId
      && documentMap.revision === snapshot.revision ? documentMap.totalLines : null;
    if (lineCount === null && !complete) return;
    const row = Math.min(snapshot.lines.length - 1, Math.floor(scrollTop / rowHeight));
    const top = (Number(snapshot.lines[row]?.line ?? "1") - 1) * MAP_ROW_HEIGHT;
    const height = viewportHeight / rowHeight * MAP_ROW_HEIGHT;
    if (top < map.scrollTop) map.scrollTop = top;
    else if (top + height > map.scrollTop + map.clientHeight) {
      map.scrollTop = top + height - map.clientHeight;
    }
  }, [document.documentId, documentMap, rowHeight, scrollTop, showDocumentMap, snapshot, viewportHeight]);

  useEffect(() => {
    if (markdownMode === "view" || viewId === "secondary" || !autoFocus
      || snapshot?.documentId !== document.documentId) return;
    inputRef.current?.focus({ preventScroll: true });
  }, [autoFocus, document.documentId, markdownMode, snapshot?.documentId, viewId]);

  const scrollCaretIntoView = useCallback((active: bigint, current: ViewportSnapshot) => {
    const surface = surfaceRef.current;
    if (!surface) return;
    const targetIndex = current.lines.findIndex((line) => {
      const start = BigInt(line.startByte);
      const textEnd = start + BigInt(
        line.sourceByteWidths.reduce((total, width) => total + width, 0),
      );
      return active >= start && active <= textEnd;
    });
    if (targetIndex < 0) return;
    const targetLine = current.lines[targetIndex];
    if (!targetLine) return;
    // The frozen line is always on screen, and the lines below it count from the next one.
    const frozen = frozenLineRef.current !== null && current.lines[0]?.startByte === "0" ? 1 : 0;
    if (targetIndex < frozen) return;
    let displayedIndex = 0;
    for (let index = frozen; index < targetIndex; index += 1) {
      const line = current.lines[index];
      if (!line) continue;
      const lineNumber = BigInt(line.line);
      const hidden = current.syntax?.folds.some((fold) => (
        collapsedFolds.includes(fold.startByte)
        && lineNumber > BigInt(fold.startLine)
        && lineNumber <= BigInt(fold.endLine)
      ));
      if (!hidden) displayedIndex += 1;
    }
    if (wordWrap) {
      window.requestAnimationFrame(() => {
        const row = surface.querySelector<HTMLElement>(`[data-line-start="${targetLine.startByte}"]`);
        if (!row) return;
        const rowTop = row.offsetTop;
        const rowBottom = rowTop + row.offsetHeight;
        if (rowTop < surface.scrollTop) surface.scrollTop = rowTop;
        else if (rowBottom > surface.scrollTop + surface.clientHeight - frozenHeight()) {
          surface.scrollTop = rowBottom - surface.clientHeight + frozenHeight();
        }
        setScrollTop(surface.scrollTop);
      });
      return;
    }
    const rowTop = displayedIndex * rowHeight;
    const rowBottom = rowTop + rowHeight;
    let nextScrollTop = surface.scrollTop;
    if (rowTop < surface.scrollTop) nextScrollTop = rowTop;
    else if (rowBottom > surface.scrollTop + surface.clientHeight - frozenHeight()) {
      nextScrollTop = rowBottom - surface.clientHeight + frozenHeight();
    }
    if (nextScrollTop !== surface.scrollTop) surface.scrollTop = nextScrollTop;
    setScrollTop(nextScrollTop);
  }, [collapsedFolds, frozenHeight, rowHeight, wordWrap]);

  const refresh = useCallback(async () => {
    const refreshed = await load(currentCursor, false);
    const active = BigInt(refreshed.selections[0]?.activeByte ?? "0");
    if (viewportContainsByte(refreshed, active)) {
      scrollCaretIntoView(active, refreshed);
    } else {
      const revealed = await getViewportAt({
        documentId: document.documentId,
        byteOffset: active.toString(),
        maxBytes: VIEWPORT_BYTES,
      });
      const first = revealed.lines[0];
      setSnapshot(revealed);
      setCurrentCursor({
        byteOffset: first?.startByte ?? active.toString(),
        line: first?.line ?? "1",
        lineContinuation: first?.continuation ?? false,
      });
      setScrollTop(0);
      if (surfaceRef.current) surfaceRef.current.scrollTop = 0;
    }
    inputRef.current?.focus({ preventScroll: true });
  }, [currentCursor, document.documentId, load, scrollCaretIntoView]);

  /** The first line on screen and how far the view is scrolled into it. */
  const visibleAnchor = useCallback((): { index: number; startByte: string; offset: number } | null => {
    const surface = surfaceRef.current;
    const shown = displayedLinesRef.current;
    if (!surface || shown.length === 0) return null;
    if (wordWrap) {
      for (const row of surface.querySelectorAll<HTMLElement>(".virtual-lines [data-line-start]")) {
        if (row.offsetTop + row.offsetHeight <= surface.scrollTop) continue;
        const index = shown.findIndex(({ line }) => line.startByte === row.dataset.lineStart);
        if (index < 0) return null;
        return { index, startByte: row.dataset.lineStart ?? "0", offset: surface.scrollTop - row.offsetTop };
      }
      return null;
    }
    const index = Math.min(shown.length - 1, Math.floor(surface.scrollTop / rowHeight));
    const line = shown[index]?.line;
    return line ? { index, startByte: line.startByte, offset: surface.scrollTop - index * rowHeight } : null;
  }, [rowHeight, wordWrap]);

  /** Fetches the window beyond one edge and keeps the line on screen in place. */
  const slideWindow = useCallback(async (direction: SlideDirection) => {
    const current = snapshotRef.current;
    const surface = surfaceRef.current;
    if (!current || !surface || slidingRef.current) return;
    const anchor = visibleAnchor();
    if (!anchor) return;
    let fetch: Promise<ViewportSnapshot>;
    if (direction === "next") {
      const shown = displayedLinesRef.current;
      // Keep a screen of lines above the view, so scrolling back stays local.
      const screenRows = Math.max(1, Math.ceil(surface.clientHeight / rowHeight));
      const keepFrom = shown[Math.max(0, anchor.index - screenRows)]?.lineIndex ?? 0;
      const cursor = forwardWindowStart(current.lines, keepFrom);
      if (!cursor) return;
      fetch = getViewport({
        documentId: document.documentId,
        startByte: cursor.byteOffset,
        startLine: cursor.line,
        lineContinuation: cursor.lineContinuation,
        maxBytes: VIEWPORT_BYTES,
      });
    } else {
      const probe = backwardProbeByte(current.lines[0]?.startByte ?? "0");
      if (probe === null) return;
      fetch = getViewportAt({ documentId: document.documentId, byteOffset: probe, maxBytes: VIEWPORT_BYTES });
    }
    slidingRef.current = true;
    const generation = ++loadGenerationRef.current;
    try {
      const loaded = await fetch;
      if (generation !== loadGenerationRef.current) return;
      const first = loaded.lines[0];
      pendingAnchorRef.current = { startByte: anchor.startByte, offset: anchor.offset };
      setCurrentCursor({
        byteOffset: first?.startByte ?? "0",
        line: first?.line ?? "1",
        lineContinuation: first?.continuation ?? false,
      });
      // A drag in progress keeps its previewed selection in the new window.
      const drag = dragSelectionRef.current;
      setSnapshot(drag && !drag.move
        ? { ...loaded, selections: drag.selections, rectangularSelection: drag.rectangularSelection }
        : loaded);
    } catch (error: unknown) {
      onStatus(error instanceof Error ? error.message : "Could not load more of the document");
    } finally {
      slidingRef.current = false;
    }
  }, [document.documentId, onStatus, rowHeight, visibleAnchor]);

  // After a slide, put the anchored line back where it was on screen.
  useLayoutEffect(() => {
    const anchor = pendingAnchorRef.current;
    const surface = surfaceRef.current;
    if (!anchor || !surface || !snapshot) return;
    pendingAnchorRef.current = null;
    const shown = displayedLinesRef.current;
    const index = anchorIndex(shown.map(({ line }) => line), anchor.startByte);
    let top = 0;
    if (index >= 0) {
      if (wordWrap) {
        const startByte = shown[index]?.line.startByte ?? "";
        top = surface.querySelector<HTMLElement>(`[data-line-start="${startByte}"]`)?.offsetTop ?? 0;
      } else {
        top = index * rowHeight;
      }
    }
    surface.scrollTop = Math.max(0, top + (index >= 0 ? anchor.offset : 0));
    // The scroll event this causes is not the reader scrolling.
    restoredScrollTopRef.current = surface.scrollTop;
    lastScrollTopRef.current = surface.scrollTop;
    setScrollTop(surface.scrollTop);
  }, [rowHeight, snapshot, wordWrap]);

  /** Slides the window when the view nears an edge in the direction it moves. */
  const maybeSlide = useCallback((moving: SlideDirection) => {
    const surface = surfaceRef.current;
    const current = snapshotRef.current;
    if (!surface || !current || markdownMode === "view") return;
    const direction = slideDirection({
      scrollTop: surface.scrollTop,
      scrollHeight: surface.scrollHeight,
      clientHeight: surface.clientHeight,
      hasNext: Boolean(current.next),
      atDocumentStart: (current.lines[0]?.startByte ?? "0") === "0",
    });
    if (direction === moving) void slideWindow(direction);
  }, [markdownMode, slideWindow]);

  // Another view of the same document (a second pane) advanced the
  // revision: reload this view in place so text and line markers stay current.
  useEffect(() => {
    const timer = window.setTimeout(() => {
      const current = snapshotRef.current;
      if (!current || current.documentId !== document.documentId || current.revision === document.revision) return;
      void load(currentCursor, false).catch(() => undefined);
    }, 80);
    return () => window.clearTimeout(timer);
  }, [currentCursor, document.documentId, document.revision, load]);

  // Saving keeps the revision but turns unsaved line markers into saved
  // ones, so the visible lines are fetched again when the document is clean.
  const savedStateRef = useRef({ documentId: document.documentId, dirty: document.dirty });
  useEffect(() => {
    const previous = savedStateRef.current;
    savedStateRef.current = { documentId: document.documentId, dirty: document.dirty };
    if (previous.documentId !== document.documentId || !previous.dirty || document.dirty) return;
    void load(currentCursor, false).catch(() => undefined);
  }, [currentCursor, document.dirty, document.documentId, load]);

  const readOnly = document.readOnly === true;
  /** Says why nothing happened when an edit is attempted in Read-Only mode. */
  const refuseEdit = useCallback(() => {
    if (!readOnly) return false;
    onStatus(READ_ONLY_MESSAGE);
    return true;
  }, [onStatus, readOnly]);

  // Edits and caret moves run strictly one after another, in the order they
  // were asked for. An edit must name the revision it follows, and a key
  // pressed before the previous edit has returned would otherwise name a stale
  // one and be refused, dropping the character; a caret move that overtook
  // typing would put the letters in the wrong place.
  const editChainRef = useRef<Promise<unknown>>(Promise.resolve());
  const editRevisionRef = useRef<string | null>(null);
  // Set before the text is on screen: a key pressed while this was still null would be dropped.
  // A snapshot drawn late must not take the revision back to before an edit.
  const editDocumentRef = useRef<string | null>(null);
  useLayoutEffect(() => {
    const known = editRevisionRef.current;
    if (snapshot && known !== null && editDocumentRef.current === snapshot.documentId
      && BigInt(snapshot.revision) < BigInt(known)) return;
    editDocumentRef.current = snapshot?.documentId ?? null;
    editRevisionRef.current = snapshot?.revision ?? null;
  }, [snapshot]);
  /** Runs after everything asked for before it. Never call it (or anything
   * that calls it) from inside `run` and wait: that would wait for itself. */
  const enqueue = useCallback(<T,>(run: () => Promise<T>): Promise<T> => {
    const result = editChainRef.current.then(run, run);
    editChainRef.current = result.catch(() => undefined);
    return result;
  }, []);
  useEffect(() => registerEditQueue(document.documentId, enqueue), [document.documentId, enqueue]);
  // Where recent edits changed the text, to place a click made on text drawn before them.
  const editShiftsRef = useRef<Array<{ documentId: string; revision: bigint; at: bigint; least: bigint; delta: bigint }>>([]);
  /** Where a position in the text of `shown` is now, after the edits since. */
  const currentByte = useCallback((byte: string, shown: ViewportSnapshot | null): string => {
    if (!shown) return byte;
    let position = BigInt(byte);
    for (const { documentId, revision, at, least, delta } of editShiftsRef.current) {
      if (documentId !== shown.documentId || revision <= BigInt(shown.revision) || position < at) continue;
      const moved = position + delta;
      position = moved > least ? moved : least;
    }
    return position.toString();
  }, []);
  const refreshRef = useRef(refresh);
  refreshRef.current = refresh;
  /** One edit against the newest revision; call it from inside the queue. */
  const runEdit = useCallback(
    async (
      id: "editor.insertText" | "editor.newline" | "editor.tab" | "editor.deleteBackward" | "editor.deleteForward"
        | "completion.accept",
      details: Record<string, unknown>,
    ) => {
      const revision = editRevisionRef.current;
      if (revision === null) return false;
      const before = snapshotRef.current;
      const updated = await executeCommand<DocumentSummary>({
        id,
        context: { windowId: "main", documentId: document.documentId },
        arguments: { expectedRevision: revision, ...details },
      });
      editRevisionRef.current = updated.revision;
      onDocumentChange(updated);
      await refreshRef.current();
      const caret = before?.selections[0];
      if (before && caret) {
        const [anchor, active] = [BigInt(caret.anchorByte), BigInt(caret.activeByte)];
        const at = anchor < active ? anchor : active;
        // Backspace leaves the caret before where the edit began: nothing after it moves further back.
        const after = BigInt(snapshotRef.current?.selections[0]?.activeByte ?? at);
        editShiftsRef.current = [...editShiftsRef.current.slice(-(MAX_EDIT_SHIFTS - 1)), {
          documentId: before.documentId, revision: BigInt(updated.revision),
          at, least: after < at ? after : at, delta: BigInt(updated.byteLen) - BigInt(before.documentByteLen),
        }];
      }
      return true;
    },
    [document.documentId, onDocumentChange],
  );
  const queueEdit = useCallback(
    (...edit: Parameters<typeof runEdit>) => enqueue(() => runEdit(...edit)),
    [enqueue, runEdit],
  );

  const insertText = useCallback(
    async (text: string, typed = false) => {
      if (refuseEdit()) return;
      try {
        // Typed keys may move a closing line left (`}`, `</`); pasted text never does.
        if (await queueEdit("editor.insertText", { text, overwrite, ...(typed ? { typed: true } : {}) })) onStatus("Edited");
        else if (!typed) onStatus(NOT_LOADED);
      } catch (error: unknown) {
        onStatus(error instanceof Error ? error.message : "Could not insert text");
      }
    },
    [onStatus, overwrite, queueEdit, refuseEdit],
  );

  /** Enter and Tab: core commands that indent for the document's language. */
  const runIndentingKey = useCallback(
    async (id: "editor.newline" | "editor.tab") => {
      if (refuseEdit()) return;
      try {
        if (await queueEdit(id, {})) onStatus("Edited");
      } catch (error: unknown) {
        onStatus(error instanceof Error ? error.message : "Could not insert text");
      }
    },
    [onStatus, queueEdit, refuseEdit],
  );

  const {
    completion, setCompletion, completionAt, completionListId,
    closeCompletion, requestCompletion, scheduleCompletion, acceptCompletion,
  } = useSuggestions({
    documentId: document.documentId, readOnly, suggest, viewDomId, editChainRef, editRevisionRef, queueEdit, onStatus,
    surfaceRef, snapshot, scrollTop,
  });

  const transferSelection = useCallback(
    async (cut: boolean, append = false) => {
      if (cut && refuseEdit()) return;
      try {
        await enqueue(async () => {
          const payload = await executeCommand<ClipboardPayload>({
            id: "editor.selectionText",
            context: { windowId: "main", documentId: document.documentId },
            arguments: null,
          });
          if (payload.text.length === 0) {
            onStatus("No text selected");
            return;
          }
          const written = append ? appendedClipboard(await readText().catch(() => ""), payload.text) : payload.text;
          await writeText(written);
          onClipboardText?.(written);
          if (cut) {
            const updated = await executeCommand<DocumentSummary>({
              id: "editor.deleteSelection",
              context: { windowId: "main", documentId: document.documentId },
              arguments: { expectedRevision: payload.revision },
            });
            editRevisionRef.current = updated.revision;
            onDocumentChange(updated);
            await refreshRef.current();
          }
          const qualifier = payload.hadInvalidUtf8 ? " with replacement characters" : "";
          onStatus(`${cut ? "Cut" : "Copied"}${append ? " and appended to the clipboard" : ""}${qualifier}`);
        });
      } catch (error: unknown) {
        onStatus(error instanceof Error ? error.message : "Clipboard operation failed");
      }
    },
    [document.documentId, enqueue, onClipboardText, onDocumentChange, onStatus, refuseEdit],
  );

  /** Paste & Copy: the selection goes to the clipboard and the clipboard's text replaces it. */
  const swapWithClipboard = async () => {
    if (refuseEdit()) return;
    try {
      await enqueue(async () => {
        const pasted = await readText();
        if (!pasted) { onStatus("The clipboard holds no text"); return; }
        const payload = await executeCommand<ClipboardPayload>({
          id: "editor.selectionText",
          context: { windowId: "main", documentId: document.documentId },
          arguments: null,
        });
        if (payload.text.length === 0) { onStatus("Select the text to swap with the clipboard"); return; }
        await writeText(payload.text);
        onClipboardText?.(payload.text);
        if (await runEdit("editor.insertText", { text: pasted, overwrite: false })) onStatus("Swapped the selection with the clipboard");
      });
    } catch (error: unknown) {
      onStatus(error instanceof Error ? error.message : "Clipboard operation failed");
    }
  };

  const runClipboard = (mode: ClipboardMode) => {
    if (mode === "pasteCopy") void swapWithClipboard();
    else void transferSelection(mode === "cutAppend", true);
  };

  // Paste from History waits for the first viewport like editor actions do.
  const handledInsert = useRef(insertRequest?.id);
  const pendingInsert = useRef<string | null>(null);
  const [insertTick, setInsertTick] = useState(0);
  const insertTextRef = useRef(insertText);
  insertTextRef.current = insertText;
  useEffect(() => {
    if (!insertRequest || insertRequest.id === handledInsert.current) return;
    handledInsert.current = insertRequest.id;
    pendingInsert.current = insertRequest.text;
    setMarkdownMode("edit");
    setInsertTick((tick) => tick + 1);
  }, [insertRequest, setMarkdownMode]);
  useEffect(() => {
    const text = pendingInsert.current;
    if (text === null || !snapshot) return;
    pendingInsert.current = null;
    void insertTextRef.current(text);
  }, [insertTick, snapshot === null]);

  const runHistory = useCallback(
    async (command: "editor.undo" | "editor.redo") => {
      if (refuseEdit()) return;
      try {
        await enqueue(async () => {
          const updated = await executeCommand<DocumentSummary>({
            id: command,
            context: { windowId: "main", documentId: document.documentId },
            arguments: null,
          });
          editRevisionRef.current = updated.revision;
          onDocumentChange(updated);
          await refreshRef.current();
        });
        onStatus(command === "editor.undo" ? "Undo" : "Redo");
      } catch (error: unknown) {
        onStatus(error instanceof Error ? error.message : command === "editor.undo" ? "Could not undo" : "Could not redo");
      }
    },
    [document.documentId, enqueue, onDocumentChange, onStatus, refuseEdit],
  );

  /** Sets the selections; call it from inside the queue. */
  const applySelections = useCallback(
    async (selections: Selection[]) => {
      await executeCommand<Selection[]>({
        id: "editor.setSelections",
        context: { windowId: "main", documentId: document.documentId },
        arguments: { selections },
      });
      setSnapshot((current) => current ? { ...current, selections } : current);
    },
    [document.documentId, setSnapshot],
  );

  /** Sets the selections picked on the text now shown, after earlier edits. */
  const commitSelections = useCallback(
    (selections: Selection[]) => {
      const shown = drawnSnapshotRef.current;
      return enqueue(() => applySelections(selections.map(({ anchorByte, activeByte }) => ({
        anchorByte: currentByte(anchorByte, shown), activeByte: currentByte(activeByte, shown),
      }))));
    },
    [applySelections, currentByte, enqueue],
  );

  const commitRectangularSelection = useCallback(
    (selection: RectangularSelection) => enqueue(async () => {
      const committed = await executeCommand<RectangularSelection>({
        id: "editor.setRectangularSelection",
        context: { windowId: "main", documentId: document.documentId },
        arguments: {
          anchorByte: selection.anchorByte,
          activeByte: selection.activeByte,
          anchorColumn: selection.anchorColumn,
          activeColumn: selection.activeColumn,
        },
      });
      setSnapshot((current) => current
        ? {
            ...current,
            selections: [{ anchorByte: committed.activeByte, activeByte: committed.activeByte }],
            rectangularSelection: committed,
          }
        : current);
    }),
    [document.documentId, enqueue, setSnapshot],
  );

  const revealSelections = useCallback(
    async (selections: Selection[]) => {
      const snapshot = snapshotRef.current;
      const active = BigInt(selections[0]?.activeByte ?? "0");
      const frozen = frozenLineRef.current;
      const caretIsVisible = snapshot ? viewportContainsByte(snapshot, active)
        || (frozen !== null && viewportContainsByte({ ...snapshot, lines: [frozen] }, active)) : false;
      if (caretIsVisible) {
        setSnapshot((current) => current ? { ...current, selections } : current);
        if (snapshot) scrollCaretIntoView(active, snapshot);
        return;
      }
      const revealed = await getViewportAt({
        documentId: document.documentId,
        byteOffset: active.toString(),
        maxBytes: VIEWPORT_BYTES,
      });
      const first = revealed.lines[0];
      setCurrentCursor({
        byteOffset: first?.startByte ?? active.toString(),
        line: first?.line ?? "1",
        lineContinuation: first?.continuation ?? false,
      });
      setSnapshot({ ...revealed, selections });
      setScrollTop(0);
      if (surfaceRef.current) surfaceRef.current.scrollTop = 0;
    },
    [document.documentId, scrollCaretIntoView, setSnapshot],
  );
  const revealRef = useRef(revealSelections);
  revealRef.current = revealSelections;

  useEffect(() => {
    const finishDrag = (event: PointerEvent) => {
      const drag = dragSelectionRef.current;
      if (!drag || drag.pointerId !== event.pointerId) return;
      dragSelectionRef.current = null;
      setDropTargetByte(null);
      setTextDragCursor(null);
      if (drag.move) {
        const move = drag.move;
        if (event.type === "pointercancel") return;
        if (!move.started) {
          void commitSelections([{ anchorByte: move.pressByte, activeByte: move.pressByte }])
            .catch((error: unknown) => onStatus(error instanceof Error ? error.message : "Could not place caret"));
          return;
        }
        if (!move.validDrop || !snapshot) return;
        const copy = copyModifierHeld(event);
        // It names the revision it was dragged on, so it is refused, not misplaced, if that is gone.
        void enqueue(async () => {
          const updated = await executeCommand<DocumentSummary>({
            id: "editor.moveSelectedText",
            context: { windowId: "main", documentId: document.documentId },
            arguments: {
              expectedRevision: snapshot.revision,
              startByte: move.startByte,
              endByte: move.endByte,
              destinationByte: move.destinationByte,
              copy,
            },
          });
          editRevisionRef.current = updated.revision;
          onDocumentChange(updated);
          await refreshRef.current();
          onStatus(copy ? "Copied selected text" : "Moved selected text");
        }).catch((error: unknown) => {
          onStatus(error instanceof Error ? error.message : "Could not move selected text");
          void refresh();
        });
        return;
      }
      if (event.type === "pointercancel") return;
      const commit = drag.rectangularSelection
        ? commitRectangularSelection(drag.rectangularSelection)
        : commitSelections(drag.selections);
      void commit.catch((error: unknown) => {
        onStatus(error instanceof Error ? error.message : "Could not update selection");
      });
    };
    const trackOutside = (event: PointerEvent) => {
      const move = dragSelectionRef.current?.move;
      if (!move?.started) return;
      if (event.target instanceof Node && !surfaceRef.current?.contains(event.target)) {
        move.validDrop = false;
        setDropTargetByte(null);
        setTextDragCursor("invalid");
      }
    };
    window.addEventListener("pointermove", trackOutside);
    window.addEventListener("pointerup", finishDrag);
    window.addEventListener("pointercancel", finishDrag);
    return () => {
      window.removeEventListener("pointermove", trackOutside);
      window.removeEventListener("pointerup", finishDrag);
      window.removeEventListener("pointercancel", finishDrag);
    };
  }, [commitRectangularSelection, commitSelections, document.documentId, enqueue, onDocumentChange, onStatus, refresh, snapshot]);

  const moveHorizontal = useCallback(
    (direction: HorizontalDirection, extend: boolean) => enqueue(async () => {
      const selections = await executeCommand<Selection[]>({
        id: "editor.moveHorizontal",
        context: { windowId: "main", documentId: document.documentId },
        arguments: { direction, extend },
      });
      await revealRef.current(selections);
    }),
    [document.documentId, enqueue],
  );

  // The x position Up and Down aim for, kept while the caret only moves vertically.
  const verticalGoalRef = useRef<{ byte: string; x: number } | null>(null);

  /** With word wrap on, the selections one visual row up or down, or null when the core should move. */
  const wrappedRowMove = useCallback(
    (direction: "up" | "down", extend: boolean): Selection[] | null => {
      const surface = surfaceRef.current;
      const selection = snapshot?.selections[0];
      if (!wordWrap || !surface || !snapshot || !selection
        || snapshot.selections.length !== 1 || snapshot.rectangularSelection) return null;
      const caret = surface.querySelector<HTMLElement>(".editor-line .caret");
      const caretBounds = caret?.getBoundingClientRect();
      const code = caret?.closest("code");
      if (!caretBounds || !code) return null;
      const goal = verticalGoalRef.current;
      const x = goal?.byte === selection.activeByte ? goal.x : caretBounds.left;
      const step = parseFloat(getComputedStyle(code).lineHeight) || rowHeight;
      const y = caretBounds.top + caretBounds.height / 2 + (direction === "up" ? -step : step);
      const surfaceBounds = surface.getBoundingClientRect();
      if (y < surfaceBounds.top || y > surfaceBounds.bottom) return null;
      const row = surface.ownerDocument.elementFromPoint(x, y)?.closest<HTMLElement>(".editor-line");
      // Rows between the frozen line and the next one may be scrolled away: the core knows which is next.
      if (caret?.closest(".frozen-line") || row?.closest(".frozen-line")) return null;
      const target = row && surface.contains(row)
        ? snapshot.lines.find((line) => line.startByte === row.dataset.lineStart) : undefined;
      const targetCode = row?.querySelector("code");
      if (!target || !targetCode) return null;
      const index = utf16IndexAtPoint(target.text.length, x, y, targetCode);
      if (index === null) return null;
      const activeByte = (BigInt(target.startByte)
        + BigInt(byteOffsetForUtf16(target.text, target.sourceByteWidths, index))).toString();
      if (activeByte === selection.activeByte) return null;
      verticalGoalRef.current = { byte: activeByte, x };
      return [{ anchorByte: extend ? selection.anchorByte : activeByte, activeByte }];
    },
    [rowHeight, snapshot, wordWrap],
  );

  const wrappedRowMoveRef = useRef(wrappedRowMove);
  wrappedRowMoveRef.current = wrappedRowMove;
  const wordWrapRef = useRef(wordWrap);
  wordWrapRef.current = wordWrap;

  const moveVertical = useCallback(
    (direction: "up" | "down", extend: boolean) => enqueue(async () => {
      // Moving by visual row measures the screen, which must show the latest edit first.
      for (let wait = 0; wordWrapRef.current && wait < 20 && drawnSnapshotRef.current !== snapshotRef.current; wait += 1) {
        await new Promise((resolve) => window.setTimeout(resolve, 5));
      }
      const wrapped = wrappedRowMoveRef.current(direction, extend);
      if (wrapped) {
        await applySelections(wrapped);
        await revealRef.current(wrapped);
        return;
      }
      const selections = await executeCommand<Selection[]>({
        id: "editor.moveVertical",
        context: { windowId: "main", documentId: document.documentId },
        arguments: { direction, extend },
      });
      await revealRef.current(selections);
    }),
    [applySelections, document.documentId, enqueue],
  );

  const transformSelections = useCallback(
    async (transform: TextTransformName) => {
      if (refuseEdit()) return;
      try {
        const ran = await enqueue(async () => {
          const revision = editRevisionRef.current;
          if (revision === null) return false;
          const updated = await executeCommand<DocumentSummary>({
            id: "editor.transformSelections",
            context: { windowId: "main", documentId: document.documentId },
            arguments: { expectedRevision: revision, transform },
          });
          editRevisionRef.current = updated.revision;
          onDocumentChange(updated);
          await refreshRef.current();
          return true;
        });
        onStatus(ran ? TRANSFORM_STATUS[transform] : NOT_LOADED);
      } catch (error: unknown) {
        onStatus(error instanceof Error ? error.message : "Text transform failed");
      }
    },
    [document.documentId, enqueue, onDocumentChange, onStatus, refuseEdit],
  );

  const deleteForward = useCallback(async () => {
    if (refuseEdit()) return;
    try {
      await queueEdit("editor.deleteForward", {});
    } catch (error: unknown) {
      onStatus(error instanceof Error ? error.message : "Could not delete");
    }
  }, [onStatus, queueEdit, refuseEdit]);

  const selectAll = useCallback(async () => {
    try {
      await enqueue(async () => {
        const selections = await executeCommand<Selection[]>({
          id: "editor.selectAll",
          context: { windowId: "main", documentId: document.documentId },
          arguments: null,
        });
        setSnapshot((current) => current ? { ...current, selections, rectangularSelection: undefined } : current);
      });
      onStatus("Selected all");
    } catch (error: unknown) {
      onStatus(error instanceof Error ? error.message : "Could not select all");
    }
  }, [document.documentId, enqueue, onStatus, setSnapshot]);

  // Line operations join the typed-edit queue so they never act on a stale revision.
  const runLineOperation = useCallback(async (operation: LineOperation) => {
    if (operation !== "selectLines" && refuseEdit()) return;
    const run = async () => {
      const revision = editRevisionRef.current;
      if (revision === null) return false;
      const result = await executeCommand<LineEditResult>({
        id: "editor.lineOperation",
        context: { windowId: "main", documentId: document.documentId },
        arguments: { expectedRevision: revision, operation },
      });
      editRevisionRef.current = result.document.revision;
      onDocumentChange(result.document);
      await refreshRef.current();
      return true;
    };
    const result = enqueue(run);
    try {
      // Success is reported only for an edit that ran.
      onStatus(await result ? LINE_OPERATION_STATUS[operation] : NOT_LOADED);
    } catch (error: unknown) {
      onStatus(error instanceof Error ? error.message : "Line operation failed");
    }
  }, [document.documentId, enqueue, onDocumentChange, onStatus, refuseEdit]);

  const pasteFromClipboard = useCallback(async () => {
    if (refuseEdit()) return;
    try {
      // Read inside the queue, so a key pressed right after pasting stays after the pasted text.
      const pasted = await enqueue(async () => {
        const text = await readText();
        return text ? await runEdit("editor.insertText", { text, overwrite }) : null;
      });
      onStatus(pasted === null ? "The clipboard holds no text" : pasted ? "Edited" : NOT_LOADED);
    } catch (error: unknown) {
      onStatus(error instanceof Error ? error.message : "Could not read the clipboard");
    }
  }, [enqueue, onStatus, overwrite, refuseEdit, runEdit]);

  const convertLineEndings = async (target: LineEnding) => {
    if (refuseEdit()) return;
    const run = async () => {
      const revision = editRevisionRef.current;
      if (revision === null) return null;
      const result = await executeCommand<LineEndingConversion>({
        id: "editor.convertLineEndings",
        context: { windowId: "main", documentId: document.documentId },
        arguments: { expectedRevision: revision, target },
      });
      editRevisionRef.current = result.document.revision;
      onDocumentChange(result.document);
      await refreshRef.current();
      return result.converted;
    };
    const result = enqueue(run);
    const label = LINE_ENDING_LABELS[target];
    try {
      const converted = await result;
      if (converted === null) { onStatus(NOT_LOADED); return; }
      onStatus(converted === 0 ? `Line endings are already ${label}`
        : `Converted ${converted.toLocaleString()} line ${converted === 1 ? "ending" : "endings"} to ${label}`);
    } catch (error: unknown) {
      onStatus(error instanceof Error ? error.message : "Could not convert line endings");
    }
  };

  const deleteBookmarkedLines = async () => {
    if (refuseEdit()) return;
    const run = async () => {
      const revision = editRevisionRef.current;
      if (revision === null) return false;
      const result = await executeCommand<LineEditResult>({
        id: "editor.deleteBookmarkedLines",
        context: { windowId: "main", documentId: document.documentId },
        arguments: { expectedRevision: revision },
      });
      editRevisionRef.current = result.document.revision;
      onDocumentChange(result.document);
      await refreshRef.current();
      return true;
    };
    const result = enqueue(run);
    try {
      onStatus(await result ? "Deleted bookmarked lines" : NOT_LOADED);
    } catch (error: unknown) {
      onStatus(error instanceof Error ? error.message : "Could not delete bookmarked lines");
    }
  };

  const matchBrace = async () => {
    const pairs = snapshot?.syntax?.bracketPairs ?? [];
    const caret = BigInt(caretByteRef.current);
    const at = pairs.find((pair) => {
      const open = BigInt(pair.openByte);
      const close = BigInt(pair.closeByte);
      return caret === open || caret === open + 1n || caret === close || caret === close + 1n;
    });
    // Next to a bracket: its partner. Otherwise: the closing bracket of the innermost enclosing pair.
    const target = at
      ? (caret === BigInt(at.openByte) || caret === BigInt(at.openByte) + 1n ? at.closeByte : at.openByte)
      : pairs
        .filter((pair) => BigInt(pair.openByte) < caret && caret <= BigInt(pair.closeByte))
        .sort((left, right) => Number(BigInt(right.openByte) - BigInt(left.openByte)))[0]?.closeByte;
    if (!target) { onStatus("No bracket at the caret"); return; }
    rememberPosition();
    await moveCaretTo(target);
  };

  const navigate = async (action: NavigationAction) => {
    try {
      switch (action) {
        case "findNext":
        case "findPrevious":
          if (findQuery) await runFind(action === "findNext" ? "next" : "previous");
          else onOpenFind?.("find");
          return;
        case "goToLine": setGoToOpen(true); return;
        case "matchBrace": await matchBrace(); return;
        case "nextChange":
        case "previousChange": {
          const target = await executeCommand<string | null>({
            id: "editor.changeNear",
            context: { windowId: "main", documentId: document.documentId },
            arguments: { fromByte: caretByteRef.current, direction: action === "nextChange" ? "next" : "previous" },
          });
          if (target === null || target === undefined) { onStatus(action === "nextChange" ? "No later change" : "No earlier change"); return; }
          rememberPosition();
          await moveCaretTo(target);
          onStatus(action === "nextChange" ? "Next change" : "Previous change");
          return;
        }
        case "navigateBack":
        case "navigateForward": {
          const from = action === "navigateBack" ? backHistory : forwardHistory;
          const to = action === "navigateBack" ? forwardHistory : backHistory;
          const target = from.current.at(-1);
          if (target === undefined) { onStatus(action === "navigateBack" ? "Nothing to go back to" : "Nothing to go forward to"); return; }
          from.current = from.current.slice(0, -1);
          to.current = [...to.current.slice(-(MAX_NAVIGATION_HISTORY - 1)), caretByteRef.current];
          await moveCaretTo(target);
          return;
        }
        case "nextBookmark": await moveToBookmark("next"); return;
        case "previousBookmark": await moveToBookmark("previous"); return;
        case "toggleBookmark": await toggleBookmark(); return;
        case "clearBookmarks": await clearBookmarks(); return;
        case "deleteBookmarkedLines": await deleteBookmarkedLines(); return;
        case "listBookmarks": {
          const lines = await executeCommand<FoundLine[]>({
            id: "editor.bookmarkLines",
            context: { windowId: "main", documentId: document.documentId },
            arguments: null,
          });
          if (!lines?.length) { onStatus("There are no bookmarks"); return; }
          onShowResults?.({
            title: `Bookmarks in ${document.name}`, truncated: false, multipleSources: false,
            rows: lines.map((line) => ({
              key: `${document.documentId}:${line.startByte}`, documentId: document.documentId, line: line.line,
              text: line.truncated ? `${line.text}…` : line.text,
              startByte: line.startByte, endByte: line.startByte, lineStartByte: line.startByte,
            })),
          });
          return;
        }
      }
    } catch (error: unknown) {
      onStatus(error instanceof Error ? error.message : "Navigation failed");
    }
  };

  const [numberBarOpen, setNumberBarOpen] = useState(false);
  const [numberStart, setNumberStart] = useState("1");
  const [numberStep, setNumberStep] = useState("1");
  const [numberPadding, setNumberPadding] = useState<NumberPadding>("none");
  /** Runs a revision-checked command that returns the updated document, after earlier edits. */
  const editRevisioned = async (id: string, details: Record<string, unknown>): Promise<DocumentSummary | null> => {
    const run = async () => {
      const revision = editRevisionRef.current;
      if (revision === null) return null;
      const updated = await executeCommand<DocumentSummary>({
        id, context: { windowId: "main", documentId: document.documentId }, arguments: { expectedRevision: revision, ...details },
      });
      editRevisionRef.current = updated.revision;
      onDocumentChange(updated);
      await refreshRef.current();
      return updated;
    };
    const result = enqueue(run);
    return result;
  };
  const insertNumbers = async () => {
    if (refuseEdit()) return;
    const start = Number(numberStart.trim());
    const step = Number(numberStep.trim() || "1");
    if (!numberStart.trim() || !Number.isSafeInteger(start) || !Number.isSafeInteger(step)) {
      onStatus("Start and step must be whole numbers");
      return;
    }
    try {
      if (await editRevisioned("editor.insertNumberSequence", { sequence: { start, step, padding: numberPadding } })) {
        setNumberBarOpen(false);
        inputRef.current?.focus({ preventScroll: true });
        onStatus("Inserted numbers");
      }
    } catch (error: unknown) {
      onStatus(error instanceof Error ? error.message : "Could not insert numbers");
    }
  };
  const sumNumbers = async () => {
    try {
      const result = await executeCommand<NumberSum>({
        id: "editor.sumNumbers", context: { windowId: "main", documentId: document.documentId }, arguments: null,
      });
      onStatus(result.count === 0 ? "No numbers in the selection"
        : `Sum: ${result.sum} (${result.count.toLocaleString()} ${result.count === 1 ? "number" : "numbers"})`);
    } catch (error: unknown) {
      onStatus(error instanceof Error ? error.message : "Could not add the numbers");
    }
  };
  const justifyColumns = async (justify: Justify) => {
    if (refuseEdit()) return;
    try {
      if (await editRevisioned("editor.justifyColumns", { justify })) {
        onStatus(`${justify === "left" ? "Left" : justify === "center" ? "Center" : "Right"} justified`);
      }
    } catch (error: unknown) {
      onStatus(error instanceof Error ? error.message : "Could not justify the columns");
    }
  };

  const runEditorAction = (action: EditorActionName) => {
    const kind = EDITOR_ACTION_KINDS[action];
    if ("line" in kind) void runLineOperation(kind.line);
    else if ("clipboard" in kind) runClipboard(kind.clipboard);
    else if ("justify" in kind) void justifyColumns(kind.justify);
    else if ("column" in kind) {
      if (kind.column === "sumNumbers") void sumNumbers();
      else if (!refuseEdit()) setNumberBarOpen(true);
    }
    else if ("transform" in kind) void transformSelections(kind.transform);
    else if ("navigate" in kind) void navigate(kind.navigate);
    else if ("lineEnding" in kind) void convertLineEndings(kind.lineEnding);
    else if ("suggest" in kind) requestCompletion("shortcut");
    else void insertText(formatDateTime(new Date()));
  };
  const runEditorActionRef = useRef(runEditorAction);
  runEditorActionRef.current = runEditorAction;
  // A request that arrives before the first viewport (just after a remount,
  // or Tree giving way to Raw) waits for it: until then there is no revision
  // to edit against. Search requests wait the same way below.
  const handledEditorAction = useRef(editorAction?.id);
  const pendingEditorAction = useRef<EditorActionName | null>(null);
  const [editorActionTick, setEditorActionTick] = useState(0);
  useEffect(() => {
    if (!editorAction || editorAction.id === handledEditorAction.current) return;
    handledEditorAction.current = editorAction.id;
    pendingEditorAction.current = editorAction.action;
    setMarkdownMode("edit");
    setEditorActionTick((tick) => tick + 1);
  }, [editorAction, setMarkdownMode]);
  useEffect(() => {
    const action = pendingEditorAction.current;
    if (!action || !snapshot) return;
    pendingEditorAction.current = null;
    runEditorActionRef.current(action);
  }, [editorActionTick, snapshot === null]);

  const toggleBookmark = useCallback(async () => {
    await enqueue(async () => {
      await executeCommand({
        id: "editor.toggleBookmark",
        context: { windowId: "main", documentId: document.documentId },
        arguments: null,
      });
      await refreshRef.current();
    });
    onStatus("Bookmark toggled");
  }, [document.documentId, enqueue, onStatus]);

  // Go Back / Go Forward: caret positions from before each jump.
  const backHistory = useRef<string[]>([]);
  const forwardHistory = useRef<string[]>([]);
  const caretByteRef = useRef("0");
  caretByteRef.current = snapshot?.selections[0]?.activeByte ?? "0";
  const rememberPosition = useCallback(() => {
    const here = caretByteRef.current;
    if (backHistory.current.at(-1) !== here) {
      backHistory.current = [...backHistory.current.slice(-(MAX_NAVIGATION_HISTORY - 1)), here];
    }
    forwardHistory.current = [];
  }, []);
  const moveCaretTo = useCallback(async (byte: string) => {
    const selection = { anchorByte: byte, activeByte: byte };
    await enqueue(async () => {
      await applySelections([selection]);
      await revealRef.current([selection]);
    });
  }, [applySelections, enqueue]);

  const moveToBookmark = useCallback(
    async (direction: "previous" | "next") => {
      rememberPosition();
      await enqueue(async () => {
        const selections = await executeCommand<Selection[]>({
          id: "editor.moveToBookmark",
          context: { windowId: "main", documentId: document.documentId },
          arguments: { direction },
        });
        await revealRef.current(selections);
      });
      onStatus(`${direction === "next" ? "Next" : "Previous"} bookmark`);
    },
    [document.documentId, enqueue, onStatus, rememberPosition],
  );

  const clearBookmarks = useCallback(async () => {
    await executeCommand({
      id: "editor.clearBookmarks",
      context: { windowId: "main", documentId: document.documentId },
      arguments: null,
    });
    await refresh();
    onStatus("Bookmarks cleared");
  }, [document.documentId, onStatus, refresh]);

  const setEncoding = useCallback(
    async (encoding: TextEncoding) => {
      await enqueue(async () => {
        const updated = await executeCommand<DocumentSummary>({
          id: "editor.setEncoding",
          context: { windowId: "main", documentId: document.documentId },
          arguments: { encoding },
        });
        editRevisionRef.current = updated.revision;
        onDocumentChange(updated);
        await load(currentCursor);
      });
      onStatus(encoding === "utf8" ? "Encoding: UTF-8" : "Encoding: Windows-1252");
    },
    [currentCursor, document.documentId, enqueue, load, onDocumentChange, onStatus],
  );

  const setLanguage = useCallback(
    async (languageId: string) => {
      await enqueue(async () => {
        const updated = await executeCommand<DocumentSummary>({
          id: "language.set",
          context: { windowId: "main", documentId: document.documentId },
          arguments: { languageId },
        });
        editRevisionRef.current = updated.revision;
        setCollapsedFolds([]);
        // The summary carries the new language's tools and preview.
        onDocumentChange(updated);
        await load(currentCursor);
      });
      onStatus(`Language: ${languages.find((language) => language.id === languageId)?.displayName ?? languageId}`);
    },
    [currentCursor, document, enqueue, languages, load, onDocumentChange, onStatus],
  );

  const searchOptions = useCallback((): SearchOptions => ({
    mode: regexSearch ? "regex" : "literal",
    caseSensitive,
    wholeWord,
    ...(searchColumns ? { columns: searchColumns } : {}),
  }), [caseSensitive, regexSearch, searchColumns, wholeWord]);

  // "Highlight all" paints the matches the core finds in the visible lines,
  // so highlights always agree with Find Next.
  const visibleStart = snapshot?.lines[0]?.startByte;
  const visibleEnd = snapshot?.lines.at(-1)?.endByte;
  const highlightRequest = useRef(0);
  useEffect(() => {
    const request = ++highlightRequest.current;
    if (!highlightMatches || !findQuery || visibleStart === undefined || visibleEnd === undefined) {
      setRangeMatches([]);
      return;
    }
    executeCommand<RangeMatches>({
      id: "search.matchesInRange",
      context: { windowId: "main", documentId: document.documentId },
      arguments: { query: findQuery, options: searchOptions(), startByte: visibleStart, endByte: visibleEnd },
    }).then((result) => {
      if (request === highlightRequest.current) {
        setRangeMatches(result.matches.map((match) => ({ start: BigInt(match.startByte), end: BigInt(match.endByte) })));
      }
    }).catch(() => {
      // An unfinished or invalid pattern simply paints nothing; Find reports the error.
      if (request === highlightRequest.current) setRangeMatches([]);
    });
  }, [document.documentId, findQuery, highlightMatches, searchOptions, snapshot?.revision, visibleEnd, visibleStart]);

  const runFind = useCallback(async (direction: "previous" | "next") => {
    if (!snapshotRef.current || findQuery.length === 0) {
      onStatus("Enter text to find");
      return;
    }
    try {
      await enqueue(async () => {
        const primary = snapshotRef.current?.selections[0] ?? { anchorByte: "0", activeByte: "0" };
        const anchor = BigInt(primary.anchorByte);
        const active = BigInt(primary.activeByte);
        const startByte = direction === "next"
          ? (anchor > active ? anchor : active)
          : (anchor < active ? anchor : active);
          const result = await executeCommand<FindResult>({
            id: "search.find",
            context: { windowId: "main", documentId: document.documentId },
            arguments: {
              query: findQuery,
              options: searchOptions(),
              startByte: startByte.toString(),
              direction,
              wrap: true,
            },
          });
          if (!result.selection) {
            setCurrentFindMatch(null);
            onStatus(`No matches for “${findQuery}”`);
            return;
          }
          setCurrentFindMatch(result.selection);
          rememberPosition();
          await revealRef.current([result.selection]);
          onStatus(`${result.wrapped ? "Wrapped to " : ""}${direction} match`);
      });
    } catch (error: unknown) {
      onStatus(error instanceof Error ? error.message : "Search failed");
    }
  }, [document.documentId, enqueue, findQuery, onStatus, rememberPosition, searchOptions]);

  const replaceCurrent = useCallback(async () => {
    if (!snapshot) return;
    const primary = snapshot.selections[0];
    if (
      !primary
      || !currentFindMatch
      || primary.anchorByte !== currentFindMatch.anchorByte
      || primary.activeByte !== currentFindMatch.activeByte
    ) {
      await runFind("next");
      return;
    }
    const start = BigInt(primary.anchorByte) < BigInt(primary.activeByte)
      ? primary.anchorByte
      : primary.activeByte;
    const end = BigInt(primary.anchorByte) > BigInt(primary.activeByte)
      ? primary.anchorByte
      : primary.activeByte;
    try {
      // The core checks the range is still a match and fills in group references ($1, ${name}).
      await enqueue(async () => {
        const updated = await executeCommand<DocumentSummary>({
          id: "search.replaceMatch",
          context: { windowId: "main", documentId: document.documentId },
          arguments: {
            expectedRevision: snapshot.revision,
            query: findQuery,
            replacement,
            options: searchOptions(),
            startByte: start,
            endByte: end,
          },
        });
        editRevisionRef.current = updated.revision;
        onDocumentChange(updated);
        setCurrentFindMatch(null);
        await refreshRef.current();
      });
      onStatus("Replaced match");
    } catch (error: unknown) {
      onStatus(error instanceof Error ? error.message : "Replace failed");
    }
  }, [currentFindMatch, document.documentId, enqueue, findQuery, onDocumentChange, onStatus, replacement, runFind, searchOptions, snapshot]);

  const replaceAll = useCallback(async (within?: { startByte: string; endByte: string }) => {
    if (!snapshot || findQuery.length === 0) {
      onStatus("Enter text to replace");
      return;
    }
    try {
      const result = await enqueue(async () => {
        const result = await executeCommand<ReplaceAllResult>({
          id: "search.replaceAll",
          context: { windowId: "main", documentId: document.documentId },
          arguments: {
            // A range was picked on the text shown, so it holds for that revision only.
            expectedRevision: within ? snapshot.revision : editRevisionRef.current ?? snapshot.revision,
            query: findQuery,
            replacement,
            options: searchOptions(),
            ...(within ? { within } : {}),
          },
        });
        editRevisionRef.current = result.document.revision;
        onDocumentChange(result.document);
        setCurrentFindMatch(null);
        await refreshRef.current();
        return result;
      });
      onStatus(`Replaced ${result.replacements} match${result.replacements === 1 ? "" : "es"}`);
    } catch (error: unknown) {
      onStatus(error instanceof Error ? error.message : "Replace all failed");
    }
  }, [document.documentId, enqueue, findQuery, onDocumentChange, onStatus, replacement, searchOptions, snapshot]);

  const runGoToLine = () => {
    const match = /^([1-9]\d{0,18})(?:\s*[:,]\s*([1-9]\d{0,8}))?$/.exec(goToLine.trim());
    if (!match) { onStatus("Enter a line number, or line:column"); return; }
    const line = match[1] ?? "1";
    const column = Number(match[2] ?? "1");
    rememberPosition();
    void enqueue(async () => {
      const revealed = await getViewportLine({ documentId: document.documentId, line, maxBytes: VIEWPORT_BYTES });
      const first = revealed.lines[0];
      // The column counts characters; it stops at the end of the line.
      const characters = first ? Array.from(first.text) : [];
      const units = characters.slice(0, column - 1).join("").length;
      const caret = first
        ? (BigInt(first.startByte) + BigInt(byteOffsetForUtf16(first.text, first.sourceByteWidths, units))).toString()
        : "0";
      setCurrentCursor({ byteOffset: caret, line: first?.line ?? "1", lineContinuation: first?.continuation ?? false });
      setSnapshot(revealed);
      setScrollTop(0);
      if (surfaceRef.current) surfaceRef.current.scrollTop = 0;
      await applySelections([{ anchorByte: caret, activeByte: caret }]);
      setGoToOpen(false);
      inputRef.current?.focus({ preventScroll: true });
      onStatus(first?.line === line ? `Line ${line}` : `Line ${line} is past the end; showing line ${first?.line ?? "1"}`);
    }).catch((error: unknown) => onStatus(error instanceof Error ? error.message : "Could not go to line"));
  };

  // A Search panel action: adopt its query and options, then run it once the
  // find functions have picked them up.
  const handledSearch = useRef(searchRequest?.id ?? 0);
  const pendingSearch = useRef<SearchRequest["action"] | null>(null);
  const pendingWithin = useRef<SearchRequest["within"]>(undefined);
  const [searchTick, setSearchTick] = useState(0);
  useEffect(() => {
    if (!searchRequest || searchRequest.id === handledSearch.current) return;
    handledSearch.current = searchRequest.id;
    setFindQuery(searchRequest.query);
    setReplacement(searchRequest.replacement);
    setRegexSearch(searchRequest.regex);
    setCaseSensitive(searchRequest.caseSensitive);
    setWholeWord(searchRequest.wholeWord ?? false);
    setSearchColumns(searchRequest.columns);
    if (searchRequest.highlight !== undefined) setHighlightMatches(searchRequest.highlight);
    pendingWithin.current = searchRequest.within;
    pendingSearch.current = searchRequest.action;
    setMarkdownMode("edit");
    setSearchTick((tick) => tick + 1);
  }, [searchRequest, setMarkdownMode]);
  useEffect(() => {
    const action = pendingSearch.current;
    if (!action || !snapshot) return;
    pendingSearch.current = null;
    if (action === "replace") void replaceCurrent();
    else if (action === "replaceAll") void replaceAll(pendingWithin.current);
    else if (action === "next" || action === "previous") void runFind(action);
    // Runs once per request; the functions above are current for this render.
  }, [searchTick, snapshot === null]);

  /** Page Up and Page Down: scroll a screen, sliding the window as needed. */
  const scrollPage = (direction: SlideDirection) => {
    const surface = surfaceRef.current;
    if (!surface) return;
    const step = Math.max(rowHeight, surface.clientHeight - rowHeight - frozenHeight());
    surface.scrollTop = Math.max(0, surface.scrollTop + (direction === "next" ? step : -step));
    setScrollTop(surface.scrollTop);
    maybeSlide(direction);
  };

  /** A drag at an edge with nothing left to scroll: continue into the window
   * beyond it, extending the selection to the first line past the edge. */
  const loadDragPage = async (direction: SlideDirection) => {
    if (!snapshot || dragPageLoadRef.current || slidingRef.current) return;
    const firstStart = snapshot.lines[0]?.startByte ?? "0";
    const probe = direction === "previous" ? backwardProbeByte(firstStart) : null;
    const cursor = direction === "next" ? snapshot.next : null;
    if (direction === "next" ? !cursor : probe === null) return;
    dragPageLoadRef.current = true;
    try {
      const loaded = cursor
        ? await load(cursor)
        : await getViewportAt({ documentId: document.documentId, byteOffset: probe ?? "0", maxBytes: VIEWPORT_BYTES });
      if (!cursor) {
        const first = loaded.lines[0];
        setCurrentCursor({
          byteOffset: first?.startByte ?? "0", line: first?.line ?? "1", lineContinuation: first?.continuation ?? false,
        });
        setSnapshot(loaded);
      }
      // Going back, the line just before the old window's first line.
      const before = anchorIndex(loaded.lines, firstStart);
      const boundaryLine = direction === "next"
        ? loaded.lines[0]
        : loaded.lines[before > 0 ? before - 1 : loaded.lines.length - 1];
      const boundaryOffset = boundaryLine
        ? (BigInt(boundaryLine.startByte)
          + BigInt(boundaryLine.sourceByteWidths.reduce(
            (total, width) => total + width,
            0,
          ))).toString()
        : firstStart;
      const drag = dragSelectionRef.current;
      if (drag && !drag.move) {
        const target = drag.selections[drag.targetIndex];
        if (target) {
          drag.selections[drag.targetIndex] = drag.rectangularSelection
            ? { anchorByte: boundaryOffset, activeByte: boundaryOffset }
            : { ...target, activeByte: boundaryOffset };
        }
        if (drag.rectangularSelection && boundaryLine) {
          const byteWithinLine = Number(BigInt(boundaryOffset) - BigInt(boundaryLine.startByte));
          drag.rectangularSelection = {
            ...drag.rectangularSelection,
            activeByte: boundaryOffset,
            activeLine: boundaryLine.line,
            activeColumn: scalarColumnForByte(
              boundaryLine.text,
              boundaryLine.sourceByteWidths,
              byteWithinLine,
            ),
          };
        }
        setSnapshot({
          ...loaded,
          selections: drag.selections,
          rectangularSelection: drag.rectangularSelection,
        });
      }
      if (direction === "previous") {
        requestAnimationFrame(() => {
          const surface = surfaceRef.current;
          if (!surface) return;
          surface.scrollTop = Math.max(0, surface.scrollHeight - surface.clientHeight);
          setScrollTop(surface.scrollTop);
        });
      }
    } catch (error: unknown) {
      onStatus(error instanceof Error ? error.message : "Could not continue drag selection");
    } finally {
      dragPageLoadRef.current = false;
    }
  };

  /** Opens the Find and Replace panel, seeded with a short selection. */
  const openFind = (tab: "find" | "replace") => {
    if (!onOpenFind) return;
    if (!hasSelection || snapshot?.rectangularSelection) { onOpenFind(tab); return; }
    void executeCommand<ClipboardPayload>({
      id: "editor.selectionText",
      context: { windowId: "main", documentId: document.documentId },
      arguments: null,
    }).then((payload) => onOpenFind(tab, payload.text.length <= 1000 ? payload.text : undefined))
      .catch(() => onOpenFind(tab));
  };

  const selectWordAtCaret = () => {
    if (!snapshot) return;
    void enqueue(async () => {
      const selected = await executeCommand<Selection>({
        id: "editor.selectWordAt",
        context: { windowId: "main", documentId: document.documentId },
        arguments: {
          expectedRevision: editRevisionRef.current ?? snapshot.revision,
          byteOffset: snapshotRef.current?.selections[0]?.activeByte ?? "0",
        },
      });
      await revealRef.current([selected]);
    }).catch((error: unknown) => onStatus(
      error instanceof Error ? error.message : "Could not select word",
    ));
  };

  const hasSelection = snapshot
    ? snapshot.rectangularSelection !== undefined
      || snapshot.selections.some((selection) => selection.anchorByte !== selection.activeByte)
    : false;
  const contextMenuItems: MenuItem[] = [
    { label: "Undo", shortcut: chordLabel("Primary+Z"), disabled: readOnly, onSelect: () => void runHistory("editor.undo") },
    { label: "Redo", shortcut: chordLabel("Primary+Shift+Z"), disabled: readOnly, onSelect: () => void runHistory("editor.redo") },
    { kind: "separator" },
    { label: "Cut", shortcut: chordLabel("Primary+X"), disabled: readOnly || !hasSelection, onSelect: () => void transferSelection(true) },
    { label: "Copy", shortcut: chordLabel("Primary+C"), disabled: !hasSelection, onSelect: () => void transferSelection(false) },
    { label: "Paste", shortcut: chordLabel("Primary+V"), disabled: readOnly, onSelect: () => void pasteFromClipboard() },
    { kind: "separator" },
    { label: "Find…", shortcut: chordLabel("Primary+F"), disabled: !onOpenFind, onSelect: () => openFind("find") },
    { label: "Replace…", shortcut: chordLabel("Primary+H"), disabled: !onOpenFind, onSelect: () => openFind("replace") },
    { kind: "separator" },
    { label: "Select All", shortcut: chordLabel("Primary+A"), onSelect: () => void selectAll() },
    { label: "Select Line", shortcut: chordLabel("Primary+L"), onSelect: () => void runLineOperation("selectLines") },
    { label: "Select Word", shortcut: chordLabel("Primary+D"), onSelect: selectWordAtCaret },
    { kind: "separator" },
    { label: "Duplicate Line", shortcut: chordLabel("Primary+Shift+D"), disabled: readOnly, onSelect: () => void runLineOperation("duplicateLines") },
    { label: "Delete Line", shortcut: chordLabel("Primary+Shift+K"), disabled: readOnly, onSelect: () => void runLineOperation("deleteLines") },
    { label: "Move Line Up", shortcut: chordLabel("Alt+ArrowUp"), disabled: readOnly, onSelect: () => void runLineOperation("moveLinesUp") },
    { label: "Move Line Down", shortcut: chordLabel("Alt+ArrowDown"), disabled: readOnly, onSelect: () => void runLineOperation("moveLinesDown") },
    ...(onToggleHexMode || onCopyPath ? [{ kind: "separator" } as const] : []),
    ...(onToggleHexMode ? [{ label: "Hex Mode", onSelect: onToggleHexMode }] : []),
    ...(onCopyPath ? [{ label: "Copy File Path", onSelect: onCopyPath }] : []),
    ...(onReload ? [{ label: "Reload from Disk", onSelect: onReload }] : []),
  ];

  const selectionSpansLines = () => {
    if (!snapshot) return false;
    const lineOf = (byte: string) => {
      const offset = BigInt(byte);
      return snapshot.lines.findIndex((line) => offset >= BigInt(line.startByte) && offset <= BigInt(line.endByte));
    };
    return snapshot.selections.some((selection) => {
      if (selection.anchorByte === selection.activeByte) return false;
      const anchor = lineOf(selection.anchorByte);
      const active = lineOf(selection.activeByte);
      // A selection reaching outside the loaded lines is long enough to span lines.
      return anchor < 0 || active < 0 || anchor !== active;
    });
  };

  /** Caret, selection, and line keys; true when the key was handled. */
  const handleEditingKey = (event: KeyboardEvent<HTMLTextAreaElement>): boolean => {
    if (event.nativeEvent.isComposing || composingRef.current) return false;
    const modifier = event.metaKey || event.ctrlKey;
    const apple = isApplePlatform();
    const key = event.key.toLowerCase();
    const run = (action: () => Promise<unknown>) => {
      event.preventDefault();
      void action();
      return true;
    };
    if (modifier && !event.altKey && !event.shiftKey && event.key === "/") {
      return run(() => runLineOperation("toggleComment"));
    }
    if (event.key === "F3" && !modifier && !event.altKey) return run(() => navigate(event.shiftKey ? "findPrevious" : "findNext"));
    if (modifier && event.shiftKey && !event.altKey && (event.key === "\\" || event.key === "|")) return run(() => navigate("matchBrace"));
    if (modifier && !event.shiftKey && !event.altKey && (event.key === "[" || event.key === "]")) {
      return run(() => navigate(event.key === "[" ? "navigateBack" : "navigateForward"));
    }
    if (event.key === "F5" && event.altKey && !modifier) return run(() => navigate(event.shiftKey ? "previousChange" : "nextChange"));
    // Tab indents when a selection covers more than one line; Shift Tab always outdents.
    if (event.key === "Tab" && !modifier && !event.altKey) {
      if (event.shiftKey) return run(() => runLineOperation("outdent"));
      if (selectionSpansLines()) return run(() => runLineOperation("indent"));
    }
    if (modifier && !event.altKey) {
      if (!event.shiftKey && key === "a") return run(selectAll);
      if (!event.shiftKey && key === "l") return run(() => runLineOperation("selectLines"));
      if (event.shiftKey && key === "k") return run(() => runLineOperation("deleteLines"));
      if (event.shiftKey && key === "d") return run(() => runLineOperation("duplicateLines"));
      if (!event.shiftKey && event.key === "Enter") return run(() => runLineOperation("insertLineBelow"));
    }
    // Command+Delete and Command+Forward Delete are macOS text conventions;
    // elsewhere Control+Backspace means "delete word" and is left alone.
    if (apple && event.metaKey && !event.altKey && !event.shiftKey) {
      if (event.key === "Backspace") return run(() => runLineOperation("deleteToLineStart"));
      if (event.key === "Delete") return run(() => runLineOperation("deleteToLineEnd"));
    }
    if (event.altKey && !modifier && !event.shiftKey && (event.key === "ArrowUp" || event.key === "ArrowDown")) {
      return run(() => runLineOperation(event.key === "ArrowUp" ? "moveLinesUp" : "moveLinesDown"));
    }
    if (!event.altKey && (event.key === "Home" || event.key === "End")) {
      const start = event.key === "Home";
      const direction: HorizontalDirection = modifier
        ? start ? "documentStart" : "documentEnd"
        : start ? "lineStart" : "lineEnd";
      return run(() => moveHorizontal(direction, event.shiftKey));
    }
    // macOS: Command+arrows go to the line or document edges.
    if (apple && event.metaKey && !event.altKey && !event.ctrlKey) {
      const direction: HorizontalDirection | null = event.key === "ArrowLeft" ? "lineStart"
        : event.key === "ArrowRight" ? "lineEnd"
          : event.key === "ArrowUp" ? "documentStart"
            : event.key === "ArrowDown" ? "documentEnd" : null;
      if (direction) return run(() => moveHorizontal(direction, event.shiftKey));
    }
    if (event.key === "Delete" && !modifier && !event.altKey) return run(deleteForward);
    return false;
  };

  const onKeyDown = (event: KeyboardEvent<HTMLTextAreaElement>) => {
    const composing = composingRef.current || event.nativeEvent.isComposing;
    if (completion && !composing) {
      const count = completion.list.items.length;
      const move = (index: number) => {
        event.preventDefault();
        setCompletion({ ...completion, index: (index + count) % count });
      };
      const plain = !event.metaKey && !event.ctrlKey && !event.altKey;
      if (plain && event.key === "ArrowDown") return move(completion.index + 1);
      if (plain && event.key === "ArrowUp") return move(completion.index - 1);
      if (plain && event.key === "PageDown") return move(Math.min(completion.index + 8, count - 1));
      if (plain && event.key === "PageUp") return move(Math.max(completion.index - 8, 0));
      if (plain && !event.shiftKey && (event.key === "Tab" || (event.key === "Enter" && suggest.acceptOnEnter))) {
        event.preventDefault();
        void acceptCompletion(completion.index);
        return;
      }
      if (event.key === "Escape") {
        event.preventDefault();
        closeCompletion();
        return;
      }
      if (["ArrowLeft", "ArrowRight", "Home", "End", "Enter", "Tab"].includes(event.key) || !plain) closeCompletion();
    }
    // Ctrl+Space everywhere, and Option+Esc on macOS where Ctrl+Space switches input sources.
    if (!composing && ((event.ctrlKey && !event.metaKey && !event.altKey && (event.key === " " || event.code === "Space"))
      || (isApplePlatform() && event.altKey && !event.metaKey && !event.ctrlKey && event.key === "Escape"))) {
      event.preventDefault();
      requestCompletion("shortcut");
      return;
    }
    if (handleEditingKey(event)) return;
    const modifier = event.metaKey || event.ctrlKey;
    if (modifier && !event.altKey && (event.key.toLowerCase() === "f" || event.key.toLowerCase() === "h")) {
      event.preventDefault();
      openFind(event.key.toLowerCase() === "f" ? "find" : "replace");
      return;
    }
    if (modifier && event.key.toLowerCase() === "g") {
      event.preventDefault();
      setGoToOpen(true);
      return;
    }
    if (modifier && event.key.toLowerCase() === "d") {
      event.preventDefault();
      selectWordAtCaret();
      return;
    }
    if (modifier && event.key.toLowerCase() === "z") {
      event.preventDefault();
      void runHistory(event.shiftKey ? "editor.redo" : "editor.undo");
      return;
    }
    // Ctrl Y is Redo on Windows and Linux; macOS uses Command Shift Z only.
    if (event.ctrlKey && !event.metaKey && !event.shiftKey && !event.altKey && event.key.toLowerCase() === "y"
      && !isApplePlatform()) {
      event.preventDefault();
      void runHistory("editor.redo");
      return;
    }
    if (modifier && event.key === "F2") {
      event.preventDefault();
      void toggleBookmark();
      return;
    }
    if (event.key === "F2") {
      event.preventDefault();
      void moveToBookmark(event.shiftKey ? "previous" : "next");
      return;
    }
    if (event.key === "Escape" && dragSelectionRef.current?.move) {
      event.preventDefault();
      dragSelectionRef.current = null;
      setDropTargetByte(null);
      setTextDragCursor(null);
      onStatus("Text move canceled");
      return;
    }
    if (
      event.key === "Escape"
      && snapshot
      && (snapshot.selections.length > 1 || snapshot.rectangularSelection)
    ) {
      event.preventDefault();
      const primary = snapshot.selections[0];
      if (primary) void commitSelections([primary]);
      return;
    }
    if (
      composingRef.current
      || event.nativeEvent.isComposing
      || event.nativeEvent.keyCode === 229
      || modifier
      || event.altKey
    ) return;
    if (event.key === "Insert") {
      event.preventDefault();
      setOverwrite((enabled) => {
        onStatus(enabled ? "Insert mode" : "Overwrite mode");
        return !enabled;
      });
    } else if (event.key === "Enter") {
      event.preventDefault();
      // The core picks the line ending and the indentation.
      void runIndentingKey("editor.newline");
    } else if (event.key === "Tab") {
      event.preventDefault();
      void runIndentingKey("editor.tab");
    } else if (event.key === "Backspace") {
      event.preventDefault();
      if (refuseEdit()) return;
      void queueEdit("editor.deleteBackward", {}).catch((error: unknown) => onStatus(
        error instanceof Error ? error.message : "Could not delete"));
      if (completion) scheduleCompletion("refresh");
    } else if (event.key === "ArrowLeft" || event.key === "ArrowRight") {
      event.preventDefault();
      void moveHorizontal(event.key === "ArrowLeft" ? "left" : "right", event.shiftKey);
    } else if (event.key === "ArrowUp" || event.key === "ArrowDown") {
      event.preventDefault();
      void moveVertical(event.key === "ArrowUp" ? "up" : "down", event.shiftKey);
    } else if (event.key === "PageDown") {
      event.preventDefault();
      scrollPage("next");
    } else if (event.key === "PageUp") {
      event.preventDefault();
      scrollPage("previous");
    } else if (event.key.length === 1) {
      event.preventDefault();
      void insertText(event.key, true);
      if (/^[\p{L}\p{N}_$]$/u.test(event.key)) {
        if (completion) scheduleCompletion("refresh");
        else if (suggest.auto && document.capabilities?.completion === "auto") scheduleCompletion("typing");
      } else {
        closeCompletion();
      }
    }
  };

  const onPaste = (event: ClipboardEvent<HTMLTextAreaElement>) => {
    event.preventDefault();
    void insertText(event.clipboardData.getData("text/plain"));
  };

  const onCompositionEnd = (event: CompositionEvent<HTMLTextAreaElement>) => {
    composingRef.current = false;
    suppressedCompositionRef.current = event.data || null;
    setCompositionText("");
    event.currentTarget.value = "";
    if (event.data) void insertText(event.data);
  };

  const onInput = (event: FormEvent<HTMLTextAreaElement>) => {
    if (composingRef.current) return;
    const input = event.currentTarget;
    if (suppressedCompositionRef.current === input.value) {
      suppressedCompositionRef.current = null;
      input.value = "";
      return;
    }
    suppressedCompositionRef.current = null;
    const text = input.value;
    input.value = "";
    if (text) void insertText(text);
  };

  const onScroll = (event: UIEvent<HTMLDivElement>) => {
    const top = event.currentTarget.scrollTop;
    setScrollTop(top);
    const previous = lastScrollTopRef.current;
    lastScrollTopRef.current = top;
    if (restoredScrollTopRef.current === top) {
      restoredScrollTopRef.current = null;
      return;
    }
    if (top !== previous) maybeSlide(top > previous ? "next" : "previous");
  };

  // The caret is worked out below, once a viewport exists; this reports it
  // after each render in which it changed.
  const caretRef = useRef<CaretPosition | null>(null);
  const reportedCaretRef = useRef<string | null>(null);
  caretRef.current = null;
  useEffect(() => {
    if (!onCaret) return;
    const key = JSON.stringify(caretRef.current);
    if (key === reportedCaretRef.current) return;
    reportedCaretRef.current = key;
    onCaret(caretRef.current);
  });

  if (!snapshot) {
    return <div className="editor-loading" role="status">Loading bounded viewport…</div>;
  }

  const syntax = snapshot.syntax ?? {
    languageId: "plaintext",
    parsedBytes: 0,
    highlights: [],
    folds: [],
    symbols: [],
    bracketPairs: [],
    truncated: false,
    timedOut: false,
  };
  const currentMap = documentMap?.documentId === document.documentId
    && documentMap.revision === snapshot.revision
    ? documentMap : null;
  const mapSamples: DocumentMapSnapshot["samples"] = currentMap?.samples
    ?? snapshot.lines.map((line) => ({ byteOffset: line.startByte, line: line.line, text: line.text }));
  const mapTotalLines = currentMap?.totalLines
    ?? (!snapshot.next && snapshot.lines[0]?.startByte === "0"
      ? Number(snapshot.lines.at(-1)?.line ?? "1") : null);
  const activeFolds = syntax.folds.filter((fold) => collapsedFolds.includes(fold.startByte));
  const displayedLines = snapshot.lines
    .map((line, lineIndex) => ({ line, lineIndex }))
    .filter(({ line }) => !(frozenLine && line.startByte === "0") && !activeFolds.some((fold) => {
      const lineNumber = BigInt(line.line);
      return lineNumber > BigInt(fold.startLine) && lineNumber <= BigInt(fold.endLine);
    }));
  displayedLinesRef.current = displayedLines;
  const visibleCount = Math.ceil(viewportHeight / rowHeight);
  const firstVisible = wordWrap
    ? 0
    : Math.max(0, Math.floor(scrollTop / rowHeight) - OVERSCAN_LINES);
  const lastVisible = wordWrap
    ? displayedLines.length
    : Math.min(displayedLines.length, firstVisible + visibleCount + OVERSCAN_LINES * 2);
  const visibleLines = displayedLines.slice(firstVisible, lastVisible);
  // A document with more lines than fit is scaled to the map's height, so the
  // whole document is always visible and a click lands proportionally.
  const fitMap = mapTotalLines !== null && mapTotalLines * MAP_ROW_HEIGHT > mapHeight;
  const mapPoint = (line: string, byteOffset: string) => mapTotalLines === null
    // The measured height can be fractional, which BigInt refuses; a pixel position needs no such precision.
    ? Number(byteOffset) / (Number(snapshot.documentByteLen) || 1) * mapHeight
    : fitMap
      ? Math.max(0, Number(line) - 1) / mapTotalLines * mapHeight
      : Math.max(0, Number(line) - 1) * MAP_ROW_HEIGHT;
  const firstOnScreen = displayedLines[Math.min(displayedLines.length - 1, Math.floor(scrollTop / rowHeight))]?.line.line;
  const lastOnScreen = displayedLines[Math.min(displayedLines.length - 1,
    Math.floor((scrollTop + viewportHeight) / rowHeight))]?.line.line;
  const markerStart = mapPoint(firstOnScreen ?? snapshot.lines[0]?.line ?? "1",
    displayedLines[Math.min(displayedLines.length - 1, Math.floor(scrollTop / rowHeight))]?.line.startByte
      ?? snapshot.lines[0]?.startByte ?? "0");
  const markerEnd = mapPoint(lastOnScreen ?? snapshot.lines.at(-1)?.line ?? "1",
    displayedLines[Math.min(displayedLines.length - 1, Math.floor((scrollTop + viewportHeight) / rowHeight))]?.line.endByte
      ?? snapshot.lines.at(-1)?.endByte ?? "0");
  const visibleRows = viewportHeight / rowHeight;
  const markerHeight = mapTotalLines === null
    ? Math.max(8, markerEnd - markerStart)
    : Math.max(8, fitMap ? visibleRows / mapTotalLines * mapHeight : visibleRows * MAP_ROW_HEIGHT);
  const mapContentHeight = mapTotalLines !== null && !fitMap
    ? Math.max(mapHeight, mapTotalLines * MAP_ROW_HEIGHT + markerHeight)
    : mapHeight;
  // Keep about one sample per row; rows that would overlap are left out.
  const mapStep = mapTotalLines !== null && !fitMap ? 1
    : Math.max(1, Math.ceil(mapSamples.length * MAP_ROW_HEIGHT / Math.max(1, mapHeight)));
  let insideCodeBlock = false;
  const previewSamples = mapSamples.map((sample, index) => {
    const text = sample.text;
    let tone = "";
    if (syntax.languageId === "markdown") {
      if (/^\s*(```|~~~)/.test(text)) {
        tone = "code";
        insideCodeBlock = !insideCodeBlock;
      } else if (insideCodeBlock) tone = "code";
      else if (/^\s*#{1,6}\s/.test(text)) tone = "heading";
      else if (/^\s*>/.test(text)) tone = "quote";
      else if (/^\s*([-*+]\s|\d+\.\s)/.test(text)) tone = "bullet";
    } else if (/^\s*(#|\/\/)/.test(text)) tone = "comment";
    return { ...sample, tone, index };
  }).filter(({ index }) => index % mapStep === 0);
  const navigateMap = (position: number) => {
    const clamped = Math.max(0, Math.min(mapContentHeight, position));
    if (mapSamples.length === 0) return;
    const selected = mapSamples.reduce((nearest, sample) => {
      const samplePosition = mapPoint(sample.line, sample.byteOffset);
      return Math.abs(samplePosition - clamped) < Math.abs(mapPoint(nearest.line, nearest.byteOffset) - clamped)
        ? sample : nearest;
    });
    // With line numbers, the click names a line exactly; otherwise the nearest sample.
    const targetLine = mapTotalLines === null ? null : Math.min(mapTotalLines, Math.max(1,
      Math.floor(fitMap ? clamped / mapHeight * mapTotalLines : clamped / MAP_ROW_HEIGHT) + 1));
    if (mapTotalLines !== null && !snapshot.next && snapshot.lines[0]?.startByte === "0") {
      const index = displayedLines.findIndex(({ line }) => Number(line.line) >= (targetLine ?? Number(selected.line)));
      const surface = surfaceRef.current;
      if (index >= 0 && surface) {
        const nextTop = Math.max(0, index * rowHeight - viewportHeight / 2);
        surface.scrollTop = nextTop;
        setScrollTop(surface.scrollTop);
        inputRef.current?.focus({ preventScroll: true });
        return;
      }
    }
    const generation = ++mapNavigationGenerationRef.current;
    const reveal = targetLine === null
      ? getViewportAt({ documentId: document.documentId, byteOffset: selected.byteOffset, maxBytes: VIEWPORT_BYTES })
      : getViewportLine({ documentId: document.documentId, line: String(targetLine), maxBytes: VIEWPORT_BYTES });
    void reveal
      .then((revealed) => {
        if (generation !== mapNavigationGenerationRef.current) return;
        const first = revealed.lines[0];
        setCurrentCursor({ byteOffset: first?.startByte ?? selected.byteOffset, line: first?.line ?? "1",
          lineContinuation: first?.continuation ?? false });
        setSnapshot(revealed);
        setScrollTop(0);
        if (surfaceRef.current) surfaceRef.current.scrollTop = 0;
        inputRef.current?.focus({ preventScroll: true });
      }).catch((error: unknown) => onStatus(error instanceof Error ? error.message : "Could not navigate document map"));
  };
  const lineChangesAvailable = snapshot.lineChanges?.available ?? true;
  const lineChangesApproximate = snapshot.lineChanges?.approximate ?? false;
  const primarySelection = snapshot.selections[0] ?? { anchorByte: "0", activeByte: "0" };
  const activeByte = BigInt(primarySelection.activeByte);
  const matchedBracketOffsets = syntax.bracketPairs.flatMap((pair) => {
    const open = BigInt(pair.openByte);
    const close = BigInt(pair.closeByte);
    return activeByte === open
      || activeByte === open + 1n
      || activeByte === close
      || activeByte === close + 1n
      ? [open, close]
      : [];
  });
  const slidPastFrozenLine = frozenLine !== null && snapshot.lines[0]?.startByte !== "0";
  const caretLine = [...(slidPastFrozenLine ? [frozenLine] : []), ...snapshot.lines].find((line) => {
    const start = BigInt(line.startByte);
    const textEnd = start + BigInt(
      line.sourceByteWidths.reduce((total, width) => total + width, 0),
    );
    return activeByte >= start && activeByte <= textEnd;
  });
  const caretFold = caretLine
    ? syntax.folds.find((fold) => fold.startLine === caretLine.line)
    : undefined;
  const caretUtf16 = caretLine
    ? utf16IndexForByte(caretLine.text, caretLine.sourceByteWidths, Number(activeByte - BigInt(caretLine.startByte)))
    : 0;
  const caretColumn = caretLine ? Array.from(caretLine.text.slice(0, caretUtf16)).length + 1 : 1;
  const caretCodePoint = caretLine ? caretLine.text.codePointAt(caretUtf16) : undefined;
  const selectionBytes = snapshot.selections.reduce((total, selection) => {
    const anchor = BigInt(selection.anchorByte);
    const active = BigInt(selection.activeByte);
    return total + (anchor > active ? anchor - active : active - anchor);
  }, 0n);
  caretRef.current = caretLine ? {
    line: caretLine.line, column: caretColumn, carets: snapshot.selections.length,
    selectedBytes: selectionBytes.toString(),
    codePoint: caretCodePoint,
    selection: snapshot.selections[0] && !snapshot.rectangularSelection ? {
      startByte: (BigInt(snapshot.selections[0].anchorByte) < BigInt(snapshot.selections[0].activeByte)
        ? snapshot.selections[0].anchorByte : snapshot.selections[0].activeByte),
      endByte: (BigInt(snapshot.selections[0].anchorByte) > BigInt(snapshot.selections[0].activeByte)
        ? snapshot.selections[0].anchorByte : snapshot.selections[0].activeByte),
    } : undefined,
  } : null;

  const accessibilityStatus = compositionText
    ? `Composing ${compositionText}`
    : `Line ${caretLine?.line ?? "unknown"}, column ${caretColumn}${
      snapshot.rectangularSelection
        ? `, rectangular selection across ${(
            BigInt(snapshot.rectangularSelection.anchorLine)
            - BigInt(snapshot.rectangularSelection.activeLine)
          < 0n
            ? BigInt(snapshot.rectangularSelection.activeLine)
              - BigInt(snapshot.rectangularSelection.anchorLine)
            : BigInt(snapshot.rectangularSelection.anchorLine)
              - BigInt(snapshot.rectangularSelection.activeLine)) + 1n} lines`
        : selectionBytes > 0 ? `, ${selectionBytes.toString()} bytes selected` : ""
    }${showLineChanges && lineChangesAvailable && caretLine?.change
      ? `, ${LINE_CHANGE_LABELS[caretLine.change].toLowerCase()}` : ""}`;

  const pointerOffset = (
    event: ReactPointerEvent<HTMLDivElement>,
    line: ViewportSnapshot["lines"][number],
  ): string => {
    const code = event.currentTarget.querySelector("code");
    if (!code) return line.startByte;
    // A wrapped line spans several rows, so the row under the pointer matters too.
    const wrappedIndex = wordWrap
      ? utf16IndexAtPoint(line.text.length, event.clientX, event.clientY, code)
      : null;
    const relative = wrappedIndex === null
      ? byteOffsetForClientX(line.text, line.sourceByteWidths, event.clientX, code)
      : byteOffsetForUtf16(line.text, line.sourceByteWidths, wrappedIndex);
    return (BigInt(line.startByte) + BigInt(relative)).toString();
  };

  /** One line of text with its gutter. The frozen first line can come from an earlier window. */
  const renderLine = (line: ViewportSnapshot["lines"][number], lineIndex: number, frozen = false) => {
    const lineView = frozen ? frozenView ?? snapshot : snapshot;
    const lineStartByte = BigInt(line.startByte);
    const textEndByte = lineStartByte + BigInt(
      line.sourceByteWidths.reduce((total, width) => total + width, 0),
    );
    const lineEndByte = BigInt(line.endByte);
    const lineProblems = problems.filter((problem) => {
      const start = BigInt(problem.startByte);
      const end = BigInt(problem.endByte);
      return end > start
        ? start < textEndByte && end > lineStartByte
        : start >= lineStartByte && start <= textEndByte;
    });
    const lineSeverity = worstSeverity(lineProblems);
    const diagnosticRanges = lineProblems.flatMap((problem) => {
      const start = BigInt(problem.startByte);
      const end = BigInt(problem.endByte);
      const clippedStart = start > lineStartByte ? start : lineStartByte;
      const clippedEnd = end < textEndByte ? end : textEndByte;
      if (clippedStart >= clippedEnd) return [];
      return [{
        start: utf16IndexForByte(
          line.text,
          line.sourceByteWidths,
          Number(clippedStart - lineStartByte),
        ),
        end: utf16IndexForByte(
          line.text,
          line.sourceByteWidths,
          Number(clippedEnd - lineStartByte),
        ),
        severity: problem.severity,
      }];
    }).slice(0, MAX_DIAGNOSTICS_PER_LINE);
    const caretIndices = snapshot.selections.flatMap((selection) => {
      const active = BigInt(selection.activeByte);
      if (active < lineStartByte || active > textEndByte) return [];
      return [utf16IndexForByte(
        line.text,
        line.sourceByteWidths,
        Number(active - lineStartByte),
      )];
    });
    const selectionRanges = snapshot.selections.flatMap((selection) => {
      const anchor = BigInt(selection.anchorByte);
      const active = BigInt(selection.activeByte);
      const start = anchor < active ? anchor : active;
      const end = anchor > active ? anchor : active;
      const selectedStart = start > lineStartByte ? start : lineStartByte;
      const selectedEnd = end < textEndByte ? end : textEndByte;
      if (selectedStart >= selectedEnd) return [];
      return [{
        start: utf16IndexForByte(
          line.text,
          line.sourceByteWidths,
          Number(selectedStart - lineStartByte),
        ),
        end: utf16IndexForByte(
          line.text,
          line.sourceByteWidths,
          Number(selectedEnd - lineStartByte),
        ),
      }];
    });
    const rectangle = snapshot.rectangularSelection;
    if (rectangle) {
      const lineNumber = BigInt(line.line);
      const firstLine = BigInt(rectangle.anchorLine) < BigInt(rectangle.activeLine)
        ? BigInt(rectangle.anchorLine)
        : BigInt(rectangle.activeLine);
      const lastLine = BigInt(rectangle.anchorLine) > BigInt(rectangle.activeLine)
        ? BigInt(rectangle.anchorLine)
        : BigInt(rectangle.activeLine);
      if (lineNumber >= firstLine && lineNumber <= lastLine) {
        const startColumn = BigInt(rectangle.anchorColumn) < BigInt(rectangle.activeColumn)
          ? BigInt(rectangle.anchorColumn)
          : BigInt(rectangle.activeColumn);
        const endColumn = BigInt(rectangle.anchorColumn) > BigInt(rectangle.activeColumn)
          ? BigInt(rectangle.anchorColumn)
          : BigInt(rectangle.activeColumn);
        const start = utf16IndexForScalarColumn(line.text, startColumn);
        const end = utf16IndexForScalarColumn(line.text, endColumn);
        if (start < end) selectionRanges.push({ start, end });
        // A zero-width column shows a caret on every row it spans.
        else if (!caretIndices.includes(start)) caretIndices.push(start);
      }
    }
    const syntaxRanges = (lineView.syntax?.highlights ?? []).flatMap((highlight) => {
      const startByte = BigInt(highlight.startByte);
      const endByte = BigInt(highlight.endByte);
      const clippedStart = startByte > lineStartByte ? startByte : lineStartByte;
      const clippedEnd = endByte < textEndByte ? endByte : textEndByte;
      if (clippedStart >= clippedEnd) return [];
      return [{
        start: utf16IndexForByte(
          line.text,
          line.sourceByteWidths,
          Number(clippedStart - lineStartByte),
        ),
        end: utf16IndexForByte(
          line.text,
          line.sourceByteWidths,
          Number(clippedEnd - lineStartByte),
        ),
        token: highlight.token,
      }];
    });
    const bracketRanges = matchedBracketOffsets.flatMap((offset) => {
      if (offset < lineStartByte || offset >= textEndByte) return [];
      const relative = Number(offset - lineStartByte);
      return [{
        start: utf16IndexForByte(line.text, line.sourceByteWidths, relative),
        end: utf16IndexForByte(line.text, line.sourceByteWidths, relative + 1),
      }];
    });
    const fold = syntax.folds.find((candidate) => candidate.startLine === line.line);
    const foldCollapsed = fold ? collapsedFolds.includes(fold.startByte) : false;
    const selectsLineEnding = lineEndByte > textEndByte
      && snapshot.selections.some((selection) => {
        const anchor = BigInt(selection.anchorByte);
        const active = BigInt(selection.activeByte);
        const start = anchor < active ? anchor : active;
        const end = anchor > active ? anchor : active;
        return start < lineEndByte && end > textEndByte;
      });
    const hasBookmark = lineView.bookmarks.some((bookmark) => {
      const offset = BigInt(bookmark);
      // The byte after a line ending starts the next line, so only a
      // line without an ending (the last) owns its end offset.
      return offset >= lineStartByte
        && (offset < lineEndByte || (lineEndByte === textEndByte && offset <= textEndByte));
    });
    return (
      <div
        className={`editor-line${caretIndices.length > 0 ? " current" : ""}`}
        data-line-start={line.startByte}
        style={wordWrap ? undefined : { height: rowHeight }}
        key={`${line.startByte}-${lineIndex}`}
        onPointerDown={(event) => {
          if (event.button !== 0) return;
          event.preventDefault();
          const offset = pointerOffset(event, line);
          inputRef.current?.focus({ preventScroll: true });
          if (event.detail === 2 && !event.altKey && !event.shiftKey) {
            dragSelectionRef.current = null;
            void enqueue(async () => {
              const selected = await executeCommand<Selection>({
                id: "editor.selectWordAt",
                context: { windowId: "main", documentId: document.documentId },
                arguments: {
                  expectedRevision: editRevisionRef.current ?? snapshot.revision, byteOffset: currentByte(offset, snapshot),
                },
              });
              setSnapshot((current) => current
                ? { ...current, selections: [selected], rectangularSelection: undefined }
                : current);
            }).catch((error: unknown) => onStatus(
              error instanceof Error ? error.message : "Could not select word",
            ));
            return;
          }
          if (event.detail >= 3 && !event.altKey && !event.shiftKey) {
            dragSelectionRef.current = null;
            void commitSelections([{ anchorByte: line.startByte, activeByte: line.endByte }])
              .catch((error: unknown) => onStatus(
                error instanceof Error ? error.message : "Could not select line",
              ));
            return;
          }
          const code = event.currentTarget.querySelector("code");
          const primaryStart = BigInt(primarySelection.anchorByte) < BigInt(primarySelection.activeByte)
            ? BigInt(primarySelection.anchorByte) : BigInt(primarySelection.activeByte);
          const primaryEnd = BigInt(primarySelection.anchorByte) > BigInt(primarySelection.activeByte)
            ? BigInt(primarySelection.anchorByte) : BigInt(primarySelection.activeByte);
          const rectangular = (event.altKey && event.shiftKey)
            || (columnMode && !event.altKey && !event.shiftKey);
          if (!event.altKey && !event.shiftKey && !columnMode && !snapshot.rectangularSelection
            && snapshot.selections.length === 1 && primaryStart < primaryEnd
            && BigInt(offset) >= primaryStart && BigInt(offset) < primaryEnd
            && event.target instanceof Node && code?.contains(event.target)) {
            dragSelectionRef.current = {
              pointerId: event.pointerId,
              selections: snapshot.selections,
              targetIndex: 0,
              fromFrozenLine: frozen,
              move: {
                startByte: primaryStart.toString(), endByte: primaryEnd.toString(),
                pressByte: offset, pressX: event.clientX, pressY: event.clientY,
                destinationByte: offset, started: false, validDrop: false,
              },
            };
            setTextDragCursor(copyModifierHeld(event) ? "copy" : "move");
            return;
          }
          const relativeByte = Number(BigInt(offset) - BigInt(line.startByte));
          const column = rectangular && code
            ? scalarColumnForClientX(line.text, event.clientX, code)
            : scalarColumnForByte(
                line.text,
                line.sourceByteWidths,
                relativeByte,
              );
          const rectangularSelection = rectangular
            ? {
                anchorByte: offset,
                activeByte: offset,
                anchorLine: line.line,
                activeLine: line.line,
                anchorColumn: column,
                activeColumn: column,
              }
            : undefined;
          const selection: Selection = {
            anchorByte: event.shiftKey && !event.altKey
              ? primarySelection.anchorByte
              : offset,
            activeByte: offset,
          };
          const selections = event.altKey && !event.shiftKey
            ? [...snapshot.selections, selection]
            : [selection];
          const targetIndex = selections.length - 1;
          dragSelectionRef.current = {
            pointerId: event.pointerId,
            selections,
            targetIndex,
            fromFrozenLine: frozen,
            rectangularSelection,
          };
          setTextDragCursor("select");
          setSnapshot((current) => current
            ? { ...current, selections, rectangularSelection }
            : current);
        }}
        onPointerMove={(event) => {
          const drag = dragSelectionRef.current;
          if (!drag || drag.pointerId !== event.pointerId || (event.buttons & 1) === 0) {
            return;
          }
          // Dragging up from the scrolled lines, the pointer passes over the
          // frozen line on its way to scrolling; it means line 1 only at the top.
          if (frozen && !drag.fromFrozenLine
            && ((surfaceRef.current?.scrollTop ?? 0) > 0 || slidPastFrozenLine)) return;
          event.preventDefault();
          if (drag.move) {
            const move = drag.move;
            if (!move.started && Math.hypot(
              event.clientX - move.pressX,
              event.clientY - move.pressY,
            ) < 4) return;
            move.started = true;
            move.validDrop = true;
            setTextDragCursor(copyModifierHeld(event) ? "copy" : "move");
            move.destinationByte = pointerOffset(event, line);
            setDropTargetByte(move.destinationByte);
            return;
          }
          const target = drag.selections[drag.targetIndex];
          if (!target) return;
          const activeByte = pointerOffset(event, line);
          const selection: Selection = drag.rectangularSelection
            ? { anchorByte: activeByte, activeByte }
            : { anchorByte: target.anchorByte, activeByte };
          drag.selections[drag.targetIndex] = selection;
          if (drag.rectangularSelection) {
            const relativeByte = Number(
              BigInt(selection.activeByte) - BigInt(line.startByte),
            );
            const code = event.currentTarget.querySelector("code");
            drag.rectangularSelection = {
              ...drag.rectangularSelection,
              activeByte: selection.activeByte,
              activeLine: line.line,
              activeColumn: code
                ? scalarColumnForClientX(line.text, event.clientX, code)
                : scalarColumnForByte(
                    line.text,
                    line.sourceByteWidths,
                    relativeByte,
                  ),
            };
          }
          setSnapshot((current) => current
            ? {
                ...current,
                selections: [...drag.selections],
                rectangularSelection: drag.rectangularSelection,
              }
            : current);
        }}
      >
        <span className={`line-number${hasBookmark ? " bookmarked" : ""}`} aria-hidden="true">
          {fold ? <button
            type="button"
            className="fold-toggle"
            title={foldCollapsed ? "Expand region" : "Collapse region"}
            onPointerDown={(event) => event.stopPropagation()}
            onClick={(event) => {
              event.stopPropagation();
              setCollapsedFolds((current) => foldCollapsed
                ? current.filter((start) => start !== fold.startByte)
                : [...current, fold.startByte]);
            }}
          >{foldCollapsed ? "▸" : "▾"}</button> : null}
          {lineSeverity ? <i className={`problem-dot ${lineSeverity}`} aria-hidden="true"
            title={lineProblems.slice(0, 10).map((problem) => `${SEVERITY_LABELS[problem.severity]}: ${problem.message}`).join("\n")
              + (lineProblems.length > 10 ? `\n… ${lineProblems.length - 10} more` : "")} /> : null}
          <span className="line-number-text">{line.continuation ? "·" : line.line}</span>
          {showLineChanges && lineChangesAvailable && line.change
            ? <i className={`line-change ${line.change}`} data-line-change={line.change}
                title={LINE_CHANGE_LABELS[line.change]} />
            : null}
        </span>
        <code>
          {renderLineText(
            line.text,
            selectionRanges,
            caretIndices,
            syntaxRanges,
            bracketRanges,
            dropTargetByte !== null
              && BigInt(dropTargetByte) >= lineStartByte
              && BigInt(dropTargetByte) <= textEndByte
              ? utf16IndexForByte(
                  line.text,
                  line.sourceByteWidths,
                  Number(BigInt(dropTargetByte) - lineStartByte),
                )
              : undefined,
            highlightMatches ? lineHighlights(line.text, line.sourceByteWidths, lineStartByte, textEndByte, rangeMatches) : [],
            diagnosticRanges,
            showWhitespace,
          )}
          {foldCollapsed ? <span className="fold-placeholder"> … </span> : null}
          {selectsLineEnding ? <span className="selection line-ending"> </span> : null}
          {showLineEndings && line.ending
            ? <span className="line-ending-mark" data-ending={LINE_ENDING_LABELS[line.ending]} /> : null}
        </code>
      </div>
    );
  };

  return (
    <div className={`editor-stage${readOnly ? " read-only" : ""}`}>
      {contextMenu ? <ContextMenu x={contextMenu.x} y={contextMenu.y} label="Editor" items={contextMenuItems}
        onClose={() => {
          setContextMenu(null);
          inputRef.current?.focus({ preventScroll: true });
        }} /> : null}
      <p className="screen-reader-only" id={instructionsId}>
        Text editor. Use arrow keys to move, Shift plus arrows to select, and Page Up or Page Down
        to move between bounded viewports. Double-click, or press Control or Command plus D, to
        select a word. Drag selected text to move it; hold Option on macOS or Control elsewhere
        while dropping to copy it. Hold Alt plus Shift while dragging for a rectangular selection.
      </p>
      <div className="screen-reader-only" role="status" aria-live="polite" aria-atomic="true">
        {accessibilityStatus}
      </div>
      {numberBarOpen ? <div className="findbar gotobar" role="group" aria-label="Insert number sequence"
        onKeyDown={(event) => {
          if (event.key === "Enter") { event.preventDefault(); void insertNumbers(); }
          if (event.key === "Escape") { setNumberBarOpen(false); inputRef.current?.focus({ preventScroll: true }); }
        }}>
        <label>Start <input autoFocus aria-label="First number" inputMode="numeric" size={6} value={numberStart}
          onChange={(event) => setNumberStart(event.currentTarget.value)} /></label>
        <label>Step <input aria-label="Step" inputMode="numeric" size={4} value={numberStep}
          onChange={(event) => setNumberStep(event.currentTarget.value)} /></label>
        <select aria-label="Padding" value={numberPadding} onChange={(event) => setNumberPadding(event.currentTarget.value as NumberPadding)}>
          <option value="none">No padding</option>
          <option value="zeros">Leading zeros</option>
          <option value="spaces">Align right</option>
        </select>
        <button type="button" onClick={() => void insertNumbers()}>Insert</button>
        <IconButton icon="close" label="Close insert numbers" shortcut="Escape" onClick={() => setNumberBarOpen(false)} />
      </div> : null}
      {goToOpen ? <div className="findbar gotobar" role="search" aria-label="Go to line">
        <input autoFocus aria-label="Line number" placeholder="Line or line:column" value={goToLine}
          onChange={(event) => setGoToLine(event.currentTarget.value)}
          onKeyDown={(event) => {
            if (event.key === "Enter") { event.preventDefault(); runGoToLine(); }
            if (event.key === "Escape") { setGoToOpen(false); inputRef.current?.focus({ preventScroll: true }); }
          }} />
        <button type="button" onClick={runGoToLine}>Go</button>
        <IconButton icon="close" label="Close go to line" shortcut="Escape" onClick={() => setGoToOpen(false)} />
      </div> : null}
      <div className="editor-toolbar" role="toolbar" aria-label="Editor tools">
        {structureMode && onChooseStructureMode ? <StructureModeSwitch mode={structureMode} kind={structureKind} onChoose={onChooseStructureMode} /> : null}
        {markdownPreview ? <div className="markdown-mode-switch" role="group" aria-label="Markdown mode">
          <IconButton icon="edit" label="Edit" tooltip="Edit Markdown source" pressed={!isMarkdownView} onClick={() => setMarkdownMode("edit")} />
          <IconButton icon="preview" label="View" tooltip="Preview formatted Markdown" pressed={isMarkdownView} onClick={() => setMarkdownMode("view")} />
        </div> : null}
        {!isMarkdownView ? <>
        <IconButton icon="find" label="Find" tooltip="Find and replace" shortcut="Ctrl/⌘ F" disabled={!onOpenFind} onClick={() => openFind("find")} />
        <IconButton icon="highlight" label="Highlight matches" pressed={highlightMatches} disabled={!findQuery}
          onClick={() => setHighlightMatches((enabled) => !enabled)} />
        <IconButton icon="goTo" label="Go to line" shortcut="Ctrl/⌘ G" pressed={goToOpen} onClick={() => setGoToOpen((shown) => !shown)} />
        <IconButton icon="bookmark" label="Toggle bookmark" shortcut="Ctrl/⌘ F2" onClick={() => void toggleBookmark()} />
        <IconButton icon="bookmarkPrevious" label="Previous bookmark" shortcut="Shift F2" onClick={() => void moveToBookmark("previous")} />
        <IconButton icon="bookmarkNext" label="Next bookmark" shortcut="F2" onClick={() => void moveToBookmark("next")} />
        <IconButton icon="bookmarkClear" label="Clear bookmarks" onClick={() => void clearBookmarks()} />
        <select
          aria-label="Transform selections"
          defaultValue=""
          onChange={(event) => {
            const action = event.currentTarget.value as EditorActionName | "";
            event.currentTarget.value = "";
            if (action) runEditorAction(action);
          }}
        >
          <option value="" disabled>Format</option>
          <optgroup label="Case">
            <option value="uppercase">Upper case</option>
            <option value="lowercase">Lower case</option>
            <option value="capitalize">Capitalize words</option>
            <option value="invertCase">Invert case</option>
          </optgroup>
          <optgroup label="Lines">
            <option value="indent">Indent</option>
            <option value="outdent">Outdent</option>
            <option value="toggleComment">Toggle comment</option>
            <option value="sortAscending">Sort ascending</option>
            <option value="sortDescending">Sort descending</option>
            <option value="sortUnique">Sort and remove duplicates</option>
          </optgroup>
          <optgroup label="Whitespace">
            <option value="trimSelection">Trim selection</option>
            <option value="trimTrailingSpaces">Trim trailing spaces</option>
            <option value="tabsToSpaces">Tabs to spaces</option>
            <option value="spacesToTabs">Leading spaces to tabs</option>
          </optgroup>
          <optgroup label="Other">
            <option value="base64Encode">Encode Base64</option>
            <option value="base64Decode">Decode Base64</option>
            <option value="insertDateTime">Insert date and time</option>
          </optgroup>
        </select>
        <select
          aria-label="Text encoding"
          value={document.fileEncoding ?? snapshot.encoding}
          disabled={document.fileEncoding !== undefined}
          title={document.fileEncoding ? "This file is stored as UTF-16 and is saved as UTF-16" : undefined}
          onChange={(event) => void setEncoding(event.currentTarget.value as TextEncoding)}
        >
          {document.fileEncoding
            ? <option value={document.fileEncoding}>{FILE_ENCODING_LABELS[document.fileEncoding]}</option> : null}
          <option value="utf8">UTF-8</option>
          <option value="windows1252">Windows-1252</option>
        </select>
        <label className="language-picker">
          <span>View As</span>
          <select
            aria-label="View As language"
            value={syntax.languageId}
            onChange={(event) => void setLanguage(event.currentTarget.value)}
          >
            {languages.map((language) => <option value={language.id} key={language.id}>{language.displayName}</option>)}
          </select>
        </label>
        <IconButton icon="wrap" label="Wrap" tooltip="Word wrap" pressed={wordWrap} onClick={toggleWordWrap} />
        {canFreeze && onToggleFreezeFirstLine ? <IconButton icon="freezeRow" label="Freeze first line" pressed={freezeFirstLine}
          tooltip={freezeFirstLine ? "Unfreeze the first line" : "Freeze the first line: it stays in place while you scroll"}
          onClick={onToggleFreezeFirstLine} /> : null}
        <IconButton icon="column" label="Column editing" tooltip="Column editing: drag selects a rectangle (or hold Alt Shift)"
          pressed={columnMode} onClick={() => setColumnMode((enabled) => !enabled)} />
        <IconButton icon="fold" label="Fold" tooltip="Fold region at caret" disabled={!caretFold}
          pressed={caretFold ? collapsedFolds.includes(caretFold.startByte) : false}
          onClick={() => {
            if (!caretFold) return;
            setCollapsedFolds((current) => current.includes(caretFold.startByte)
              ? current.filter((start) => start !== caretFold.startByte)
              : [...current, caretFold.startByte]);
          }} />
        <IconButton icon="lineChanges" pressed={showLineChanges} disabled={!onToggleLineChanges}
          label={showLineChanges ? "Hide line change indicators" : "Show line change indicators"}
          tooltip={showLineChanges ? "Hide Line Change Indicators" : "Show Line Change Indicators"}
          onClick={() => onToggleLineChanges?.()} />
        <IconButton icon="map" label="Toggle document map" pressed={showDocumentMap}
          tooltip={showDocumentMap ? "Hide document map" : "Show document map"}
          onClick={() => setShowDocumentMap((shown) => !shown)} />
        <button className={`editor-mode access-mode${readOnly ? " read-only" : ""}`} type="button" aria-pressed={readOnly}
          disabled={!onToggleReadOnly} onClick={() => onToggleReadOnly?.()}
          aria-label={readOnly ? "Read-only mode: switch to Edit mode" : "Edit mode: switch to Read-Only mode"}
          title={readOnly ? "Read-Only mode — click to allow editing" : "Edit mode — click to make this document read-only"}>
          <Icon name={readOnly ? "lock" : "edit"} size={14} />{readOnly ? "READ ONLY" : "EDIT"}</button>
        <button className="editor-mode" type="button" aria-pressed={overwrite}
          onClick={() => setOverwrite((enabled) => !enabled)}
          title="Toggle insert/overwrite mode (Insert)">{overwrite ? "OVR" : "INS"}</button>
        <span className="selection-count">
          {snapshot.rectangularSelection
            ? "Rectangular selection"
            : `${snapshot.selections.length} caret${snapshot.selections.length === 1 ? "" : "s"}`}
          {syntax.truncated ? " · syntax capped" : ""}
          {showLineChanges && !lineChangesAvailable ? " · line changes unavailable until saved" : ""}
          {showLineChanges && lineChangesAvailable && lineChangesApproximate ? " · line changes approximate" : ""}
        </span>
        </> : <span className="markdown-view-label">Formatted Markdown preview</span>}
      </div>
      <div className="editor-content">
      {isMarkdownView ? previewError
        ? <div className="markdown-preview-message" role="alert">{previewError}</div>
        : currentPreview
          ? <MarkdownPreview documentId={document.documentId} source={currentPreview.text} remoteImages={remoteImages} />
          : <div className="markdown-preview-message" role="status">Rendering Markdown preview…</div>
      : <>
      <div
        ref={surfaceRef}
        className={`editor-surface${wordWrap ? " word-wrap" : ""}${showWhitespace ? " show-whitespace" : ""}${
          showLineNumbers ? "" : " no-line-numbers"}${columnMarker ? " column-marker" : ""}`}
        style={{
          // Tabs are drawn at the document's tab size.
          tabSize: document.indentation?.tabSize ?? 4,
          ...(columnMarker ? { "--marker-column": String(columnMarker) } : {}),
        } as CSSProperties}
        onScroll={onScroll}
        onWheel={(event) => {
          // At the window's top or bottom the surface does not scroll, so no
          // scroll event comes: slide from the wheel itself.
          const surface = event.currentTarget;
          if (event.deltaY < 0 && surface.scrollTop <= 0) maybeSlide("previous");
          else if (event.deltaY > 0 && surface.scrollTop + surface.clientHeight >= surface.scrollHeight - 1) maybeSlide("next");
        }}
        onContextMenu={(event) => {
          event.preventDefault();
          inputRef.current?.focus({ preventScroll: true });
          setContextMenu({ x: event.clientX, y: event.clientY });
        }}
        onPointerDown={(event) => {
          if (event.button !== 0) return;
          const surface = event.currentTarget;
          const bounds = surface.getBoundingClientRect();
          // Leave the scrollbars alone so they can still be dragged.
          const onScrollbar = (surface.offsetWidth > surface.clientWidth && event.clientX >= bounds.left + surface.clientWidth)
            || (surface.offsetHeight > surface.clientHeight && event.clientY >= bounds.top + surface.clientHeight);
          if (onScrollbar) return;
          // Pressing empty space would otherwise move focus away from the
          // editor (lines handle their own presses and never get here).
          event.preventDefault();
          inputRef.current?.focus({ preventScroll: true });
          const onLine = event.target instanceof Element && event.target.closest(".editor-line");
          // Below the last line of the document: the caret goes to its end.
          if (!onLine && !snapshot.next) void moveHorizontal("documentEnd", event.shiftKey);
        }}
        onPointerMove={(event) => {
          const drag = dragSelectionRef.current;
          if (!drag || (event.buttons & 1) === 0) return;
          const surface = event.currentTarget;
          const bounds = surface.getBoundingClientRect();
          const maximum = Math.max(0, surface.scrollHeight - surface.clientHeight);
          if (event.clientY >= bounds.bottom - AUTO_SCROLL_EDGE) {
            if (surface.scrollTop < maximum) {
              surface.scrollTop = Math.min(maximum, surface.scrollTop + rowHeight);
              setScrollTop(surface.scrollTop);
              maybeSlide("next");
            } else {
              void loadDragPage("next");
            }
          } else if (!drag.fromFrozenLine && event.clientY <= bounds.top + frozenHeight() + AUTO_SCROLL_EDGE) {
            if (surface.scrollTop > 0) {
              surface.scrollTop = Math.max(0, surface.scrollTop - rowHeight);
              setScrollTop(surface.scrollTop);
              maybeSlide("previous");
            } else {
              void loadDragPage("previous");
            }
          }
        }}
      >
        {completion ? <CompletionPopup id={completionListId} items={completion.list.items} index={completion.index}
          left={completionAt.left} top={completionAt.top}
          onPick={(index) => { void acceptCompletion(index); }}
          onHover={(index) => setCompletion((current) => current ? { ...current, index } : current)} /> : null}
        <textarea
          ref={inputRef}
          className="editor-input-capture"
          aria-label={`${document.name} editor${viewId ? ` ${viewId}` : ""}`}
          aria-multiline="true"
          aria-describedby={instructionsId}
          aria-controls={completion ? `${linesId} ${completionListId}` : linesId}
          aria-autocomplete="list"
          aria-expanded={completion !== null}
          aria-activedescendant={completion ? completionOptionId(completionListId, completion.index) : undefined}
          onBlur={() => closeCompletion()}
          aria-keyshortcuts="Control+F Meta+F Control+H Meta+H Control+D Meta+D Control+G Meta+G ArrowLeft ArrowRight ArrowUp ArrowDown Shift+ArrowLeft Shift+ArrowRight Shift+ArrowUp Shift+ArrowDown PageUp PageDown"
          spellCheck={false}
          autoCapitalize="off"
          autoCorrect="off"
          onInput={onInput}
          onKeyDown={onKeyDown}
          onCopy={(event) => {
            event.preventDefault();
            void transferSelection(false);
          }}
          onCut={(event) => {
            event.preventDefault();
            void transferSelection(true);
          }}
          onPaste={onPaste}
          onContextMenu={(event) => {
            event.preventDefault();
            setContextMenu({ x: event.clientX, y: event.clientY });
          }}
          onCompositionStart={() => {
            composingRef.current = true;
            suppressedCompositionRef.current = null;
            setCompositionText("");
          }}
          onCompositionUpdate={(event) => setCompositionText(event.data)}
          onCompositionEnd={onCompositionEnd}
        />
        <div className="editor-lines">
        {frozenLine ? <div className="frozen-line" aria-hidden="true" ref={frozenElementRef}>
          {renderLine(frozenLine, 0, true)}
        </div> : null}
        <div
          aria-hidden="true"
          className="virtual-lines"
          id={linesId}
          style={wordWrap ? undefined : { height: displayedLines.length * rowHeight }}
        >
          <div style={wordWrap ? undefined : { transform: `translateY(${firstVisible * rowHeight}px)` }}>
            {visibleLines.map(({ line, lineIndex }) => renderLine(line, lineIndex))}
          </div>
        </div>
        </div>
      </div>
      {showDocumentMap ? <div className="document-map" ref={mapRef} role="button" tabIndex={0}
        aria-label="Document map" title="Click to navigate the document"
        onPointerDown={(event) => {
          event.currentTarget.setPointerCapture?.(event.pointerId);
          const bounds = event.currentTarget.getBoundingClientRect();
          if (bounds.height <= 0) return;
          navigateMap(event.clientY - bounds.top + event.currentTarget.scrollTop);
        }}
        onPointerMove={(event) => {
          if (!event.currentTarget.hasPointerCapture?.(event.pointerId) || (event.buttons & 1) === 0) return;
          const bounds = event.currentTarget.getBoundingClientRect();
          if (bounds.height > 0) navigateMap(event.clientY - bounds.top + event.currentTarget.scrollTop);
        }}
        onPointerUp={(event) => {
          if (event.currentTarget.hasPointerCapture?.(event.pointerId)) event.currentTarget.releasePointerCapture(event.pointerId);
        }}
        onKeyDown={(event) => {
          if (event.key !== "Enter" && event.key !== " ") return;
          event.preventDefault();
          navigateMap(event.currentTarget.scrollTop + mapHeight / 2);
        }}>
        <div className="document-map-content" style={{ height: mapContentHeight }}>
          <div className="document-map-viewport" style={{
            top: fitMap || mapTotalLines === null ? Math.max(0, Math.min(markerStart, mapHeight - markerHeight)) : markerStart,
            height: markerHeight,
          }} />
          {previewSamples
            .map((sample) => <span className={`document-map-line${sample.tone ? ` ${sample.tone}` : ""}`} aria-hidden="true" data-preview={sample.text.slice(0, 90) || " "} key={sample.byteOffset} style={{
              top: mapPoint(sample.line, sample.byteOffset),
            }} />)}
          {showLineChanges && (currentMap?.lineChanges?.available ?? true)
            ? (currentMap?.changes ?? []).map((tick) => <i className={`document-map-change ${tick.change}`}
              aria-hidden="true" key={`${tick.byteOffset}-${tick.change}`}
              style={{ top: mapPoint(tick.line, tick.byteOffset) }} />)
            : null}
        </div>
      </div> : null}
      </>}
      </div>
    </div>
  );
}
