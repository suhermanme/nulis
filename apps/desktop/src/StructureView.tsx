import { writeText } from "@tauri-apps/plugin-clipboard-manager";
import { useCallback, useEffect, useId, useLayoutEffect, useRef, useState, type KeyboardEvent } from "react";
import type { DocumentSummary, StructureDetails, StructureMode, StructureRow, StructureState } from "./contracts";
import { executeCommand, getViewport } from "./ipc";
import { StructureModeSwitch } from "./StructureModeSwitch";
import { ContextMenu, type MenuItem } from "./Toolbar";
import { PAGE_ROWS, isContainer, lineAt, useStructureTree, type Line } from "./useStructureTree";

const ROW_HEIGHT = 24;
const OVERSCAN = 12;

const TYPE_NAMES: Record<StructureRow["kind"], string> = {
  dictionary: "Dictionary", array: "Array", string: "String", integer: "Number", real: "Number",
  boolean: "Boolean", date: "Date", data: "Data", element: "Element", attribute: "Attribute", text: "Text",
  comment: "Comment", cData: "CDATA", instruction: "Instruction", doctype: "DOCTYPE",
};

/** What the first column shows: a key, a name, or an array item's index. */
function rowLabel(row: StructureRow, kind: StructureState["kind"]): string {
  if (kind === "plist") return row.key ?? (row.depth === 0 ? "Root" : String(row.index));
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
  if (kind === "plist" && (row.kind === "dictionary" || row.kind === "array")) {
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

/**
 * Tree mode: a property list or XML document as rows (ADR-0027). Rows are
 * read from the core in pages at one revision; this view never edits.
 */
export function StructureView({
  document, active, onStatus, onChooseMode, onShowInRaw, onUnavailable, onPlace, onFindNext,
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
}) {
  const tree = useStructureTree(document.documentId, onStatus);
  const { state, segments, starts, lineCount, selected } = tree;
  const gridRef = useRef<HTMLDivElement>(null);
  const filterRef = useRef<HTMLInputElement>(null);
  const [scrollTop, setScrollTop] = useState(0);
  const [height, setHeight] = useState(400);
  const [menu, setMenu] = useState<{ x: number; y: number; row: StructureRow } | null>(null);
  const firstLoad = useRef(true);
  const idPrefix = useId();
  const onUnavailableRef = useRef(onUnavailable);
  onUnavailableRef.current = onUnavailable;

  // The caret in the text, for selecting its row when Tree opens.
  const caretByte = useCallback(async () => {
    try {
      const snapshot = await getViewport({ documentId: document.documentId, startByte: "0", startLine: "1", maxBytes: 64 });
      return snapshot.selections[0]?.activeByte ?? null;
    } catch {
      return null;
    }
  }, [document.documentId]);

  // Reads the tree on opening and again whenever the text changes.
  useEffect(() => {
    let cancelled = false;
    void tree.refresh(caretByte).then((next) => {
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

  // Keeps the selected row in sight when something asks for it.
  useEffect(() => {
    if (!selected || selectedLine < 0 || !gridRef.current) return;
    const grid = gridRef.current;
    const top = selectedLine * ROW_HEIGHT;
    if (top < grid.scrollTop) grid.scrollTop = top;
    else if (top + ROW_HEIGHT > grid.scrollTop + grid.clientHeight) grid.scrollTop = top + ROW_HEIGHT - grid.clientHeight;
  }, [tree.scrollRequest, selectedLine]);

  const first = Math.max(0, Math.floor(scrollTop / ROW_HEIGHT) - OVERSCAN);
  const last = Math.min(totalLines, Math.ceil((scrollTop + height) / ROW_HEIGHT) + OVERSCAN);
  const visible: { index: number; line: Line }[] = [];
  for (let index = first; index < last; index += 1) {
    const line = lineAtIndex(index);
    if (line) visible.push({ index, line });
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

  const rowMenu = (row: StructureRow): MenuItem[] => [
    { label: "Copy Value", disabled: row.value === undefined, onSelect: () => void copyDetails(row, "value") },
    { label: "Copy Path", onSelect: () => void copyDetails(row, "path") },
    { kind: "separator" },
    { label: "Show in Raw", onSelect: () => showInRaw(row) },
  ];

  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    const page = Math.max(1, Math.floor(height / ROW_HEIGHT) - 1);
    const at = selectedLine;
    const handled = () => { event.preventDefault(); event.stopPropagation(); };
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

  const kind = state?.kind ?? (document.capabilities?.structure?.kind ?? "plist");
  const keyHeading = kind === "plist" ? "Key" : "Name";
  const activeId = selected ? `${idPrefix}-row-${selected.id}` : undefined;
  const unavailable = state && !state.available;

  return <div className="structure-stage">
    {menu ? <ContextMenu x={menu.x} y={menu.y} label="Row" items={rowMenu(menu.row)}
      onClose={() => { setMenu(null); gridRef.current?.focus({ preventScroll: true }); }} /> : null}
    <div className="editor-toolbar structure-toolbar" role="toolbar" aria-label="Tree tools">
      <StructureModeSwitch mode="tree" onChoose={onChooseMode} />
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
      <button type="button" onClick={() => showInRaw(selected)} disabled={!state}>Show in Raw</button>
    </div>
    {tree.failure ? <div className="structure-unavailable" role="alert"><p>{tree.failure}</p></div>
      : unavailable ? <div className="structure-unavailable" role="alert">
        <p>Tree is unavailable: {state.reason}</p>
        <button type="button" onClick={() => state.problemByte ? onShowInRaw(state.problemByte) : onChooseMode("raw")}>Show in Raw</button>
      </div>
      : <>
        <div className="structure-header" aria-hidden="true">
          <span>{keyHeading}</span><span>Type</span><span>Value</span>
        </div>
        <div ref={gridRef} className="structure-grid" role="treegrid" tabIndex={0}
          aria-label={`${document.name} as a tree`} aria-readonly="true" aria-rowcount={totalLines}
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
              return <div key={row.id} id={`${idPrefix}-row-${row.id}`} role="row"
                className={`structure-row${isSelected ? " selected" : ""}${matched ? " matched" : ""}${row.readOnly ? " read-only" : ""}`}
                aria-level={row.depth + 1} aria-expanded={container && !filtering ? open : undefined}
                aria-setsize={siblings} aria-posinset={row.index + 1} aria-selected={isSelected} aria-rowindex={index + 1}
                style={{ top: index * ROW_HEIGHT, height: ROW_HEIGHT }}
                title={row.readOnly ? "Mixed content: edit it in Raw" : undefined}
                onMouseDown={(event) => { if (event.button === 0) { select(row); gridRef.current?.focus({ preventScroll: true }); } }}
                onDoubleClick={() => { if (container && !filtering) tree.toggle(row); }}
                onContextMenu={(event) => { event.preventDefault(); select(row); setMenu({ x: event.clientX, y: event.clientY, row }); }}>
                <span role="gridcell" className="structure-key" style={{ paddingLeft: 6 + row.depth * 16 }}>
                  <span className={`structure-expander${container && !filtering ? "" : " leaf"}${open ? " open" : ""}`} aria-hidden="true"
                    onMouseDown={(event) => { if (container && !filtering) { event.stopPropagation(); select(row); tree.toggle(row); } }}>
                    {container && !filtering ? "▸" : ""}
                  </span>
                  <span className={`structure-label${row.key === undefined && kind === "plist" ? " structure-index" : ""}`}>{rowLabel(row, kind)}</span>
                </span>
                <span role="gridcell" className="structure-type">{TYPE_NAMES[row.kind]}</span>
                <span role="gridcell" className={`structure-value kind-${row.kind}`}>{rowValue(row, kind)}</span>
              </div>;
            })}
          </div>
        </div>
      </>}
  </div>;
}
