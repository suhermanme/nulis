import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import type {
  StructureFilterResult, StructureLocation, StructurePage, StructurePathStep, StructureResolveResult,
  StructureRow, StructureState,
} from "./contracts";
import { executeCommand } from "./ipc";

/** Rows asked for at a time; the core sends at most 500. */
export const PAGE_ROWS = 500;

/** A parent's children as loaded so far, in pages of `PAGE_ROWS`. */
interface Children {
  total: number;
  pages: Map<number, StructureRow[]>;
}

/** A run of the flattened tree: loaded rows, or children not loaded yet. */
export type Segment =
  | { kind: "rows"; rows: StructureRow[] }
  | { kind: "gap"; parent: number | null; start: number; count: number; depth: number };

/** One line of the visible tree. */
export type Line =
  | { kind: "row"; row: StructureRow }
  | { kind: "gap"; parent: number | null; index: number; depth: number };

const TOP = -1;

function command<T>(id: string, documentId: string, args: Record<string, unknown>): Promise<T> {
  return executeCommand<T>({ id, context: { windowId: "main", documentId }, arguments: args });
}

/**
 * The visible tree, top to bottom, as runs of loaded rows and gaps. Walks
 * with an explicit stack, so a deep tree cannot overflow the call stack.
 */
export function flattenTree(
  children: ReadonlyMap<number, Children>, expanded: ReadonlySet<number>, topTotal: number,
): Segment[] {
  const segments: Segment[] = [];
  let run: StructureRow[] | null = null;
  const pushRow = (row: StructureRow) => {
    if (!run) { run = []; segments.push({ kind: "rows", rows: run }); }
    run.push(row);
  };
  const stack: { key: number; next: number; total: number; depth: number }[] = [
    { key: TOP, next: 0, total: topTotal, depth: 0 },
  ];
  while (stack.length > 0) {
    const frame = stack[stack.length - 1]!;
    if (frame.next >= frame.total) { stack.pop(); continue; }
    const page = Math.floor(frame.next / PAGE_ROWS);
    const rows = children.get(frame.key)?.pages.get(page);
    if (!rows) {
      const end = Math.min(frame.total, (page + 1) * PAGE_ROWS);
      const last = segments[segments.length - 1];
      const parent = frame.key === TOP ? null : frame.key;
      if (last?.kind === "gap" && last.parent === parent && last.start + last.count === frame.next) {
        last.count += end - frame.next;
      } else {
        segments.push({ kind: "gap", parent, start: frame.next, count: end - frame.next, depth: frame.depth });
      }
      run = null;
      frame.next = end;
      continue;
    }
    const row = rows[frame.next - page * PAGE_ROWS];
    frame.next += 1;
    if (!row) continue;
    pushRow(row);
    if (row.childCount > 0 && expanded.has(row.id)) {
      stack.push({ key: row.id, next: 0, total: row.childCount, depth: frame.depth + 1 });
    }
  }
  return segments;
}

/** Where each segment starts, counted in lines. */
function segmentStarts(segments: readonly Segment[]): number[] {
  const starts: number[] = [];
  let line = 0;
  for (const segment of segments) {
    starts.push(line);
    line += segment.kind === "rows" ? segment.rows.length : segment.count;
  }
  starts.push(line);
  return starts;
}

/** The line at `index` of the flattened tree. */
export function lineAt(segments: readonly Segment[], starts: readonly number[], index: number): Line | null {
  if (index < 0 || index >= (starts[starts.length - 1] ?? 0)) return null;
  let low = 0;
  let high = segments.length - 1;
  while (low < high) {
    const middle = (low + high + 1) >> 1;
    if (starts[middle]! <= index) low = middle; else high = middle - 1;
  }
  const segment = segments[low]!;
  const offset = index - starts[low]!;
  return segment.kind === "rows"
    ? { kind: "row", row: segment.rows[offset]! }
    : { kind: "gap", parent: segment.parent, index: segment.start + offset, depth: segment.depth };
}

/** Whether a row can be expanded. */
export const isContainer = (row: StructureRow) =>
  row.childCount > 0 && (row.kind === "dictionary" || row.kind === "array" || row.kind === "element");

/**
 * Tree's data for one view of one document: pages of rows read from the
 * core at one revision, which rows are expanded and selected, and the
 * filter. Nothing here edits the document.
 */
export function useStructureTree(documentId: string, onStatus: (message: string) => void) {
  const [state, setState] = useState<StructureState | null>(null);
  const [failure, setFailure] = useState<string | null>(null);
  const [children, setChildren] = useState<Map<number, Children>>(() => new Map());
  const [expanded, setExpanded] = useState<Set<number>>(() => new Set());
  const [selected, setSelected] = useState<StructureRow | null>(null);
  const [filter, setFilter] = useState("");
  const [filtered, setFiltered] = useState<StructureFilterResult | null>(null);
  // Bumped to ask the view to scroll the selected row into sight.
  const [scrollRequest, setScrollRequest] = useState(0);
  const parents = useRef(new Map<number, number | null>());
  const rowsById = useRef(new Map<number, StructureRow>());
  const loading = useRef(new Set<string>());
  const revisionRef = useRef<string | null>(null);
  const childrenRef = useRef(children);
  childrenRef.current = children;
  const expandedRef = useRef(expanded);
  expandedRef.current = expanded;
  const selectedRef = useRef(selected);
  selectedRef.current = selected;

  const remember = (rows: readonly StructureRow[], parent: number | null) => {
    for (const row of rows) {
      rowsById.current.set(row.id, row);
      parents.current.set(row.id, parent);
    }
  };

  /** Loads one page of a parent's children at the current revision. */
  const loadPage = useCallback(async (parent: number | null, page: number): Promise<StructureRow[] | null> => {
    const at = revisionRef.current;
    if (at === null) return null;
    const key = parent ?? TOP;
    const cached = childrenRef.current.get(key)?.pages.get(page);
    if (cached) return cached;
    const marker = `${at}:${key}:${page}`;
    if (loading.current.has(marker)) return null;
    loading.current.add(marker);
    try {
      const result = await command<StructurePage>("structure.children", documentId, {
        expectedRevision: at, ...(parent === null ? {} : { parent }), offset: page * PAGE_ROWS, limit: PAGE_ROWS,
      });
      if (revisionRef.current !== at) return null;
      remember(result.rows, parent);
      const next = new Map(childrenRef.current);
      const entry = next.get(key);
      const pages = new Map(entry?.pages ?? []);
      pages.set(page, result.rows);
      next.set(key, { total: result.total, pages });
      childrenRef.current = next;
      setChildren(next);
      return result.rows;
    } catch (error: unknown) {
      // A newer revision is on its way; anything else is worth saying.
      if (revisionRef.current === at) onStatus(error instanceof Error ? error.message : "Could not read the tree");
      return null;
    } finally {
      loading.current.delete(marker);
    }
  }, [documentId, onStatus]);

  /** The steps from the top to a loaded row, for finding it again at a later revision. */
  const pathOf = (id: number): StructurePathStep[] | null => {
    const steps: StructurePathStep[] = [];
    let current: number | null = id;
    let guard = 0;
    while (current !== null && guard++ <= 1_001) {
      const row = rowsById.current.get(current);
      if (!row) return null;
      const parent: number | null = parents.current.get(current) ?? null;
      const parentRow = parent === null ? null : rowsById.current.get(parent);
      const siblings = parent === null ? childrenRef.current.get(TOP)?.total ?? 0 : parentRow?.childCount ?? 0;
      steps.push({
        index: row.index,
        ...(parentRow?.kind === "dictionary" && row.key !== undefined ? { key: row.key } : {}),
        ...((row.kind === "element" || row.kind === "attribute") && row.key !== undefined ? { name: row.key } : {}),
        siblings,
      });
      current = parent;
    }
    return steps.reverse();
  };

  /** Expands a row's ancestors, loading their pages, and selects it. */
  const revealAncestry = useCallback(async (ancestry: readonly StructureRow[]) => {
    const target = ancestry[ancestry.length - 1];
    if (!target) return;
    let parent: number | null = null;
    for (const row of ancestry) {
      const rows = await loadPage(parent, Math.floor(row.index / PAGE_ROWS));
      if (rows === null && !childrenRef.current.get(parent ?? TOP)?.pages.has(Math.floor(row.index / PAGE_ROWS))) return;
      parent = row.id;
    }
    const ancestors = ancestry.slice(0, -1).map((row) => row.id);
    if (ancestors.some((id) => !expandedRef.current.has(id))) {
      const next = new Set(expandedRef.current);
      for (const id of ancestors) next.add(id);
      expandedRef.current = next;
      setExpanded(next);
    }
    setSelected(rowsById.current.get(target.id) ?? target);
    setScrollRequest((value) => value + 1);
  }, [loadPage]);

  /** Selects the innermost row at a document byte, expanding what is above it. */
  const revealByte = useCallback(async (byte: string) => {
    const at = revisionRef.current;
    if (at === null) return;
    try {
      const location = await command<StructureLocation>("structure.locate", documentId, {
        expectedRevision: at, byteOffset: byte,
      });
      if (revisionRef.current !== at) return;
      // Outside every row (before the root, say): start on the first row.
      const first = childrenRef.current.get(TOP)?.pages.get(0)?.[0];
      await revealAncestry(location.ancestry.length > 0 ? location.ancestry : first ? [first] : []);
    } catch {
      // A newer revision replaces this request.
    }
  }, [documentId, revealAncestry]);

  /**
   * Reads the tree at the document's revision. After a Raw edit, expanded
   * rows and the selection are found again by path; one that is not certain
   * collapses, and the selection falls back to the row at `fallbackByte`.
   */
  const refresh = useCallback(async (fallbackByte: () => Promise<string | null>, selectByte: string | null = null) => {
    const keptExpanded = [...expandedRef.current].map((id) => pathOf(id)).filter((path) => path !== null);
    // A Tree edit in this view names the row to select; otherwise the selection is found again.
    const keptSelection = selectByte === null && selectedRef.current ? pathOf(selectedRef.current.id) : null;
    const fromRevision = revisionRef.current;
    let next: StructureState;
    try {
      next = await command<StructureState>("structure.state", documentId, {});
    } catch (error: unknown) {
      setFailure(error instanceof Error ? error.message : "Tree is unavailable");
      return null;
    }
    revisionRef.current = next.revision;
    loading.current.clear();
    parents.current = new Map();
    rowsById.current = new Map();
    const empty = new Map<number, Children>();
    childrenRef.current = empty;
    setChildren(empty);
    expandedRef.current = new Set();
    setExpanded(new Set());
    setSelected(null);
    setFiltered(null);
    setFailure(null);
    setState(next);
    if (!next.available) return next;
    await loadPage(null, 0);
    const paths = keptSelection ? [...keptExpanded, keptSelection] : keptExpanded;
    if (paths.length > 0) {
      try {
        // Tree edits since `fromRevision` (in any view) say exactly where rows went.
        const found = await command<StructureResolveResult>("structure.resolve", documentId, {
          expectedRevision: next.revision, paths, ...(fromRevision ? { fromRevision } : {}),
        });
        if (revisionRef.current !== next.revision) return next;
        const rows = found.rows.slice(0, keptExpanded.length).filter((row): row is StructureRow => row !== null);
        // A row is shown expanded only when every row above it is too.
        const ids = new Set(rows.filter(isContainer).map((row) => row.id));
        expandedRef.current = ids;
        setExpanded(ids);
        const selection = keptSelection ? found.rows[found.rows.length - 1] : null;
        if (selectByte !== null) { await revealByte(selectByte); return next; }
        if (selection) { await revealByte(selection.startByte); return next; }
      } catch {
        // Fall through to the row at the caret.
      }
    }
    const byte = selectByte ?? await fallbackByte();
    if (byte !== null) await revealByte(byte);
    return next;
  }, [documentId, loadPage, revealByte]);

  // Expanded rows found again by path need their pages: load each one's first page.
  useEffect(() => {
    for (const id of expanded) {
      if (!children.has(id)) void loadPage(id, 0);
    }
  }, [children, expanded, loadPage]);

  const segments = useMemo(
    () => flattenTree(children, expanded, children.get(TOP)?.total ?? 0),
    [children, expanded],
  );
  const starts = useMemo(() => segmentStarts(segments), [segments]);
  const lineCount = starts[starts.length - 1] ?? 0;

  /** The line a loaded row is on, or -1. */
  const lineOf = useCallback((id: number) => {
    for (let index = 0; index < segments.length; index += 1) {
      const segment = segments[index]!;
      if (segment.kind !== "rows") continue;
      const offset = segment.rows.findIndex((row) => row.id === id);
      if (offset >= 0) return starts[index]! + offset;
    }
    return -1;
  }, [segments, starts]);

  const toggle = useCallback((row: StructureRow, open?: boolean) => {
    if (!isContainer(row)) return;
    const next = new Set(expandedRef.current);
    const shouldOpen = open ?? !next.has(row.id);
    if (shouldOpen) next.add(row.id); else next.delete(row.id);
    expandedRef.current = next;
    setExpanded(next);
    if (shouldOpen) void loadPage(row.id, 0);
  }, [loadPage]);

  // The filter runs in the core over every row, not only the loaded ones.
  useEffect(() => {
    const query = filter.trim();
    const at = state?.revision;
    if (!query || !at || !state?.available) { setFiltered(null); return; }
    const timeout = window.setTimeout(() => {
      void command<StructureFilterResult>("structure.filter", documentId, { expectedRevision: at, query })
        .then((result) => {
          if (revisionRef.current !== at) return;
          for (const row of result.rows) rowsById.current.set(row.id, row);
          setFiltered(result);
        })
        .catch(() => undefined);
    }, 120);
    return () => window.clearTimeout(timeout);
  }, [documentId, filter, state]);

  return {
    state, failure, segments, starts, lineCount, expanded, selected, setSelected, filter, setFilter, filtered,
    scrollRequest, refresh, loadPage, toggle, lineOf, revealByte, revealAncestry,
    parentOf: (id: number) => parents.current.get(id) ?? null,
    rowById: (id: number) => rowsById.current.get(id) ?? null,
    revision: () => revisionRef.current,
  };
}
