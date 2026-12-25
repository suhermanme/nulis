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
export function segmentStarts(segments: readonly Segment[]): number[] {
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

/** The line a loaded row is on in a flattened tree, or -1. */
function lineIn(segments: readonly Segment[], starts: readonly number[], id: number): number {
  for (let index = 0; index < segments.length; index += 1) {
    const segment = segments[index]!;
    if (segment.kind !== "rows") continue;
    const offset = segment.rows.findIndex((row) => row.id === id);
    if (offset >= 0) return starts[index]! + offset;
  }
  return -1;
}

/**
 * Rows read at one revision. Row IDs mean something only at their own
 * revision, so rows of two revisions never mix: a refresh reads the new
 * revision into a store of its own, and the view switches to it at once.
 */
interface Store {
  revision: string | null;
  children: Map<number, Children>;
  parents: Map<number, number | null>;
  rowsById: Map<number, StructureRow>;
  /** Pages being read: a second caller waits for the same request. */
  loading: Map<string, Promise<StructureRow[] | null>>;
}

const emptyStore = (revision: string | null): Store => ({
  revision, children: new Map(), parents: new Map(), rowsById: new Map(), loading: new Map(),
});

/** The row at the top of the view, kept in place when the tree is read again. */
export interface StructureAnchor {
  id: number;
  /** How far the row is scrolled past the top of the view, in pixels. */
  offset: number;
  /** How many rows the view shows. */
  rows: number;
  /** The view's scroll position then: if it differs at the switch, the user scrolled, and that is kept. */
  scrollTop: number;
}

/** Where the view goes after a refresh: the anchor's new row, at the same offset. */
export interface StructurePlacement {
  anchor: number | null;
  offset: number;
  /** The scroll position when the refresh began, or null when there was no view yet. */
  scrollTop: number | null;
}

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
  // Set when a refresh switches to a new revision: where the view should be.
  const [placement, setPlacement] = useState<StructurePlacement | null>(null);
  // The rows on show, and the store a refresh is filling (null when none is).
  const live = useRef<Store>(emptyStore(null));
  const staged = useRef<Store | null>(null);
  // Each refresh takes a number; only the newest may switch the view.
  const refreshes = useRef(0);
  const expandedRef = useRef(expanded);
  expandedRef.current = expanded;
  const selectedRef = useRef(selected);
  selectedRef.current = selected;

  /** Reads one page of a parent's children into a store, at the store's revision. */
  const readPage = useCallback((store: Store, parent: number | null, page: number): Promise<StructureRow[] | null> => {
    const at = store.revision;
    if (at === null) return Promise.resolve(null);
    const key = parent ?? TOP;
    const cached = store.children.get(key)?.pages.get(page);
    if (cached) return Promise.resolve(cached);
    // Each store has its own map, so a request of an older revision can
    // neither answer for nor remove one of a newer revision.
    const marker = `${key}:${page}`;
    const running = store.loading.get(marker);
    if (running) return running;
    // The request compares itself with the map's entry when it ends.
    const own: { request?: Promise<StructureRow[] | null> } = {};
    const request = own.request = (async () => {
      try {
        const result = await command<StructurePage>("structure.children", documentId, {
          expectedRevision: at, ...(parent === null ? {} : { parent }), offset: page * PAGE_ROWS, limit: PAGE_ROWS,
        });
        // A newer revision replaced this store before the page arrived.
        if (store !== live.current && store !== staged.current) return null;
        for (const row of result.rows) {
          store.rowsById.set(row.id, row);
          store.parents.set(row.id, parent);
        }
        const next = new Map(store.children);
        const pages = new Map(next.get(key)?.pages ?? []);
        pages.set(page, result.rows);
        next.set(key, { total: result.total, pages });
        store.children = next;
        if (store === live.current) setChildren(next);
        return result.rows;
      } catch (error: unknown) {
        // A newer revision is on its way; anything else is worth saying.
        if (store === live.current && staged.current === null) {
          onStatus(error instanceof Error ? error.message : "Could not read the tree");
        }
        return null;
      } finally {
        if (store.loading.get(marker) === own.request) store.loading.delete(marker);
      }
    })();
    store.loading.set(marker, request);
    return request;
  }, [documentId, onStatus]);

  /** Loads one page of a parent's children at the revision on show. */
  const loadPage = useCallback(
    (parent: number | null, page: number) => readPage(live.current, parent, page),
    [readPage],
  );

  /** Loads the pages that hold each row of an ancestry, top down. False if one could not be read. */
  const loadAncestry = useCallback(async (store: Store, ancestry: readonly StructureRow[]) => {
    let parent: number | null = null;
    for (const row of ancestry) {
      const page = Math.floor(row.index / PAGE_ROWS);
      await readPage(store, parent, page);
      if (!store.children.get(parent ?? TOP)?.pages.has(page)) return false;
      parent = row.id;
    }
    return true;
  }, [readPage]);

  /** The rows from the top down to the innermost row at a byte, at a store's revision. */
  const locate = useCallback(async (store: Store, byte: string) => {
    try {
      const location = await command<StructureLocation>("structure.locate", documentId, {
        expectedRevision: store.revision, byteOffset: byte,
      });
      return location.ancestry;
    } catch {
      return null;
    }
  }, [documentId]);

  /** The steps from the top to a row on show, for finding it again at a later revision. */
  const pathOf = (id: number): StructurePathStep[] | null => {
    const { rowsById, parents, children: pages } = live.current;
    const steps: StructurePathStep[] = [];
    let current: number | null = id;
    let guard = 0;
    while (current !== null && guard++ <= 1_001) {
      const row = rowsById.get(current);
      if (!row) return null;
      const parent: number | null = parents.get(current) ?? null;
      const parentRow = parent === null ? null : rowsById.get(parent);
      const siblings = parent === null ? pages.get(TOP)?.total ?? 0 : parentRow?.childCount ?? 0;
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
    const store = live.current;
    if (!await loadAncestry(store, ancestry) || store !== live.current) return;
    const ancestors = ancestry.slice(0, -1).map((row) => row.id);
    if (ancestors.some((id) => !expandedRef.current.has(id))) {
      const next = new Set(expandedRef.current);
      for (const id of ancestors) next.add(id);
      expandedRef.current = next;
      setExpanded(next);
    }
    setSelected(store.rowsById.get(target.id) ?? target);
    setScrollRequest((value) => value + 1);
  }, [loadAncestry]);

  /** Selects the innermost row at a document byte, expanding what is above it. */
  const revealByte = useCallback(async (byte: string) => {
    const store = live.current;
    if (store.revision === null) return;
    const ancestry = await locate(store, byte);
    if (ancestry === null || store !== live.current) return;
    // Outside every row (before the root, say): start on the first row.
    const first = store.children.get(TOP)?.pages.get(0)?.[0];
    await revealAncestry(ancestry.length > 0 ? ancestry : first ? [first] : []);
  }, [locate, revealAncestry]);

  /**
   * Reads the tree at the document's revision, then switches to it at once:
   * until then the rows of the old revision stay on show, and requests keep
   * naming the old revision, so the core refuses them rather than act on a
   * different row. Expanded rows, the selection and `anchor` are found again
   * by path, following Tree edits since the old revision; one that is not
   * certain collapses, and the selection falls back to the row at
   * `fallbackByte`. A newer refresh replaces one still running. Resolves
   * with null when a newer refresh took over or the state could not be read.
   */
  const refresh = useCallback(async (
    fallbackByte: () => Promise<string | null>, selectByte: string | null = null, anchor: StructureAnchor | null = null,
  ): Promise<StructureState | null> => {
    const token = ++refreshes.current;
    const stale = () => token !== refreshes.current;
    // What the user sees and chooses meanwhile acts on the old rows.
    const shownSelection = selectedRef.current;
    const shownExpanded = expandedRef.current;
    const keptExpanded = [...expandedRef.current].map((id) => pathOf(id)).filter((path) => path !== null);
    // A Tree edit in this view names the row to select; otherwise the selection is found again.
    const keptSelection = selectByte === null && selectedRef.current ? pathOf(selectedRef.current.id) : null;
    const keptAnchor = anchor ? pathOf(anchor.id) : null;
    const fromRevision = live.current.revision;
    let next: StructureState;
    try {
      next = await command<StructureState>("structure.state", documentId, {});
    } catch (error: unknown) {
      if (!stale()) setFailure(error instanceof Error ? error.message : "Tree is unavailable");
      return null;
    }
    if (stale()) return null;
    const store = emptyStore(next.revision);
    const show = (ids: Set<number>, selection: StructureRow | null, place: StructurePlacement | null) => {
      staged.current = null;
      live.current = store;
      setChildren(store.children);
      expandedRef.current = ids;
      setExpanded(ids);
      setSelected(selection);
      // Filter results name rows of the old revision; the filter runs again.
      setFiltered(null);
      setFailure(null);
      setState(next);
      setPlacement(place);
    };
    if (!next.available) { show(new Set(), null, null); return next; }
    staged.current = store;

    await readPage(store, null, 0);
    if (stale()) return null;
    const ids = new Set<number>();
    let selectionRow: StructureRow | null = null;
    let anchorRow: StructureRow | null = null;
    const paths = [...keptExpanded, ...(keptSelection ? [keptSelection] : []), ...(keptAnchor ? [keptAnchor] : [])];
    if (paths.length > 0) {
      try {
        // Tree edits since `fromRevision` (in any view) say exactly where rows went.
        const found = await command<StructureResolveResult>("structure.resolve", documentId, {
          expectedRevision: next.revision, paths, ...(fromRevision ? { fromRevision } : {}),
        });
        if (stale()) return null;
        const expandedRows = found.rows.slice(0, keptExpanded.length);
        // The page that holds each expanded row, so lines are counted right
        // above and below the view. Edits keep a row under its parent, so
        // a parent's path is its old path less the last step.
        const byPath = new Map(keptExpanded.map((path, at) => [JSON.stringify(path.map((step) => step.index)), expandedRows[at]]));
        const pages: Promise<unknown>[] = [];
        for (const [at, row] of expandedRows.entries()) {
          if (!row || !isContainer(row)) continue;
          ids.add(row.id);
          const path = keptExpanded[at]!;
          const parent = path.length === 1 ? null : byPath.get(JSON.stringify(path.slice(0, -1).map((step) => step.index)));
          if (parent === undefined) continue;
          if (parent !== null) pages.push(readPage(store, parent.id, 0));
          pages.push(readPage(store, parent?.id ?? null, Math.floor(row.index / PAGE_ROWS)));
        }
        await Promise.all(pages);
        if (stale()) return null;
        let at = keptExpanded.length;
        if (keptSelection) selectionRow = found.rows[at++] ?? null;
        if (keptAnchor) anchorRow = found.rows[at] ?? null;
      } catch {
        // Nothing is certain: everything collapses, and the row at the caret is selected.
      }
    }

    // The row to select, with every row above it expanded.
    const byte = selectByte ?? selectionRow?.startByte ?? await fallbackByte();
    if (stale()) return null;
    let selection: StructureRow | null = null;
    const located = byte === null ? [] : await locate(store, byte);
    if (stale()) return null;
    const first = store.children.get(TOP)?.pages.get(0)?.[0];
    const ancestry = located && located.length > 0 ? located : first ? [first] : [];
    const target = ancestry[ancestry.length - 1];
    if (target && await loadAncestry(store, ancestry)) {
      for (const row of ancestry.slice(0, -1)) ids.add(row.id);
      selection = store.rowsById.get(target.id) ?? target;
    }
    if (stale()) return null;

    // The row that was at the top of the view, if it is still on show.
    let anchorId: number | null = null;
    if (anchorRow) {
      const anchorAncestry = await locate(store, anchorRow.startByte);
      if (stale()) return null;
      if (anchorAncestry?.[anchorAncestry.length - 1]?.id === anchorRow.id
        && anchorAncestry.slice(0, -1).every((row) => ids.has(row.id))
        && await loadAncestry(store, anchorAncestry)) anchorId = anchorRow.id;
      if (stale()) return null;
    }

    // The pages the view will show, so it switches once, with no blank rows.
    const focus = anchorId ?? selection?.id ?? null;
    const viewRows = anchor?.rows ?? 40;
    for (let round = 0; round < 8; round += 1) {
      const segments = flattenTree(store.children, ids, store.children.get(TOP)?.total ?? 0);
      const starts = segmentStarts(segments);
      const line = focus === null ? 0 : Math.max(0, lineIn(segments, starts, focus));
      const from = Math.max(0, line - viewRows);
      const to = line + 2 * viewRows;
      const wanted: Promise<unknown>[] = [];
      for (const [index, segment] of segments.entries()) {
        if (segment.kind !== "gap") continue;
        const begin = Math.max(starts[index]!, from);
        const end = Math.min(starts[index + 1]!, to);
        if (begin >= end) continue;
        const firstPage = Math.floor((segment.start + begin - starts[index]!) / PAGE_ROWS);
        const lastPage = Math.floor((segment.start + end - 1 - starts[index]!) / PAGE_ROWS);
        for (let page = firstPage; page <= lastPage; page += 1) wanted.push(readPage(store, segment.parent, page));
      }
      if (wanted.length === 0) break;
      await Promise.all(wanted);
      if (stale()) return null;
    }

    // The user chose another row, or expanded or collapsed one, while this
    // ran: read again from that, so their choice is what the switch keeps.
    if (selectedRef.current !== shownSelection || expandedRef.current !== shownExpanded) {
      return refreshRef.current(fallbackByte, null, anchor);
    }
    show(ids, selection, { anchor: anchorId, offset: anchor?.offset ?? 0, scrollTop: anchor?.scrollTop ?? null });
    return next;
  }, [documentId, loadAncestry, locate, readPage]);

  const refreshRef = useRef(refresh);
  refreshRef.current = refresh;

  // Expanded rows need their pages: load each one's first page.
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
  const lineOf = useCallback((id: number) => lineIn(segments, starts, id), [segments, starts]);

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
          const store = live.current;
          if (store.revision !== at) return;
          for (const row of result.rows) store.rowsById.set(row.id, row);
          setFiltered(result);
        })
        .catch(() => undefined);
    }, 120);
    return () => window.clearTimeout(timeout);
  }, [documentId, filter, state]);

  return {
    state, failure, segments, starts, lineCount, expanded, selected, setSelected, filter, setFilter, filtered,
    scrollRequest, placement, refresh, loadPage, toggle, lineOf, revealByte, revealAncestry,
    parentOf: (id: number) => live.current.parents.get(id) ?? null,
    rowById: (id: number) => live.current.rowsById.get(id) ?? null,
    /** The revision of the rows on show: requests that name a row send this one. */
    revision: () => live.current.revision,
  };
}
