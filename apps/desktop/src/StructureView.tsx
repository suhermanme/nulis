import { writeText } from "@tauri-apps/plugin-clipboard-manager";
import { useCallback, useEffect, useId, useLayoutEffect, useRef, useState, type KeyboardEvent } from "react";
import type {
  DocumentSummary, StructureDetails, StructureEdit, StructureEditResult, StructureMode, StructureRow, StructureState,
} from "./contracts";
import { keepFocusInDialog } from "./dialogFocus";
import { StructureCellEditor, plistTypeOf, type CellCommit, type StructureField } from "./StructureCellEditor";
import { shortcutLabel } from "./commands";
import { executeCommand, getViewport } from "./ipc";
import { otherViewName, StructureModeSwitch } from "./StructureModeSwitch";
import { ContextMenu, type MenuItem } from "./Toolbar";
import { PAGE_ROWS, isContainer, lineAt, useStructureTree, type Line, type StructureAnchor } from "./useStructureTree";

const ROW_HEIGHT = 24;
const OVERSCAN = 12;

const TYPE_NAMES: Record<StructureRow["kind"], string> = {
  dictionary: "Dictionary", array: "Array", string: "String", integer: "Integer", real: "Real",
  boolean: "Boolean", date: "Date", data: "Data", uid: "UID", null: "Null", element: "Element", attribute: "Attribute", text: "Text",
  comment: "Comment", cData: "CDATA", instruction: "Instruction", doctype: "DOCTYPE",
};

/** What the first column shows: a key, a name, or an array item's index. */
function rowLabel(row: StructureRow, kind: StructureState["kind"]): string {
  if (kind !== "xml") return row.key ?? (row.depth === 0 ? "Root" : String(row.index));
  switch (row.kind) {
    case "attribute": return `@${row.key ?? ""}`;
    case "instruction": return `?${row.key ?? ""}`;
    case "comment": return "comment";
    case "cData": return "CDATA";
    case "text": return "text";
    case "doctype": return "DOCTYPE";
    default: return row.key ?? "";
  }
}

/** What the last column shows: the value, or a container's size. */
function rowValue(row: StructureRow, kind: StructureState["kind"]): string {
  if (kind !== "xml" && (row.kind === "dictionary" || row.kind === "array")) {
    return `${row.childCount.toLocaleString()} ${row.childCount === 1 ? "item" : "items"}`;
  }
  const value = row.value ?? "";
  if (row.kind === "element" && row.value === undefined && row.childCount > 0) {
    return `${row.childCount.toLocaleString()} ${row.childCount === 1 ? "child" : "children"}`;
  }
  return row.valueTruncated ? `${value}…` : value;
}

/** The first problem's place and what to show while Tree cannot. */
export interface StructureUnavailable {
  reason: string;
  problemByte?: string;
}

const EDIT_STATUS: Record<StructureEdit["action"], string> = {
  setKey: "Renamed the key", setValue: "Changed the value", changeType: "Changed the type", add: "Added an item",
  delete: "Deleted the item", duplicate: "Duplicated the item", move: "Moved the item",
};

const isScalar = (row: StructureRow) => row.kind !== "dictionary" && row.kind !== "array";

/** The cells of a row that can be edited, in Tab order. In XML only a value: an attribute's, or the text of an element that holds nothing else. */
function editableFields(row: StructureRow, kind: StructureState["kind"] = "plist"): StructureField[] {
  if (kind === "xml") {
    return (row.kind === "attribute" || row.kind === "element") && row.value !== undefined && !row.readOnly ? ["value"] : [];
  }
  if (!plistTypeOf(row)) return [];
  return [...(row.key !== undefined ? ["key" as const] : []), "type", ...(isScalar(row) ? ["value" as const] : [])];
}

/** Why an XML row is edited in Raw rather than in Tree, or null if it is edited in Tree or is only a container. */
function rawOnlyReason(row: StructureRow): string | null {
  switch (row.kind) {
    case "cData": return "CDATA is edited in Raw, so it stays exactly as written.";
    case "text": return "This text is part of mixed content (text beside elements). Edit it in Raw, so nothing is lost.";
    case "comment": case "instruction": case "doctype":
      return "Comments, processing instructions and the DOCTYPE are edited in Raw.";
    case "attribute": case "element":
      if (row.readOnly && row.value !== undefined) return "It uses an entity Nulis does not expand. Edit it in Raw.";
      if (row.readOnly) return "This element mixes text and elements. Edit it in Raw, so nothing is lost.";
      if (row.kind === "element" && row.value === undefined && row.childCount === 0) {
        return "It is written as <name/> and has no text to edit. Add text in Raw.";
      }
      return null;
    default: return null;
  }
}

/**
 * Tree mode: a property list or XML document as rows (ADR-0027). Rows are
 * read from the core in pages at one revision. A property list can be
 * edited here: each edit is one `structure.edit`, a splice of the text and
 * one undo step; the core plans, checks and writes it.
 */
export function StructureView({
  document, active, onStatus, onChooseMode, onShowInRaw, onUnavailable, onPlace, onFindNext, onDocumentChange,
}: {
  document: DocumentSummary;
  /** The focused pane's view takes focus when it mounts. */
  active: boolean;
  onStatus(message: string): void;
  onChooseMode(mode: StructureMode): void;
  /** Shows the text at a row: the caret goes to `startByte`. */
  onShowInRaw(startByte: string): void;
  /** Tree could not be shown when it opened: show Raw at the problem instead. */
  onUnavailable(unavailable: StructureUnavailable): void;
  /** The selected row's start, for keeping the place when switching to Raw. */
  onPlace?(startByte: string | null): void;
  /** F3 (Shift+F3 for previous): repeat the last search in the text. */
  onFindNext?(previous: boolean): void;
  /** A Tree edit changed the document. Without it the view only reads. */
  onDocumentChange?(document: DocumentSummary): void;
}) {
  const tree = useStructureTree(document.documentId, onStatus);
  const { state, segments, starts, lineCount, selected } = tree;
  const selectedRef = useRef(selected);
  selectedRef.current = selected;
  const gridRef = useRef<HTMLDivElement>(null);
  const filterRef = useRef<HTMLInputElement>(null);
  const [scrollTop, setScrollTop] = useState(0);
  const [height, setHeight] = useState(400);
  const [menu, setMenu] = useState<{ x: number; y: number; row: StructureRow } | null>(null);
  const firstLoad = useRef(true);
  const idPrefix = useId();
  const onUnavailableRef = useRef(onUnavailable);
  onUnavailableRef.current = onUnavailable;
  const [editing, setEditing] = useState<{ rowId: number; field: StructureField; initial: string } | null>(null);
  const editingRef = useRef(editing);
  editingRef.current = editing;
  const [confirm, setConfirm] = useState<{ question: string; edit: StructureEdit } | null>(null);
  // A value the cell cannot keep exactly: offered in Raw instead.
  const [rawOffer, setRawOffer] = useState<{ startByte: string; what: string; reason: string } | null>(null);
  // After an edit in this view: the row to select, and the cell to edit next (Tab).
  const pendingSelect = useRef<string | null>(null);
  const pendingField = useRef<StructureField | null>(null);

  // The caret in the text, for selecting its row when Tree opens.
  const caretByte = useCallback(async () => {
    try {
      const snapshot = await getViewport({ documentId: document.documentId, startByte: "0", startLine: "1", maxBytes: 64 });
      return snapshot.selections[0]?.activeByte ?? null;
    } catch {
      return null;
    }
  }, [document.documentId]);

  /** The first row in view and how far it is scrolled past the top, to keep it in place. */
  const topAnchorRef = useRef<() => StructureAnchor | null>(() => null);
  const topAnchor = () => topAnchorRef.current();

  // Reads the tree on opening and again whenever the text changes.
  useEffect(() => {
    let cancelled = false;
    const selectByte = pendingSelect.current;
    pendingSelect.current = null;
    // Another view changed the text: an unfinished edit here names a row of
    // the old revision, so it is closed without saving, and the user is told.
    if (editingRef.current) onStatus("The document changed, so the unfinished edit in Tree was not saved");
    setEditing(null);
    void tree.refresh(caretByte, selectByte, topAnchor()).then((next) => {
      if (cancelled || !next) return;
      if (firstLoad.current && !next.available) {
        onUnavailableRef.current({ reason: next.reason ?? "Tree is unavailable", problemByte: next.problemByte });
      }
      firstLoad.current = false;
    });
    return () => { cancelled = true; };
    // The text changed, or is read another way: its encoding or kind. The
    // core starts a new revision for each of these (a reload included), and
    // the view also watches encoding and kind so it never depends on that alone.
  }, [document.documentId, document.revision, document.encoding, document.languageId, document.capabilities?.structure?.kind]);

  useEffect(() => { onPlace?.(selected?.startByte ?? null); }, [selected?.startByte]);

  const kind = state?.kind ?? (document.capabilities?.structure?.kind ?? "plist");
  // A binary property list's other view is Hex.
  const other = otherViewName(kind);
  // Property lists are edited in full; XML only in its attribute values and simple text (M58).
  const editable = (kind === "plist" || kind === "xml") && !document.readOnly && onDocumentChange !== undefined;
  const plistEditable = editable && kind === "plist";
  /** Offers Raw for an XML row Tree does not edit; true if it did. */
  const offerRaw = (row: StructureRow) => {
    const reason = kind === "xml" ? rawOnlyReason(row) : null;
    if (reason === null) return false;
    setRawOffer({ startByte: row.startByte, what: row.kind === "attribute" ? "value" : "row", reason });
    return true;
  };

  /** Opens a cell's editor, with the whole value when the row shows a shortened one. */
  const startEdit = async (row: StructureRow, field: StructureField) => {
    if (!editable || !editableFields(row, kind).includes(field)) return;
    let initial = field === "key" ? row.key ?? "" : field === "type" ? row.kind : row.value ?? "";
    if (field === "value" && row.valueTruncated) {
      const at = tree.revision();
      try {
        const details = await executeCommand<StructureDetails>({
          id: "structure.details", context: { windowId: "main", documentId: document.documentId },
          arguments: { expectedRevision: at, row: row.id },
        });
        initial = details.value ?? "";
      } catch (error: unknown) {
        onStatus(error instanceof Error ? error.message : "Could not read the value");
        return;
      }
    }
    // A text box turns a lone carriage return (`&#13;` in the file) into a
    // line break, so saving would change it silently: edit it in Raw instead.
    if (field !== "type" && initial.includes("\r")) {
      setRawOffer({
        startByte: row.startByte, what: field === "key" ? "key" : "value",
        reason: "It holds a carriage return (written &#13; in the file) that a text box would turn into a line break. Edit it in Raw so it stays exactly as it is.",
      });
      return;
    }
    setEditing({ rowId: row.id, field, initial });
  };

  // Tab after an edit: the next cell of the same row, once the tree is read again.
  useEffect(() => {
    const field = pendingField.current;
    if (!field || !selected) return;
    pendingField.current = null;
    void startEdit(selected, field);
  }, [selected?.id, state?.revision]);

  /**
   * Sends one edit to the core; it asks first when the edit would lose data.
   * Resolves with the core's reason when it refuses, or null.
   */
  const runEdit = async (edit: StructureEdit, next: StructureField | null = null): Promise<string | null> => {
    if (!editable) {
      const reason = document.readOnly ? "The document is read-only" : "Tree edits property lists only";
      onStatus(reason);
      return reason;
    }
    const at = tree.revision();
    if (at === null) return "Tree is still reading the document";
    const chosen = selectedRef.current;
    try {
      const result = await executeCommand<StructureEditResult>({
        id: "structure.edit", context: { windowId: "main", documentId: document.documentId },
        arguments: { expectedRevision: at, edit },
      });
      if (result.confirm) { setConfirm({ question: result.confirm, edit }); return null; }
      if (!result.document) {
        // Nothing changed: carry on with the same row.
        if (next && selected) void startEdit(selected, next);
        return null;
      }
      // The edit names the row to select, unless another row was chosen since.
      pendingSelect.current = selectedRef.current === chosen ? result.selectByte ?? null : null;
      pendingField.current = next;
      onDocumentChange?.(result.document);
      onStatus(EDIT_STATUS[edit.action]);
      return null;
    } catch (error: unknown) {
      const reason = error instanceof Error ? error.message : "Could not change the document";
      onStatus(reason);
      return reason;
    }
  };

  /** Finishes a cell: the cell closes unless the core refuses the value. */
  const commitCell = async (row: StructureRow, { field, value, format, next, changed }: CellCommit): Promise<string | null> => {
    const close = () => {
      setEditing(null);
      // Focus returns to the tree only if it was in the tree (not after a click elsewhere).
      const active = window.document.activeElement;
      if (!active || active === window.document.body || gridRef.current?.contains(active)) gridRef.current?.focus({ preventScroll: true });
    };
    // Confirmed as it was: no request, so no edit, undo step or unsaved mark.
    if (!changed || (field === "type" && value === row.kind)) { close(); if (next) void startEdit(row, next); return null; }
    const edit: StructureEdit = field === "key" ? { action: "setKey", row: row.id, key: value }
      : field === "type" ? { action: "changeType", row: row.id, to: value as NonNullable<ReturnType<typeof plistTypeOf>> }
      : { action: "setValue", row: row.id, value, ...(format ? { format } : {}) };
    const reason = await runEdit(edit, next);
    if (reason === null) close();
    return reason;
  };

  const parentRowOf = (row: StructureRow) => {
    const parent = tree.parentOf(row.id);
    return parent === null ? null : tree.rowById(parent);
  };
  /** A new string after the row, or inside it; then its key (or value) is edited. */
  const addItem = (row: StructureRow, inside: boolean) => {
    const container = inside ? row : parentRowOf(row);
    if (!container) return;
    void runEdit({ action: "add", row: row.id, inside, kind: "string" }, container.kind === "dictionary" ? "key" : "value");
  };

  useLayoutEffect(() => {
    const grid = gridRef.current;
    if (!grid) return;
    const observer = typeof ResizeObserver === "undefined" ? null
      : new ResizeObserver(() => setHeight(grid.clientHeight || 400));
    observer?.observe(grid);
    setHeight(grid.clientHeight || 400);
    return () => observer?.disconnect();
  }, [state?.available]);

  useEffect(() => {
    if (active && state?.available) gridRef.current?.focus({ preventScroll: true });
  }, [active, state?.available]);

  const filtering = tree.filtered !== null;
  const filterRows = tree.filtered?.rows ?? [];
  const totalLines = filtering ? filterRows.length : lineCount;
  const lineAtIndex = (index: number): Line | null => {
    if (filtering) {
      const row = filterRows[index];
      return row ? { kind: "row", row } : null;
    }
    return lineAt(segments, starts, index);
  };
  const selectedLine = selected
    ? filtering ? filterRows.findIndex((row) => row.id === selected.id) : tree.lineOf(selected.id)
    : -1;

  topAnchorRef.current = () => {
    const grid = gridRef.current;
    if (!grid || filtering) return null;
    const rows = Math.max(1, Math.ceil((grid.clientHeight || height) / ROW_HEIGHT));
    const top = Math.floor(grid.scrollTop / ROW_HEIGHT);
    for (let index = top; index < Math.min(totalLines, top + rows); index += 1) {
      const line = lineAtIndex(index);
      if (line?.kind === "row") return { id: line.row.id, offset: grid.scrollTop - index * ROW_HEIGHT, rows, scrollTop: grid.scrollTop };
    }
    return null;
  };

  /** Scrolls only as far as needed to show a line. */
  const showLine = (grid: HTMLDivElement, line: number) => {
    const top = line * ROW_HEIGHT;
    if (top < grid.scrollTop) grid.scrollTop = top;
    else if (top + ROW_HEIGHT > grid.scrollTop + grid.clientHeight) grid.scrollTop = top + ROW_HEIGHT - grid.clientHeight;
  };

  // After a refresh, before the new rows are painted: the row that was at
  // the top of the view stays at the same place, and the view scrolls only
  // if the selected row would be out of sight.
  useLayoutEffect(() => {
    const place = tree.placement;
    const grid = gridRef.current;
    if (!place || !grid) return;
    // Scrolled by hand while the tree was read again: that place is kept.
    if (place.scrollTop !== null && Math.abs(grid.scrollTop - place.scrollTop) > 1) { setScrollTop(grid.scrollTop); return; }
    if (place.anchor !== null) {
      const line = tree.lineOf(place.anchor);
      if (line >= 0) grid.scrollTop = line * ROW_HEIGHT + place.offset;
    }
    if (selectedLine >= 0) showLine(grid, selectedLine);
    setScrollTop(grid.scrollTop);
  }, [tree.placement]);

  // Shows the selected row when something asks for it, once its line is known.
  const handledScroll = useRef(0);
  useEffect(() => {
    if (handledScroll.current === tree.scrollRequest) return;
    if (!selected || selectedLine < 0 || !gridRef.current) return;
    handledScroll.current = tree.scrollRequest;
    showLine(gridRef.current, selectedLine);
  }, [tree.scrollRequest, selectedLine]);

  const first = Math.max(0, Math.floor(scrollTop / ROW_HEIGHT) - OVERSCAN);
  const last = Math.min(totalLines, Math.ceil((scrollTop + height) / ROW_HEIGHT) + OVERSCAN);
  const visible: { index: number; line: Line }[] = [];
  for (let index = first; index < last; index += 1) {
    const line = lineAtIndex(index);
    if (line) visible.push({ index, line });
  }
  // The row being edited stays on the page while it is scrolled away, so
  // its unfinished text is kept (and never saved by being taken away).
  const editingLine = editing && !filtering ? tree.lineOf(editing.rowId) : -1;
  if (editingLine >= 0 && (editingLine < first || editingLine >= last)) {
    const line = lineAtIndex(editingLine);
    if (line) visible.push({ index: editingLine, line });
  }

  // Rows scrolled into view that are not loaded yet are read a page at a time.
  const wanted = visible.flatMap(({ line }) => line.kind === "gap" ? [`${line.parent ?? ""}:${Math.floor(line.index / PAGE_ROWS)}`] : []);
  useEffect(() => {
    for (const key of new Set(wanted)) {
      const [parent, page] = key.split(":");
      void tree.loadPage(parent === "" ? null : Number(parent), Number(page));
    }
  }, [wanted.join(",")]);

  const select = (row: StructureRow) => { tree.setSelected(row); };
  const moveTo = (index: number) => {
    const target = Math.max(0, Math.min(totalLines - 1, index));
    const line = lineAtIndex(target);
    if (line?.kind === "row") {
      select(line.row);
      const grid = gridRef.current;
      if (grid) {
        const top = target * ROW_HEIGHT;
        if (top < grid.scrollTop) grid.scrollTop = top;
        else if (top + ROW_HEIGHT > grid.scrollTop + grid.clientHeight) grid.scrollTop = top + ROW_HEIGHT - grid.clientHeight;
      }
    } else if (line?.kind === "gap") {
      void tree.loadPage(line.parent, Math.floor(line.index / PAGE_ROWS));
    }
  };

  const copyDetails = async (row: StructureRow, part: "value" | "path") => {
    const at = tree.revision();
    if (at === null) return;
    try {
      const details = await executeCommand<StructureDetails>({
        id: "structure.details", context: { windowId: "main", documentId: document.documentId },
        arguments: { expectedRevision: at, row: row.id },
      });
      const text = part === "path" ? details.path : details.value ?? "";
      await writeText(text);
      onStatus(part === "path" ? `Copied ${details.path}` : "Copied the value");
    } catch (error: unknown) {
      onStatus(error instanceof Error ? error.message : "Could not copy");
    }
  };

  const showInRaw = (row: StructureRow | null) => {
    if (row) onShowInRaw(row.startByte);
    else onChooseMode("raw");
  };

  const editMenu = (row: StructureRow): MenuItem[] => {
    if (editable && kind === "xml") {
      return editableFields(row, kind).length > 0
        ? [{ label: "Edit Value", shortcut: "Enter", onSelect: () => void startEdit(row, "value") }, { kind: "separator" }]
        : [];
    }
    if (!plistEditable || !plistTypeOf(row)) return [];
    const top = row.depth === 0;
    const siblings = top ? 1 : parentRowOf(row)?.childCount ?? 1;
    const container = !isScalar(row);
    return [
      { label: "Edit Key", shortcut: "F2", disabled: row.key === undefined, onSelect: () => void startEdit(row, "key") },
      { label: "Edit Value", shortcut: "Enter", disabled: container, onSelect: () => void startEdit(row, "value") },
      { label: "Change Type…", onSelect: () => void startEdit(row, "type") },
      { kind: "separator" },
      { label: "Add Item After", shortcut: shortcutLabel("Primary+Enter"), disabled: top, onSelect: () => addItem(row, false) },
      { label: "Add Item Inside", shortcut: shortcutLabel("Primary+Shift+Enter"), disabled: !container, onSelect: () => addItem(row, true) },
      { label: "Duplicate", shortcut: shortcutLabel("Primary+D"), disabled: top, onSelect: () => void runEdit({ action: "duplicate", row: row.id }) },
      { label: "Move Up", shortcut: shortcutLabel("Alt+Up"), disabled: top || row.index === 0, onSelect: () => void runEdit({ action: "move", row: row.id, direction: "up" }) },
      { label: "Move Down", shortcut: shortcutLabel("Alt+Down"), disabled: top || row.index >= siblings - 1, onSelect: () => void runEdit({ action: "move", row: row.id, direction: "down" }) },
      { label: "Delete", shortcut: "Delete", disabled: top, onSelect: () => void runEdit({ action: "delete", row: row.id }) },
      { kind: "separator" },
    ];
  };

  const rowMenu = (row: StructureRow): MenuItem[] => [
    ...editMenu(row),
    { label: "Copy Value", disabled: row.value === undefined, onSelect: () => void copyDetails(row, "value") },
    { label: "Copy Path", onSelect: () => void copyDetails(row, "path") },
    { kind: "separator" },
    { label: `Show in ${other}`, onSelect: () => showInRaw(row) },
  ];

  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    const page = Math.max(1, Math.floor(height / ROW_HEIGHT) - 1);
    const at = selectedLine;
    const handled = () => { event.preventDefault(); event.stopPropagation(); };
    if (editable && kind === "xml" && selected && !filtering && event.key === "Enter" && !event.metaKey && !event.ctrlKey) {
      if (editableFields(selected, kind).length > 0) { handled(); void startEdit(selected, "value"); return; }
      if (offerRaw(selected)) { handled(); return; }
    }
    if (plistEditable && selected && !filtering && plistTypeOf(selected)) {
      const primary = event.metaKey || event.ctrlKey;
      const top = selected.depth === 0;
      if (event.altKey && (event.key === "ArrowUp" || event.key === "ArrowDown")) {
        handled();
        if (!top) void runEdit({ action: "move", row: selected.id, direction: event.key === "ArrowUp" ? "up" : "down" });
        return;
      }
      if (primary && event.key === "Enter") {
        handled();
        addItem(selected, event.shiftKey || top);
        return;
      }
      if (primary && event.key.toLowerCase() === "d") {
        handled();
        if (!top) void runEdit({ action: "duplicate", row: selected.id });
        return;
      }
      if ((event.key === "Delete" || event.key === "Backspace") && !primary) {
        handled();
        if (!top) void runEdit({ action: "delete", row: selected.id });
        return;
      }
      if (event.key === "F2" || event.key === "Enter") {
        handled();
        void startEdit(selected, event.key === "F2" && selected.key !== undefined ? "key" : isScalar(selected) ? "value" : selected.key !== undefined ? "key" : "type");
        return;
      }
    }
    switch (event.key) {
      case "F3": handled(); onFindNext?.(event.shiftKey); return;
      case "ArrowDown": handled(); moveTo(at < 0 ? 0 : at + 1); return;
      case "ArrowUp": handled(); moveTo(at < 0 ? 0 : at - 1); return;
      case "PageDown": handled(); moveTo(at + page); return;
      case "PageUp": handled(); moveTo(at - page); return;
      case "Home": handled(); moveTo(0); return;
      case "End": handled(); moveTo(totalLines - 1); return;
      case "ArrowRight": {
        handled();
        if (!selected || filtering) return;
        if (isContainer(selected) && !tree.expanded.has(selected.id)) tree.toggle(selected, true);
        else if (isContainer(selected)) moveTo(at + 1);
        return;
      }
      case "ArrowLeft": {
        handled();
        if (!selected || filtering) return;
        if (isContainer(selected) && tree.expanded.has(selected.id)) { tree.toggle(selected, false); return; }
        const parent = tree.parentOf(selected.id);
        const parentRow = parent === null ? null : tree.rowById(parent);
        if (parentRow) { select(parentRow); moveTo(tree.lineOf(parentRow.id)); }
        return;
      }
      case "Enter":
        if (filtering && selected) { handled(); tree.setFilter(""); void tree.revealByte(selected.startByte); }
        return;
      case "Escape":
        if (tree.filter) { handled(); tree.setFilter(""); if (selected) void tree.revealByte(selected.startByte); }
        return;
      case "ContextMenu":
      case "F10":
        if (event.key === "F10" && !event.shiftKey) return;
        if (!selected) return;
        handled();
        {
          const rect = gridRef.current?.getBoundingClientRect();
          const top = (rect?.top ?? 0) + Math.max(0, selectedLine * ROW_HEIGHT - (gridRef.current?.scrollTop ?? 0)) + ROW_HEIGHT;
          setMenu({ x: (rect?.left ?? 0) + 24, y: top, row: selected });
        }
        return;
      default:
        if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === "c" && selected) {
          handled();
          void copyDetails(selected, "value");
        }
    }
  };

  const keyHeading = kind === "xml" ? "Name" : "Key";
  const activeId = selected ? `${idPrefix}-row-${selected.id}` : undefined;
  const unavailable = state && !state.available;

  return <div className="structure-stage">
    {menu ? <ContextMenu x={menu.x} y={menu.y} label="Row" items={rowMenu(menu.row)}
      onClose={() => { setMenu(null); gridRef.current?.focus({ preventScroll: true }); }} /> : null}
    {rawOffer ? <div className="decision-backdrop">
      <section className="decision-dialog" role="dialog" aria-modal="true" aria-labelledby={`${idPrefix}-raw-offer`}
        onKeyDown={(event) => {
          keepFocusInDialog(event);
          if (event.key === "Escape") { setRawOffer(null); gridRef.current?.focus({ preventScroll: true }); }
        }}>
        <h2 id={`${idPrefix}-raw-offer`}>This {rawOffer.what} can't be edited in Tree</h2>
        <p>{rawOffer.reason}</p>
        <div className="decision-actions">
          <button type="button" onClick={() => { setRawOffer(null); gridRef.current?.focus({ preventScroll: true }); }}>Cancel</button>
          <button autoFocus className="primary" type="button" onClick={() => {
            const { startByte } = rawOffer;
            setRawOffer(null);
            onShowInRaw(startByte);
          }}>Show in {other}</button>
        </div>
      </section>
    </div> : null}
    {confirm ? <div className="decision-backdrop">
      <section className="decision-dialog" role="dialog" aria-modal="true" aria-labelledby={`${idPrefix}-confirm`}
        onKeyDown={(event) => {
          keepFocusInDialog(event);
          if (event.key === "Escape") { setConfirm(null); gridRef.current?.focus({ preventScroll: true }); }
        }}>
        <h2 id={`${idPrefix}-confirm`}>Change the type?</h2>
        <p>{confirm.question} You can undo it with one Undo.</p>
        <div className="decision-actions">
          <button autoFocus type="button" onClick={() => { setConfirm(null); gridRef.current?.focus({ preventScroll: true }); }}>Cancel</button>
          <button className="primary" type="button" onClick={() => {
            const { edit } = confirm;
            setConfirm(null);
            gridRef.current?.focus({ preventScroll: true });
            if (edit.action === "changeType") void runEdit({ ...edit, confirm: true });
          }}>Change Type</button>
        </div>
      </section>
    </div> : null}
    <div className="editor-toolbar structure-toolbar" role="toolbar" aria-label="Tree tools">
      <StructureModeSwitch mode="tree" kind={kind} onChoose={onChooseMode} />
      <input ref={filterRef} className="structure-filter" type="search" aria-label="Filter rows" placeholder="Filter keys and values"
        value={tree.filter} disabled={!state?.available}
        onChange={(event) => tree.setFilter(event.currentTarget.value)}
        onKeyDown={(event) => {
          if (event.key === "Escape") { event.preventDefault(); tree.setFilter(""); gridRef.current?.focus(); }
          if (event.key === "ArrowDown" || event.key === "Enter") { event.preventDefault(); gridRef.current?.focus(); if (!selected) moveTo(0); }
        }} />
      {tree.filtered ? <span className="structure-count" role="status">
        {tree.filtered.matched.length.toLocaleString()}{tree.filtered.truncated ? "+" : ""} {tree.filtered.matched.length === 1 ? "match" : "matches"}
        {tree.filtered.truncated ? " (first 2,000 shown)" : ""}
      </span> : state?.available ? <span className="structure-count">{state.rowCount.toLocaleString()} rows</span> : null}
      <span className="structure-toolbar-spacer" />
      <button type="button" onClick={() => showInRaw(selected)} disabled={!state}>Show in {other}</button>
    </div>
    {tree.failure ? <div className="structure-unavailable" role="alert"><p>{tree.failure}</p></div>
      : unavailable ? <div className="structure-unavailable" role="alert">
        <p>Tree is unavailable: {state.reason}</p>
        <button type="button" onClick={() => state.problemByte ? onShowInRaw(state.problemByte) : onChooseMode("raw")}>Show in {other}</button>
      </div>
      : <>
        <div className="structure-header" aria-hidden="true">
          <span>{keyHeading}</span><span>Type</span><span>Value</span>
        </div>
        <div ref={gridRef} className="structure-grid" role="treegrid" tabIndex={0}
          aria-label={`${document.name} as a tree`} aria-readonly={!editable} aria-rowcount={totalLines}
          aria-activedescendant={activeId}
          onScroll={(event) => setScrollTop(event.currentTarget.scrollTop)} onKeyDown={onKeyDown}>
          <div className="structure-spacer" style={{ height: totalLines * ROW_HEIGHT }}>
            {visible.map(({ index, line }) => {
              if (line.kind === "gap") {
                return <div key={`gap-${index}`} className="structure-row loading" role="row" aria-rowindex={index + 1}
                  style={{ top: index * ROW_HEIGHT, height: ROW_HEIGHT }}>
                  <span role="gridcell" style={{ paddingLeft: 8 + line.depth * 16 }}>Loading…</span>
                </div>;
              }
              const { row } = line;
              const container = isContainer(row);
              const open = !filtering && tree.expanded.has(row.id);
              const isSelected = selected?.id === row.id;
              const matched = filtering && tree.filtered?.matched.includes(row.id);
              const siblings = row.depth === 0 ? state?.rootCount ?? 1
                : tree.rowById(tree.parentOf(row.id) ?? -1)?.childCount ?? undefined;
              const cellEditor = (field: StructureField) => editing?.rowId === row.id && editing.field === field
                ? <StructureCellEditor row={row} field={field} initial={editing.initial} fields={editableFields(row, kind)}
                  onCommit={(commit) => commitCell(row, commit)}
                  onCancel={() => { setEditing(null); gridRef.current?.focus({ preventScroll: true }); }} />
                : null;
              return <div key={row.id} id={`${idPrefix}-row-${row.id}`} role="row"
                className={`structure-row${editing?.rowId === row.id ? " editing" : ""}${isSelected ? " selected" : ""}${matched ? " matched" : ""}${row.readOnly ? " read-only" : ""}`}
                aria-level={row.depth + 1} aria-expanded={container && !filtering ? open : undefined}
                aria-setsize={siblings} aria-posinset={row.index + 1} aria-selected={isSelected} aria-rowindex={index + 1}
                style={{ top: index * ROW_HEIGHT, height: ROW_HEIGHT }}
                title={row.readOnly ? "Mixed content: edit it in Raw" : undefined}
                onMouseDown={(event) => { if (event.button === 0) { select(row); gridRef.current?.focus({ preventScroll: true }); } }}
                onDoubleClick={(event) => {
                  const cell = (event.target as HTMLElement).closest<HTMLElement>("[data-field]")?.dataset.field as StructureField | undefined;
                  if (editable && !filtering && cell && editableFields(row, kind).includes(cell)) { void startEdit(row, cell); return; }
                  if (editable && !filtering && !container && offerRaw(row)) return;
                  if (container && !filtering) tree.toggle(row);
                }}
                onContextMenu={(event) => { event.preventDefault(); select(row); setMenu({ x: event.clientX, y: event.clientY, row }); }}>
                <span role="gridcell" className="structure-key" data-field="key" style={{ paddingLeft: 6 + row.depth * 16 }}>
                  <span className={`structure-expander${container && !filtering ? "" : " leaf"}${open ? " open" : ""}`} aria-hidden="true"
                    onMouseDown={(event) => { if (container && !filtering) { event.stopPropagation(); select(row); tree.toggle(row); } }}>
                    {container && !filtering ? "▸" : ""}
                  </span>
                  {cellEditor("key") ?? <span className={`structure-label${row.key === undefined && kind !== "xml" ? " structure-index" : ""}`}>{rowLabel(row, kind)}</span>}
                </span>
                <span role="gridcell" className="structure-type" data-field="type">{cellEditor("type") ?? TYPE_NAMES[row.kind]}</span>
                <span role="gridcell" className={`structure-value kind-${row.kind}`} data-field="value">{cellEditor("value") ?? rowValue(row, kind)}</span>
              </div>;
            })}
          </div>
        </div>
      </>}
  </div>;
}
