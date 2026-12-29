// @vitest-environment jsdom
import "@testing-library/jest-dom/vitest";
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { useState } from "react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type { DocumentSummary, ExecuteCommandRequest, StructureEdit, StructurePathStep, StructureRow } from "./contracts";
import { executeCommand, getViewport } from "./ipc";
import { StructureView } from "./StructureView";
import { writeText } from "@tauri-apps/plugin-clipboard-manager";

vi.mock("./ipc", () => ({ executeCommand: vi.fn(), getViewport: vi.fn() }));
vi.mock("@tauri-apps/plugin-clipboard-manager", () => ({ writeText: vi.fn().mockResolvedValue(undefined) }));

/** A value in the fake core's property list. */
type Value =
  | { kind: "dictionary"; entries: [string, Value][] }
  | { kind: "array"; items: Value[] }
  | { kind: "string" | "integer" | "boolean"; value: string }
  /** An XML row as the core sends it, with its children (attributes first). */
  | { kind: "node"; row: Pick<StructureRow, "kind"> & Partial<Pick<StructureRow, "key" | "value" | "readOnly" | "preserve">>; children: Value[] };

interface FakeNode { row: StructureRow; parent: number | null; children: number[] }

/** How a Tree edit moved rows: paths read before it, mapped to after it (null: the row is gone). */
type PathMap = (path: StructurePathStep[]) => StructurePathStep[] | null;
interface FakeMove { from: number; to: number; map: PathMap }
interface FakeStep { before: Value; after: Value; forward: PathMap; inverse: PathMap }

const clone = (value: Value): Value => structuredClone(value);
const childrenOf = (value: Value): Value[] => value.kind === "dictionary" ? value.entries.map(([, child]) => child)
  : value.kind === "array" ? value.items : value.kind === "node" ? value.children : [];

/** A row move inside the container at `parent` (child indexes): what the core's remap does. */
function remap(parent: number[], change: { insert: number } | { remove: number } | { swap: [number, number] }): PathMap {
  return (path) => {
    // A path starts with the top value's own step.
    const depth = parent.length + 1;
    if (path.length <= depth || parent.some((index, at) => path[at + 1]!.index !== index)) return path;
    const step = { ...path[depth]! };
    if ("insert" in change) {
      if (step.index >= change.insert) step.index += 1;
      step.siblings += 1;
    } else if ("remove" in change) {
      if (step.index === change.remove) return null;
      if (step.index > change.remove) step.index -= 1;
      step.siblings -= 1;
    } else {
      const [a, b] = change.swap;
      if (step.index === a) step.index = b; else if (step.index === b) step.index = a;
    }
    return [...path.slice(0, depth), step, ...path.slice(depth + 1)];
  };
}

/** A small stand-in for the core: rows in pre-order, ids valid for one revision. */
class FakeCore {
  revision = 0;
  available = true;
  kind: "plist" | "xml" | "bplist" = "plist";
  nodes: FakeNode[] = [];
  roots: number[] = [];
  value: Value = { kind: "array", items: [] };
  moves: FakeMove[] = [];
  undoSteps: FakeStep[] = [];
  redoSteps: FakeStep[] = [];
  edits: StructureEdit[] = [];
  readOnly = false;
  copyLimit = 1_048_576;
  /** Milliseconds before an answer, per request: a slow core, as IPC can be. */
  delay: (request: ExecuteCommandRequest) => number = () => 0;

  load(value: Value, revision: number) {
    this.revision = revision;
    this.value = clone(value);
    this.nodes = [];
    let byte = 0;
    const stack: { value: Value; key?: string; parent: number | null; depth: number; index: number }[] = [
      { value, parent: null, depth: 0, index: 0 },
    ];
    this.roots = [];
    while (stack.length > 0) {
      const { value: current, key, parent, depth, index } = stack.pop()!;
      const id = this.nodes.length;
      const childValues: [string | undefined, Value][] = current.kind === "dictionary" ? current.entries
        : current.kind === "array" ? current.items.map((item) => [undefined, item])
        : current.kind === "node" ? current.children.map((child) => [child.kind === "node" ? child.row.key : undefined, child]) : [];
      const start = byte;
      byte += 10;
      this.nodes.push({
        parent, children: [],
        row: current.kind === "node" ? {
          id, depth, index, childCount: childValues.length, ...current.row,
          startByte: String(start), endByte: String(start + 5),
        } : {
          id, kind: current.kind, depth, index, childCount: childValues.length, key,
          // As the core does: a row holds at most 200 characters of its value.
          value: "value" in current ? current.value.slice(0, 200) : undefined,
          ...("value" in current && current.value.length > 200 ? { valueTruncated: true } : {}),
          startByte: String(start), endByte: String(start + 5),
        },
      });
      if (parent === null) this.roots.push(id); else this.nodes[parent]!.children.push(id);
      for (let child = childValues.length - 1; child >= 0; child -= 1) {
        const [childKey, childValue] = childValues[child]!;
        stack.push({ value: childValue, key: childKey, parent: id, depth: depth + 1, index: child });
      }
    }
    // Spans: a parent runs to the end of its last descendant.
    for (let id = this.nodes.length - 1; id >= 0; id -= 1) {
      const node = this.nodes[id]!;
      const last = node.children.at(-1);
      if (last !== undefined) node.row.endByte = this.nodes[last]!.row.endByte;
    }
  }

  check(expected: unknown) {
    if (String(expected) !== String(this.revision)) throw new Error("stale revision");
  }

  pathOf(id: number): number[] {
    const path: number[] = [];
    for (let at: number | null = id; at !== null && this.nodes[at]!.parent !== null; at = this.nodes[at]!.parent) {
      path.unshift(this.nodes[at]!.row.index);
    }
    return path;
  }

  rowAt(path: number[]): StructureRow {
    let id = this.roots[0]!;
    for (const index of path) id = this.nodes[id]!.children[index]!;
    return this.nodes[id]!.row;
  }

  /** Loads the next revision and records how rows moved, as the core does for a Tree edit. */
  commit(value: Value, map: PathMap) {
    const from = this.revision;
    this.load(value, from + 1);
    this.moves.push({ from, to: this.revision, map });
  }

  undo() {
    const step = this.undoSteps.pop()!;
    this.redoSteps.push(step);
    this.commit(step.before, step.inverse);
  }

  redo() {
    const step = this.redoSteps.pop()!;
    this.undoSteps.push(step);
    this.commit(step.after, step.forward);
  }

  /** A small planner over the fake's values: enough to move rows the way the core does. */
  edit(edit: StructureEdit): unknown {
    if (this.readOnly) throw new Error("The document is read-only");
    this.edits.push(edit);
    const path = this.pathOf(edit.row);
    const before = clone(this.value);
    const after = clone(this.value);
    let target: Value = after;
    for (const index of path) target = childrenOf(target)[index]!;
    const parentPath = path.slice(0, -1);
    let parent: Value = after;
    for (const index of parentPath) parent = childrenOf(parent)[index]!;
    const at = path.at(-1) ?? 0;
    const entries = parent.kind === "dictionary" ? parent.entries : null;
    const items = parent.kind === "array" ? parent.items : null;
    const insert = (index: number, key: string, value: Value) => {
      if (entries) entries.splice(index, 0, [key, value]); else items?.splice(index, 0, value);
    };
    let map: PathMap = (same) => same;
    let select = path;
    switch (edit.action) {
      case "setValue":
        if (target.kind === "node") { target.row.value = edit.value; break; }
        if (target.kind === "integer" && !/^-?\d+$/.test(edit.value)) {
          throw new Error(`<integer> must hold a whole number, not "${edit.value}"`);
        }
        if ("value" in target) target.value = edit.value;
        break;
      case "setKey":
        if (entries?.some(([key], index) => key === edit.key && index !== at)) throw new Error(`The key “${edit.key}” is already used here`);
        if (entries) entries[at]![0] = edit.key;
        break;
      case "changeType":
        if (!edit.confirm && "value" in target && edit.to === "integer" && !/^-?\d+$/.test(target.value)) {
          return { confirm: `Changing “${entries?.[at]?.[0] ?? at}” to Integer replaces its value with 0.` };
        }
        Object.assign(target, { kind: edit.to, value: edit.to === "integer" && "value" in target && !/^-?\d+$/.test(target.value) ? "0" : "value" in target ? target.value : "" });
        break;
      case "add": {
        const fresh: Value = { kind: "string", value: edit.value ?? "" };
        if (edit.inside) {
          const inside = childrenOf(target).length;
          if (target.kind === "dictionary") target.entries.push([edit.key ?? "New item", fresh]); else if (target.kind === "array") target.items.push(fresh);
          map = remap(path, { insert: inside });
          select = [...path, inside];
        } else {
          insert(at + 1, edit.key ?? "New item", fresh);
          map = remap(parentPath, { insert: at + 1 });
          select = [...parentPath, at + 1];
        }
        break;
      }
      case "delete": {
        if (path.length === 0) throw new Error("The top value can't be deleted");
        if (entries) entries.splice(at, 1); else items?.splice(at, 1);
        map = remap(parentPath, { remove: at });
        const left = childrenOf(parent).length;
        select = left === 0 ? parentPath : [...parentPath, Math.min(at, left - 1)];
        break;
      }
      case "duplicate": {
        const key = entries ? `${entries[at]![0]} copy` : "";
        insert(at + 1, key, clone(target));
        map = remap(parentPath, { insert: at + 1 });
        select = [...parentPath, at + 1];
        break;
      }
      case "move": {
        const to = edit.direction === "up" ? at - 1 : at + 1;
        const list: unknown[] = entries ?? items ?? [];
        if (to < 0 || to >= list.length) throw new Error("There is nothing to swap with");
        [list[at], list[to]] = [list[to], list[at]];
        map = remap(parentPath, { swap: [at, to] });
        select = [...parentPath, to];
        break;
      }
    }
    if (JSON.stringify(after) === JSON.stringify(before)) return {};
    const inverse: PathMap = edit.action === "add" || edit.action === "duplicate"
      ? remap(edit.action === "add" && edit.inside ? path : parentPath, { remove: select.at(-1)! })
      : edit.action === "delete" ? remap(parentPath, { insert: at })
      : edit.action === "move" ? map : (same) => same;
    this.undoSteps.push({ before, after: clone(after), forward: map, inverse });
    this.redoSteps = [];
    this.commit(after, map);
    return { document: { ...summary(String(this.revision)), dirty: true }, selectByte: this.rowAt(select).startByte };
  }

  handle(request: ExecuteCommandRequest): unknown {
    const args = request.arguments as Record<string, unknown>;
    switch (request.id) {
      case "structure.state":
        return this.available
          ? { revision: String(this.revision), kind: this.kind, available: true, rootCount: this.roots.length, rowCount: this.nodes.length }
          : { revision: String(this.revision), kind: this.kind, available: false, reason: "line 2: expected a value", problemByte: "12", rootCount: 0, rowCount: 0 };
      case "structure.children": {
        this.check(args.expectedRevision);
        const ids = args.parent === undefined ? this.roots : this.nodes[args.parent as number]!.children;
        const offset = args.offset as number;
        return { revision: String(this.revision), total: ids.length,
          rows: ids.slice(offset, offset + (args.limit as number)).map((id) => this.nodes[id]!.row) };
      }
      case "structure.locate": {
        this.check(args.expectedRevision);
        const byte = Number(args.byteOffset);
        let found: number | null = null;
        for (const node of this.nodes) {
          if (Number(node.row.startByte) <= byte && byte < Number(node.row.endByte)) found = node.row.id;
        }
        const ancestry: StructureRow[] = [];
        for (let id = found; id !== null; id = this.nodes[id]!.parent) ancestry.unshift(this.nodes[id]!.row);
        return { revision: String(this.revision), ancestry };
      }
      case "structure.filter": {
        this.check(args.expectedRevision);
        const query = String(args.query).toLowerCase();
        const matched = this.nodes.filter(({ row }) => (row.key ?? "").toLowerCase().includes(query)
          || (row.value ?? "").toLowerCase().includes(query)).map(({ row }) => row.id);
        const keep = new Set<number>();
        for (const id of matched) for (let at: number | null = id; at !== null; at = this.nodes[at]!.parent) keep.add(at);
        return { revision: String(this.revision), matched, truncated: false,
          rows: [...keep].sort((a, b) => a - b).map((id) => this.nodes[id]!.row) };
      }
      case "structure.edit":
        this.check(args.expectedRevision);
        return this.edit(args.edit as StructureEdit);
      case "structure.resolve": {
        this.check(args.expectedRevision);
        // Tree edits since `fromRevision` say where rows went.
        const chain = args.fromRevision === undefined ? [] : this.moves.filter((move) => move.from >= Number(args.fromRevision));
        const rows = (args.paths as StructurePathStep[][]).map((original) => {
          let path: StructurePathStep[] | null = original;
          for (const move of chain) if (path) path = move.map(path);
          if (!path) return null;
          let ids = this.roots;
          let found: StructureRow | null = null;
          for (const step of path) {
            const id = step.key !== undefined
              ? ids.find((candidate) => this.nodes[candidate]!.row.key === step.key)
              : ids.length === step.siblings ? ids[step.index] : undefined;
            if (id === undefined) return null;
            found = this.nodes[id]!.row;
            ids = this.nodes[id]!.children;
          }
          return found;
        });
        return { revision: String(this.revision), rows };
      }
      case "structure.details": {
        this.check(args.expectedRevision);
        const steps: string[] = [];
        for (let id: number | null = args.row as number; id !== null && this.nodes[id]!.parent !== null; id = this.nodes[id]!.parent) {
          const row = this.nodes[id]!.row;
          steps.unshift(row.key ?? String(row.index));
        }
        let target: Value = this.value;
        for (const index of this.pathOf(args.row as number)) target = childrenOf(target)[index]!;
        const value = "value" in target ? target.value : undefined;
        if (value !== undefined && value.length > this.copyLimit) throw new Error("This value is larger than 1 MiB; edit it in Raw");
        return { revision: String(this.revision), path: `/${steps.join("/")}`, value };
      }
      default:
        throw new Error(`unexpected command ${request.id}`);
    }
  }
}

const SETTINGS: Value = {
  kind: "dictionary",
  entries: [
    ["Name", { kind: "string", value: "Nulis" }],
    ["Plugins", { kind: "dictionary", entries: [["Enabled", { kind: "boolean", value: "true" }]] }],
    ["Sizes", { kind: "array", items: [{ kind: "integer", value: "12" }, { kind: "integer", value: "14" }] }],
  ],
};

let core: FakeCore;
let caret = "0";

const summary = (revision = "0"): DocumentSummary => ({
  documentId: "document-1", name: "Info.plist", byteLen: "200", revision, encoding: "utf8", languageId: "plist",
  capabilities: { structure: { kind: "plist", defaultMode: "tree" } },
} as DocumentSummary);

function renderTree(props: Partial<Parameters<typeof StructureView>[0]> = {}) {
  const handlers = {
    onStatus: vi.fn(), onChooseMode: vi.fn(), onShowInRaw: vi.fn(), onUnavailable: vi.fn(), onPlace: vi.fn(),
  };
  const view = render(<StructureView document={summary()} active {...handlers} {...props} />);
  return { ...view, ...handlers };
}

const grid = () => screen.getByRole("treegrid");
const row = (name: string) => within(grid()).getAllByRole("row").find((item) => item.querySelector(".structure-label")?.textContent === name);
const rowNames = () => within(grid()).getAllByRole("row").map((item) => item.querySelector(".structure-label")?.textContent);
const press = (key: string, init: KeyboardEventInit = {}) => act(() => { fireEvent.keyDown(grid(), { key, ...init }); });

beforeEach(() => {
  core = new FakeCore();
  core.load(SETTINGS, 0);
  caret = "0";
  vi.mocked(executeCommand).mockReset().mockImplementation(async (request: ExecuteCommandRequest) => {
    const wait = core.delay(request);
    if (wait > 0) await new Promise((resolve) => setTimeout(resolve, wait));
    return core.handle(request) as never;
  });
  vi.mocked(getViewport).mockReset().mockImplementation(async () => ({ selections: [{ anchorByte: caret, activeByte: caret }] }) as never);
});

afterEach(() => {
  cleanup();
  vi.clearAllMocks();
});

test("rows form a treegrid with levels, sizes and positions, and the row at the caret is selected", async () => {
  renderTree();
  await waitFor(() => expect(row("Root")).toHaveAttribute("aria-selected", "true"));
  const root = row("Root")!;
  expect(root).toHaveAttribute("aria-level", "1");
  expect(root).toHaveAttribute("aria-expanded", "false");
  expect(root).toHaveTextContent("Dictionary");
  expect(root).toHaveTextContent("3 items");
  expect(grid()).toHaveAttribute("aria-activedescendant", root.id);
  expect(screen.getByText("Key")).toBeInTheDocument();
  expect(screen.getByRole("group", { name: "Tree or Raw" })).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Tree" })).toHaveAttribute("aria-pressed", "true");
});

test("Tree opens on the row at the caret, with the rows above it expanded", async () => {
  caret = "61"; // inside Sizes' second item
  renderTree();
  await waitFor(() => expect(row("1")).toHaveAttribute("aria-selected", "true"));
  expect(rowNames()).toEqual(["Root", "Name", "Plugins", "Sizes", "0", "1"]);
  expect(row("1")).toHaveAttribute("aria-level", "3");
  expect(row("1")).toHaveAttribute("aria-posinset", "2");
  expect(row("1")).toHaveAttribute("aria-setsize", "2");
});

test("the keyboard moves, expands and collapses rows", async () => {
  renderTree();
  await waitFor(() => expect(row("Root")).toHaveAttribute("aria-selected", "true"));
  press("ArrowRight");
  await waitFor(() => expect(rowNames()).toEqual(["Root", "Name", "Plugins", "Sizes"]));
  expect(row("Root")).toHaveAttribute("aria-expanded", "true");
  press("ArrowRight");
  expect(row("Name")).toHaveAttribute("aria-selected", "true");
  press("ArrowDown");
  expect(row("Plugins")).toHaveAttribute("aria-selected", "true");
  press("ArrowRight");
  await waitFor(() => expect(rowNames()).toContain("Enabled"));
  press("ArrowRight");
  expect(row("Enabled")).toHaveAttribute("aria-selected", "true");
  press("ArrowLeft");
  expect(row("Plugins")).toHaveAttribute("aria-selected", "true");
  press("ArrowLeft");
  expect(rowNames()).not.toContain("Enabled");
  press("End");
  expect(row("Sizes")).toHaveAttribute("aria-selected", "true");
  press("Home");
  expect(row("Root")).toHaveAttribute("aria-selected", "true");
});

test("the filter searches every row in the core and Enter shows the match in the tree", async () => {
  renderTree();
  await waitFor(() => expect(row("Root")).toBeDefined());
  fireEvent.change(screen.getByRole("searchbox", { name: "Filter rows" }), { target: { value: "enab" } });
  await waitFor(() => expect(screen.getByRole("status")).toHaveTextContent("1 match"));
  expect(rowNames()).toEqual(["Root", "Plugins", "Enabled"]);
  fireEvent.mouseDown(row("Enabled")!, { button: 0 });
  press("Enter");
  await waitFor(() => expect(row("Enabled")).toHaveAttribute("aria-selected", "true"));
  expect(screen.getByRole("searchbox", { name: "Filter rows" })).toHaveValue("");
  expect(rowNames()).toEqual(["Root", "Name", "Plugins", "Enabled", "Sizes"]);
});

test("the row menu copies a path and a value, and Show in Raw names the row's start", async () => {
  const { onShowInRaw } = renderTree();
  await waitFor(() => expect(row("Root")).toBeDefined());
  press("ArrowRight");
  await waitFor(() => expect(row("Name")).toBeDefined());
  fireEvent.contextMenu(row("Name")!, { clientX: 10, clientY: 10 });
  fireEvent.click(within(screen.getByRole("menu", { name: "Row" })).getByText("Copy Path"));
  await waitFor(() => expect(writeText).toHaveBeenCalledWith("/Name"));
  fireEvent.contextMenu(row("Name")!, { clientX: 10, clientY: 10 });
  fireEvent.click(within(screen.getByRole("menu", { name: "Row" })).getByText("Copy Value"));
  await waitFor(() => expect(writeText).toHaveBeenCalledWith("Nulis"));
  fireEvent.contextMenu(row("Name")!, { clientX: 10, clientY: 10 });
  fireEvent.click(within(screen.getByRole("menu", { name: "Row" })).getByText("Show in Raw"));
  expect(onShowInRaw).toHaveBeenCalledWith(core.nodes[1]!.row.startByte);
});

test("browsing reads rows and never asks the core for an edit", async () => {
  renderTree();
  await waitFor(() => expect(row("Root")).toBeDefined());
  press("ArrowRight");
  press("ArrowDown");
  fireEvent.change(screen.getByRole("searchbox", { name: "Filter rows" }), { target: { value: "nul" } });
  await waitFor(() => expect(screen.getByRole("status")).toBeInTheDocument());
  const ids = vi.mocked(executeCommand).mock.calls.map(([request]) => request.id);
  expect(ids.every((id) => id.startsWith("structure."))).toBe(true);
});

test("a document Tree cannot read when it opens goes to Raw; one that breaks later shows why", async () => {
  core.available = false;
  const first = renderTree();
  await waitFor(() => expect(first.onUnavailable).toHaveBeenCalledWith({ reason: "line 2: expected a value", problemByte: "12" }));
  first.unmount();

  core.available = true;
  const second = renderTree();
  await waitFor(() => expect(row("Root")).toBeDefined());
  core.available = false;
  core.revision = 1;
  second.rerender(<StructureView document={summary("1")} active onStatus={second.onStatus} onChooseMode={second.onChooseMode}
    onShowInRaw={second.onShowInRaw} onUnavailable={second.onUnavailable} />);
  expect(await screen.findByRole("alert")).toHaveTextContent("Tree is unavailable: line 2: expected a value");
  expect(second.onUnavailable).not.toHaveBeenCalled();
  fireEvent.click(within(screen.getByRole("alert")).getByRole("button", { name: "Show in Raw" }));
  expect(second.onShowInRaw).toHaveBeenCalledWith("12");
});

test("after a Raw edit, expanded rows are found again by key, even when an entry above is deleted", async () => {
  const view = renderTree();
  await waitFor(() => expect(row("Root")).toBeDefined());
  press("ArrowRight");
  await waitFor(() => expect(row("Sizes")).toBeDefined());
  fireEvent.mouseDown(row("Sizes")!, { button: 0 });
  press("ArrowRight");
  await waitFor(() => expect(rowNames()).toEqual(["Root", "Name", "Plugins", "Sizes", "0", "1"]));

  // "Name" is deleted in Raw: every id shifts.
  core.load({ kind: "dictionary", entries: SETTINGS.kind === "dictionary" ? SETTINGS.entries.slice(1) : [] }, 1);
  view.rerender(<StructureView document={summary("1")} active onStatus={view.onStatus} onChooseMode={view.onChooseMode}
    onShowInRaw={view.onShowInRaw} onUnavailable={view.onUnavailable} />);
  await waitFor(() => expect(rowNames()).toEqual(["Root", "Plugins", "Sizes", "0", "1"]));
  expect(row("Sizes")).toHaveAttribute("aria-expanded", "true");
  expect(row("Sizes")).toHaveAttribute("aria-selected", "true");
});

test("after a Raw edit, an array item whose place is not certain collapses", async () => {
  core.load({ kind: "array", items: [
    { kind: "dictionary", entries: [["a", { kind: "string", value: "1" }]] },
    { kind: "dictionary", entries: [["b", { kind: "string", value: "2" }]] },
  ] }, 0);
  const view = renderTree();
  await waitFor(() => expect(row("Root")).toBeDefined());
  press("ArrowRight");
  await waitFor(() => expect(row("1")).toBeDefined());
  fireEvent.mouseDown(row("1")!, { button: 0 });
  press("ArrowRight");
  await waitFor(() => expect(rowNames()).toContain("b"));

  // The first item is deleted: item 1 is now item 0, and the array is shorter.
  core.load({ kind: "array", items: [{ kind: "dictionary", entries: [["b", { kind: "string", value: "2" }]] }] }, 1);
  caret = "10";
  view.rerender(<StructureView document={summary("1")} active onStatus={view.onStatus} onChooseMode={view.onChooseMode}
    onShowInRaw={view.onShowInRaw} onUnavailable={view.onUnavailable} />);
  await waitFor(() => expect(rowNames()).toEqual(["Root", "0"]));
  expect(row("0")).toHaveAttribute("aria-expanded", "false");
  // The selection falls back to the row at the caret.
  expect(row("0")).toHaveAttribute("aria-selected", "true");
});

test("two views of one document keep their own expanded rows", async () => {
  render(<>
    <StructureView document={summary()} active={false} onStatus={vi.fn()} onChooseMode={vi.fn()} onShowInRaw={vi.fn()} onUnavailable={vi.fn()} />
    <StructureView document={summary()} active={false} onStatus={vi.fn()} onChooseMode={vi.fn()} onShowInRaw={vi.fn()} onUnavailable={vi.fn()} />
  </>);
  const grids = await screen.findAllByRole("treegrid");
  await waitFor(() => expect(within(grids[0]!).getAllByRole("row")).toHaveLength(1));
  fireEvent.mouseDown(within(grids[0]!).getAllByRole("row")[0]!, { button: 0 });
  fireEvent.keyDown(grids[0]!, { key: "ArrowRight" });
  await waitFor(() => expect(within(grids[0]!).getAllByRole("row")).toHaveLength(4));
  expect(within(grids[1]!).getAllByRole("row")).toHaveLength(1);
});

test("rows past the first page load as they scroll into view", async () => {
  core.load({ kind: "array", items: Array.from({ length: 1_200 }, (_, index) => ({ kind: "integer" as const, value: String(index) })) }, 0);
  renderTree();
  await waitFor(() => expect(row("Root")).toBeDefined());
  press("ArrowRight");
  await waitFor(() => expect(row("0")).toBeDefined());
  const pages = () => vi.mocked(executeCommand).mock.calls
    .filter(([request]) => request.id === "structure.children" && (request.arguments as { parent?: number }).parent === 0)
    .map(([request]) => (request.arguments as { offset: number }).offset);
  expect(pages()).toEqual([0]);
  // One spacer line per row: 1,201 lines tall, though only 500 rows are loaded.
  expect(grid().firstElementChild).toHaveStyle({ height: `${1_201 * 24}px` });
  act(() => {
    grid().scrollTop = 700 * 24;
    fireEvent.scroll(grid());
  });
  await waitFor(() => expect(pages()).toEqual([0, 500]));
  await waitFor(() => expect(row("700")).toBeDefined());
  expect(row("700")).toHaveAttribute("aria-posinset", "701");
  expect(row("700")).toHaveAttribute("aria-setsize", "1200");
});

test("with the caret outside every row, Tree starts on the first row", async () => {
  caret = "9999";
  renderTree();
  await waitFor(() => expect(row("Root")).toHaveAttribute("aria-selected", "true"));
});

const stateReads = () => vi.mocked(executeCommand).mock.calls.filter(([request]) => request.id === "structure.state").length;
const rerenderWith = (view: ReturnType<typeof renderTree>, document: DocumentSummary) => {
  view.rerender(<StructureView document={document} active onStatus={view.onStatus} onChooseMode={view.onChooseMode}
    onShowInRaw={view.onShowInRaw} onUnavailable={view.onUnavailable} />);
};
const nameValue = () => row("Name")?.querySelector(".structure-value")?.textContent;

test("a reload while Tree shows reads the new file", async () => {
  const view = renderTree();
  await waitFor(() => expect(row("Root")).toBeDefined());
  press("ArrowRight");
  await waitFor(() => expect(nameValue()).toBe("Nulis"));
  // The file changed outside and was reloaded: the core continues the revision.
  core.load({ kind: "dictionary", entries: [["Name", { kind: "string", value: "Changed outside" }], ...(SETTINGS.kind === "dictionary" ? SETTINGS.entries.slice(1) : [])] }, 1);
  rerenderWith(view, summary("1"));
  await waitFor(() => expect(nameValue()).toBe("Changed outside"));
  expect(row("Root")).toHaveAttribute("aria-expanded", "true");
});

test("an encoding change reads the tree again, even if the revision were the same", async () => {
  const view = renderTree();
  await waitFor(() => expect(row("Root")).toBeDefined());
  press("ArrowRight");
  await waitFor(() => expect(nameValue()).toBe("Nulis"));
  const reads = stateReads();
  core.load({ kind: "dictionary", entries: [["Name", { kind: "string", value: "CafÃ©" }], ...(SETTINGS.kind === "dictionary" ? SETTINGS.entries.slice(1) : [])] }, 0);
  rerenderWith(view, { ...summary("0"), encoding: "windows1252" } as DocumentSummary);
  await waitFor(() => expect(nameValue()).toBe("CafÃ©"));
  expect(stateReads()).toBeGreaterThan(reads);
});

test("View As another tree kind reads the tree again as that kind", async () => {
  const view = renderTree();
  await waitFor(() => expect(row("Root")).toBeDefined());
  expect(screen.getByText("Key")).toBeInTheDocument();
  core.kind = "xml";
  core.load(SETTINGS, 1);
  rerenderWith(view, { ...summary("1"), languageId: "xml", capabilities: { structure: { kind: "xml", defaultMode: "raw" } } } as DocumentSummary);
  await waitFor(() => expect(screen.getByText("Name")).toBeInTheDocument());
  expect(screen.queryByText("Key")).toBeNull();
});

test("a shortened value ends with one ellipsis", async () => {
  const long = "x".repeat(200);
  core.load({ kind: "dictionary", entries: [["Name", { kind: "string", value: long }]] }, 0);
  core.nodes[1]!.row.valueTruncated = true;
  renderTree();
  await waitFor(() => expect(row("Root")).toBeDefined());
  press("ArrowRight");
  await waitFor(() => expect(nameValue()).toBe(`${long}…`));
});

/** Panes on one document that take each changed summary, as App does with `upsertDocument`. */
function renderPanes(count = 1, props: Partial<Parameters<typeof StructureView>[0]> = {}) {
  const onStatus = vi.fn();
  const onDocumentChange = vi.fn();
  let setRevision: (revision: string) => void = () => undefined;
  function Panes() {
    const [revision, set] = useState("0");
    setRevision = set;
    return <>{Array.from({ length: count }, (_, pane) => <StructureView key={pane} document={summary(revision)} active={pane === 0}
      onStatus={onStatus} onChooseMode={vi.fn()} onShowInRaw={vi.fn()} onUnavailable={vi.fn()}
      onDocumentChange={(next) => { onDocumentChange(next); set(next.revision); }} {...props} />)}</>;
  }
  render(<Panes />);
  /** Undo or redo in another view: the core's text changed, so every pane reads again. */
  const external = (change: () => void) => act(() => { change(); setRevision(String(core.revision)); });
  return { onStatus, onDocumentChange, external };
}

const grids = () => screen.getAllByRole("treegrid");
const paneRow = (pane: number, name: string) => within(grids()[pane]!).getAllByRole("row")
  .find((item) => item.querySelector(".structure-label")?.textContent === name);
const paneNames = (pane: number) => within(grids()[pane]!).getAllByRole("row").map((item) => item.querySelector(".structure-label")?.textContent);
const paneSelected = (pane: number) => within(grids()[pane]!).getAllByRole("row")
  .find((item) => item.getAttribute("aria-selected") === "true")?.querySelector(".structure-label")?.textContent;
const pressIn = (pane: number, key: string, init: KeyboardEventInit = {}) => act(() => { fireEvent.keyDown(grids()[pane]!, { key, ...init }); });

/** Expands Root and Sizes in a pane, then selects `name`. */
async function openSizes(pane: number, name: string) {
  await waitFor(() => expect(paneRow(pane, "Root")).toBeDefined());
  fireEvent.mouseDown(paneRow(pane, "Root")!, { button: 0 });
  pressIn(pane, "ArrowRight");
  await waitFor(() => expect(paneRow(pane, "Sizes")).toBeDefined());
  fireEvent.mouseDown(paneRow(pane, "Sizes")!, { button: 0 });
  pressIn(pane, "ArrowRight");
  await waitFor(() => expect(paneRow(pane, "1")).toBeDefined());
  fireEvent.mouseDown(paneRow(pane, name)!, { button: 0 });
}

const sizes = () => core.value.kind === "dictionary" ? core.value.entries.find(([key]) => key === "Sizes")?.[1] : undefined;
const sizeValues = () => { const value = sizes(); return value?.kind === "array" ? value.items.map((item) => "value" in item ? item.value : "") : []; };

test("Enter edits a value in place, as one edit at the row's revision; the row stays selected", async () => {
  const { onDocumentChange, onStatus } = renderPanes();
  await openSizes(0, "1");
  pressIn(0, "Enter");
  const input = await screen.findByRole("textbox", { name: "Value" });
  expect(input).toHaveValue("14");
  fireEvent.change(input, { target: { value: "16" } });
  fireEvent.keyDown(input, { key: "Enter" });
  await waitFor(() => expect(onDocumentChange).toHaveBeenCalledTimes(1));
  expect(core.edits).toEqual([{ action: "setValue", row: core.rowAt([2, 1]).id, value: "16" }]);
  await waitFor(() => expect(paneRow(0, "1")).toHaveTextContent("16"));
  expect(paneSelected(0)).toBe("1");
  expect(paneRow(0, "Sizes")).toHaveAttribute("aria-expanded", "true");
  expect(onStatus).toHaveBeenCalledWith("Changed the value");
  const request = vi.mocked(executeCommand).mock.calls.map(([call]) => call).find((call) => call.id === "structure.edit");
  expect(request?.arguments).toMatchObject({ expectedRevision: "0" });
});

test("F2 edits the key, Escape cancels without asking the core, and Tab moves to the next cell", async () => {
  renderPanes();
  await waitFor(() => expect(paneRow(0, "Root")).toBeDefined());
  pressIn(0, "ArrowRight");
  await waitFor(() => expect(paneRow(0, "Name")).toBeDefined());
  fireEvent.mouseDown(paneRow(0, "Name")!, { button: 0 });
  pressIn(0, "F2");
  let input = await screen.findByRole("textbox", { name: "Key" });
  fireEvent.change(input, { target: { value: "Title" } });
  fireEvent.keyDown(input, { key: "Escape" });
  await waitFor(() => expect(screen.queryByRole("textbox", { name: "Key" })).toBeNull());
  expect(core.edits).toEqual([]);
  expect(paneRow(0, "Name")).toBeDefined();

  pressIn(0, "F2");
  input = await screen.findByRole("textbox", { name: "Key" });
  fireEvent.change(input, { target: { value: "Title" } });
  fireEvent.keyDown(input, { key: "Tab" });
  // The key is written, then the same row's type cell opens; Tab again reaches the value.
  const type = await screen.findByRole("combobox", { name: "Type" });
  expect(core.edits).toEqual([{ action: "setKey", row: 1, key: "Title" }]);
  expect(paneSelected(0)).toBe("Title");
  fireEvent.keyDown(type, { key: "Tab" });
  expect(await screen.findByRole("textbox", { name: "Value" })).toHaveValue("Nulis");
  expect(core.edits).toHaveLength(1);
});

test("a type change that would lose the value asks first; Cancel changes nothing", async () => {
  const { onDocumentChange } = renderPanes();
  await waitFor(() => expect(paneRow(0, "Root")).toBeDefined());
  pressIn(0, "ArrowRight");
  await waitFor(() => expect(paneRow(0, "Name")).toBeDefined());
  fireEvent.contextMenu(paneRow(0, "Name")!);
  fireEvent.click(screen.getByRole("menuitem", { name: /Change Type/ }));
  const type = await screen.findByRole("combobox", { name: "Type" });
  fireEvent.change(type, { target: { value: "integer" } });
  fireEvent.keyDown(type, { key: "Enter" });
  const dialog = await screen.findByRole("dialog", { name: "Change the type?" });
  expect(dialog).toHaveTextContent("Changing “Name” to Integer replaces its value with 0.");
  fireEvent.click(within(dialog).getByRole("button", { name: "Cancel" }));
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(onDocumentChange).not.toHaveBeenCalled();
  expect(core.revision).toBe(0);

  fireEvent.contextMenu(paneRow(0, "Name")!);
  fireEvent.click(screen.getByRole("menuitem", { name: /Change Type/ }));
  const again = await screen.findByRole("combobox", { name: "Type" });
  fireEvent.change(again, { target: { value: "integer" } });
  fireEvent.keyDown(again, { key: "Enter" });
  fireEvent.click(within(await screen.findByRole("dialog")).getByRole("button", { name: "Change Type" }));
  await waitFor(() => expect(paneRow(0, "Name")).toHaveTextContent("Integer"));
  expect(core.edits.at(-1)).toEqual({ action: "changeType", row: 1, to: "integer", confirm: true });
});

test("a refused edit keeps the typed text with the reason beside it, and changes nothing", async () => {
  const { onDocumentChange, onStatus } = renderPanes();
  await openSizes(0, "0");
  pressIn(0, "Enter");
  const input = await screen.findByRole("textbox", { name: "Value" });
  fireEvent.change(input, { target: { value: "twelve" } });
  fireEvent.keyDown(input, { key: "Enter" });
  const reason = "<integer> must hold a whole number, not \"twelve\"";
  await waitFor(() => expect(input).toHaveAccessibleDescription(new RegExp(reason.replace(/[<>"]/g, "."))));
  expect(onStatus).toHaveBeenCalledWith(reason);
  expect(screen.getByRole("textbox", { name: "Value" })).toBe(input);
  expect(input).toHaveValue("twelve");
  expect(onDocumentChange).not.toHaveBeenCalled();
  expect(core.revision).toBe(0);
  // Fixed and saved from the same cell.
  fireEvent.change(input, { target: { value: "13" } });
  fireEvent.keyDown(input, { key: "Enter" });
  await waitFor(() => expect(paneRow(0, "0")).toHaveTextContent("13"));
  expect(screen.queryByRole("textbox")).toBeNull();
  expect(paneSelected(0)).toBe("0");
});

test("clicking another row with a refused value leaves the cell open with the reason; Escape cancels it", async () => {
  renderPanes();
  await openSizes(0, "0");
  pressIn(0, "Enter");
  const input = await screen.findByRole("textbox", { name: "Value" });
  fireEvent.change(input, { target: { value: "twelve" } });
  fireEvent.mouseDown(paneRow(0, "1")!, { button: 0 });
  fireEvent.blur(input, { relatedTarget: grids()[0] });
  await waitFor(() => expect(input).toHaveAttribute("aria-invalid", "true"));
  expect(input).toHaveValue("twelve");
  expect(core.edits).toEqual([{ action: "setValue", row: core.rowAt([2, 0]).id, value: "twelve" }]);
  expect(core.revision).toBe(0);
  input.focus();
  fireEvent.keyDown(input, { key: "Escape" });
  await waitFor(() => expect(screen.queryByRole("textbox")).toBeNull());
  expect(paneRow(0, "0")).toHaveTextContent("12");
  expect(core.edits).toHaveLength(1);
});

test("an unfinished edit is not saved when another pane changes the document", async () => {
  const { onStatus } = renderPanes(2);
  await openSizes(0, "0");
  await openSizes(1, "1");
  fireEvent.mouseDown(paneRow(0, "0")!, { button: 0 });
  pressIn(0, "Enter");
  const input = await screen.findByRole("textbox", { name: "Value" });
  fireEvent.change(input, { target: { value: "99" } });
  // The other pane deletes "14".
  pressIn(1, "Delete");
  await waitFor(() => expect(screen.queryByRole("textbox")).toBeNull());
  // Only the other pane's delete reached the core.
  expect(core.edits).toEqual([expect.objectContaining({ action: "delete" })]);
  expect(sizeValues()).toEqual(["12"]);
  expect(onStatus).toHaveBeenCalledWith("The document changed, so the unfinished edit in Tree was not saved");
});

test("an unfinished edit keeps its text while its row scrolls out of view", async () => {
  core.load({ kind: "array", items: Array.from({ length: 600 }, (_, index) => ({ kind: "integer" as const, value: String(index) })) }, 0);
  renderPanes();
  await waitFor(() => expect(paneRow(0, "Root")).toBeDefined());
  pressIn(0, "ArrowRight");
  await waitFor(() => expect(paneRow(0, "0")).toBeDefined());
  fireEvent.mouseDown(paneRow(0, "0")!, { button: 0 });
  pressIn(0, "Enter");
  const input = await screen.findByRole("textbox", { name: "Value" });
  fireEvent.change(input, { target: { value: "unfinished" } });
  const grid = grids()[0]!;
  grid.scrollTop = 24 * 400;
  fireEvent.scroll(grid);
  await waitFor(() => expect(paneRow(0, "400")).toBeDefined());
  expect(screen.getByRole("textbox", { name: "Value" })).toHaveValue("unfinished");
  expect(core.edits).toEqual([]);
});

test("after add, delete, duplicate, move, undo and redo, every pane keeps the right rows expanded and selected", async () => {
  const { external } = renderPanes(2);
  await openSizes(0, "0");
  await openSizes(1, "1"); // The other pane watches "14".
  const expectPanes = async (values: string[], selected0: string, selected1: string | undefined) => {
    await waitFor(() => expect(sizeValues()).toEqual(values));
    for (const pane of [0, 1]) {
      await waitFor(() => expect(paneNames(pane)).toEqual(["Root", "Name", "Plugins", "Sizes", ...values.map((_, index) => String(index))]));
      expect(paneRow(pane, "Sizes")).toHaveAttribute("aria-expanded", "true");
    }
    await waitFor(() => expect(paneSelected(0)).toBe(selected0));
    expect(paneSelected(1)).toBe(selected1);
  };

  // Add after item 0: the new item is selected here; "14" moves to index 2 in the other pane.
  pressIn(0, "Enter", { metaKey: true });
  await screen.findByRole("textbox", { name: "Value" });
  fireEvent.keyDown(screen.getByRole("textbox", { name: "Value" }), { key: "Escape" });
  await expectPanes(["12", "", "14"], "1", "2");

  // Undo and redo, in another view. The added row is gone, so this pane selects the row at
  // the caret, which undo leaves where the item was.
  external(() => { core.undo(); caret = core.rowAt([2, 1]).startByte; });
  await expectPanes(["12", "14"], "1", "1");
  // Redo: both panes follow "14" to index 2.
  external(() => core.redo());
  await expectPanes(["12", "", "14"], "2", "2");

  // Delete the new item: the next one is selected here; "14" is back at index 1.
  fireEvent.mouseDown(paneRow(0, "1")!, { button: 0 });
  pressIn(0, "Delete");
  await expectPanes(["12", "14"], "1", "1");

  // Duplicate "14" from the other pane: it keeps "14"; this pane keeps it too.
  pressIn(1, "d", { metaKey: true });
  await expectPanes(["12", "14", "14"], "1", "2");

  // Move "12" down from the first pane: both follow it or their own row.
  fireEvent.mouseDown(paneRow(0, "0")!, { button: 0 });
  pressIn(0, "ArrowDown", { altKey: true });
  await expectPanes(["14", "12", "14"], "1", "2");
  external(() => core.undo());
  await expectPanes(["12", "14", "14"], "0", "2");
  external(() => core.redo());
  await expectPanes(["14", "12", "14"], "1", "2");
});

test("the row menu adds inside a container and deletes; the top value can't be deleted", async () => {
  renderPanes();
  await openSizes(0, "1");
  fireEvent.contextMenu(paneRow(0, "Sizes")!);
  fireEvent.click(screen.getByRole("menuitem", { name: /Add Item Inside/ }));
  const value = await screen.findByRole("textbox", { name: "Value" });
  fireEvent.change(value, { target: { value: "18" } });
  fireEvent.keyDown(value, { key: "Enter" });
  await waitFor(() => expect(sizeValues()).toEqual(["12", "14", "18"]));
  expect(core.edits.slice(0, 2)).toEqual([
    { action: "add", row: core.rowAt([2]).id, inside: true, kind: "string" },
    { action: "setValue", row: core.rowAt([2, 2]).id, value: "18" },
  ]);
  await waitFor(() => expect(paneSelected(0)).toBe("2"));

  fireEvent.contextMenu(paneRow(0, "2")!);
  fireEvent.click(screen.getByRole("menuitem", { name: /^Delete/ }));
  await waitFor(() => expect(sizeValues()).toEqual(["12", "14"]));

  fireEvent.contextMenu(paneRow(0, "Root")!);
  expect(screen.getByRole("menuitem", { name: /^Delete/ })).toBeDisabled();
  expect(screen.getByRole("menuitem", { name: /Move Up/ })).toBeDisabled();
});

test("a read-only document or a view without editing offers no edits", async () => {
  render(<StructureView document={{ ...summary(), readOnly: true } as DocumentSummary} active onStatus={vi.fn()} onChooseMode={vi.fn()}
    onShowInRaw={vi.fn()} onUnavailable={vi.fn()} onDocumentChange={vi.fn()} />);
  await waitFor(() => expect(row("Root")).toHaveAttribute("aria-selected", "true"));
  expect(grid()).toHaveAttribute("aria-readonly", "true");
  press("ArrowRight");
  await waitFor(() => expect(row("Name")).toBeDefined());
  fireEvent.mouseDown(row("Name")!, { button: 0 });
  press("Enter");
  press("Delete");
  expect(screen.queryByRole("textbox")).toBeNull();
  fireEvent.contextMenu(row("Name")!);
  expect(screen.queryByRole("menuitem", { name: /Edit Key/ })).toBeNull();
  expect(core.edits).toEqual([]);
});

test("deleting and moving a row above expanded ones keeps them expanded in both panes, through undo and redo", async () => {
  const { external } = renderPanes(2);
  await openSizes(0, "Name");
  await openSizes(1, "1");
  fireEvent.mouseDown(paneRow(0, "Plugins")!, { button: 0 });
  pressIn(0, "ArrowRight"); // Plugins is expanded in the first pane only.
  await waitFor(() => expect(paneRow(0, "Enabled")).toBeDefined());
  const expectPanes = async (first: string[], second: string[], selected0: string) => {
    await waitFor(() => expect(paneNames(0)).toEqual(first));
    await waitFor(() => expect(paneNames(1)).toEqual(second));
    expect(paneRow(0, "Plugins")).toHaveAttribute("aria-expanded", "true");
    expect(paneRow(1, "Sizes")).toHaveAttribute("aria-expanded", "true");
    expect(paneSelected(0)).toBe(selected0);
    expect(paneSelected(1)).toBe("1");
  };

  fireEvent.mouseDown(paneRow(0, "Name")!, { button: 0 });
  pressIn(0, "Delete");
  await expectPanes(["Root", "Plugins", "Enabled", "Sizes", "0", "1"], ["Root", "Plugins", "Sizes", "0", "1"], "Plugins");

  fireEvent.mouseDown(paneRow(0, "Sizes")!, { button: 0 });
  pressIn(0, "ArrowUp", { altKey: true });
  await expectPanes(["Root", "Sizes", "0", "1", "Plugins", "Enabled"], ["Root", "Sizes", "0", "1", "Plugins"], "Sizes");

  external(() => core.undo());
  await expectPanes(["Root", "Plugins", "Enabled", "Sizes", "0", "1"], ["Root", "Plugins", "Sizes", "0", "1"], "Sizes");
  external(() => { core.undo(); caret = core.rowAt([0]).startByte; });
  await expectPanes(["Root", "Name", "Plugins", "Enabled", "Sizes", "0", "1"], ["Root", "Name", "Plugins", "Sizes", "0", "1"], "Sizes");
  external(() => core.redo());
  await expectPanes(["Root", "Plugins", "Enabled", "Sizes", "0", "1"], ["Root", "Plugins", "Sizes", "0", "1"], "Sizes");
});

test("a long value is edited from its whole text; confirming it unchanged sends nothing", async () => {
  const long = "abcdefghij".repeat(26);
  core.load({ kind: "dictionary", entries: [["Name", { kind: "string", value: long }], ["Count", { kind: "integer", value: "1" }]] }, 0);
  const { onDocumentChange } = renderPanes();
  await waitFor(() => expect(paneRow(0, "Root")).toBeDefined());
  pressIn(0, "ArrowRight");
  await waitFor(() => expect(paneRow(0, "Name")).toBeDefined());
  expect(paneRow(0, "Name")!.querySelector(".structure-value")?.textContent).toBe(`${long.slice(0, 200)}…`);
  fireEvent.mouseDown(paneRow(0, "Name")!, { button: 0 });

  // Unchanged: Enter, then Enter again.
  pressIn(0, "Enter");
  let input = await screen.findByRole("textbox", { name: "Value" });
  expect(input).toHaveValue(long);
  fireEvent.keyDown(input, { key: "Enter" });
  await waitFor(() => expect(screen.queryByRole("textbox", { name: "Value" })).toBeNull());
  expect(core.edits).toEqual([]);
  expect(vi.mocked(executeCommand).mock.calls.some(([call]) => call.id === "structure.edit")).toBe(false);

  // Changed: the whole new value is sent, never the shortened text or an ellipsis.
  pressIn(0, "Enter");
  input = await screen.findByRole("textbox", { name: "Value" });
  fireEvent.change(input, { target: { value: `${long}!` } });
  fireEvent.keyDown(input, { key: "Enter" });
  await waitFor(() => expect(onDocumentChange).toHaveBeenCalledTimes(1));
  expect(core.edits).toEqual([{ action: "setValue", row: 1, value: `${long}!` }]);
  expect(JSON.stringify(core.edits)).not.toContain("…");
});

test("a value too large to edit in Tree is refused before the editor opens", async () => {
  const long = "x".repeat(300);
  core.load({ kind: "dictionary", entries: [["Name", { kind: "string", value: long }]] }, 0);
  core.copyLimit = 250;
  const { onStatus } = renderPanes();
  await waitFor(() => expect(paneRow(0, "Root")).toBeDefined());
  pressIn(0, "ArrowRight");
  await waitFor(() => expect(paneRow(0, "Name")).toBeDefined());
  fireEvent.mouseDown(paneRow(0, "Name")!, { button: 0 });
  pressIn(0, "Enter");
  await waitFor(() => expect(onStatus).toHaveBeenCalledWith("This value is larger than 1 MiB; edit it in Raw"));
  expect(screen.queryByRole("textbox", { name: "Value" })).toBeNull();
  expect(core.edits).toEqual([]);
});

test("confirming a key or value without a change sends nothing, and Tab still moves on", async () => {
  renderPanes();
  await waitFor(() => expect(paneRow(0, "Root")).toBeDefined());
  pressIn(0, "ArrowRight");
  await waitFor(() => expect(paneRow(0, "Name")).toBeDefined());
  fireEvent.mouseDown(paneRow(0, "Name")!, { button: 0 });
  pressIn(0, "F2");
  fireEvent.keyDown(await screen.findByRole("textbox", { name: "Key" }), { key: "Tab" });
  const type = await screen.findByRole("combobox", { name: "Type" });
  fireEvent.keyDown(type, { key: "Tab" });
  fireEvent.keyDown(await screen.findByRole("textbox", { name: "Value" }), { key: "Enter" });
  await waitFor(() => expect(screen.queryByRole("textbox")).toBeNull());
  expect(core.edits).toEqual([]);
  expect(core.revision).toBe(0);
});

test("a multi-line value edited in Tree keeps every line break", async () => {
  core.load({ kind: "dictionary", entries: [["Notes", { kind: "string", value: "line 1\nline 2\nline 3" }]] }, 0);
  renderPanes();
  await waitFor(() => expect(paneRow(0, "Root")).toBeDefined());
  pressIn(0, "ArrowRight");
  await waitFor(() => expect(paneRow(0, "Notes")).toBeDefined());
  fireEvent.mouseDown(paneRow(0, "Notes")!, { button: 0 });
  pressIn(0, "Enter");
  const input = await screen.findByRole("textbox", { name: "Value" });
  expect(input).toHaveValue("line 1\nline 2\nline 3");
  expect(input).toHaveAttribute("rows", "3");
  fireEvent.change(input, { target: { value: "line 1\nline X\nline 3" } });
  fireEvent.keyDown(input, { key: "Enter" });
  await waitFor(() => expect(core.edits).toEqual([{ action: "setValue", row: 1, value: "line 1\nline X\nline 3" }]));
});

test("a value holding a carriage return is not edited in the cell; Show in Raw is offered", async () => {
  core.load({ kind: "dictionary", entries: [["Line", { kind: "string", value: "a\rb" }]] }, 0);
  const onShowInRaw = vi.fn();
  renderPanes(1, { onShowInRaw });
  await waitFor(() => expect(paneRow(0, "Root")).toBeDefined());
  pressIn(0, "ArrowRight");
  await waitFor(() => expect(paneRow(0, "Line")).toBeDefined());
  fireEvent.mouseDown(paneRow(0, "Line")!, { button: 0 });
  pressIn(0, "Enter");
  const dialog = await screen.findByRole("dialog", { name: /can't be edited in Tree/ });
  expect(dialog).toHaveTextContent(/carriage return/);
  expect(screen.queryByRole("textbox")).toBeNull();
  fireEvent.click(within(dialog).getByRole("button", { name: "Show in Raw" }));
  expect(onShowInRaw).toHaveBeenCalledWith(core.rowAt([0]).startByte);
  expect(core.edits).toEqual([]);
});

/** 3,000 arrays of three integers: "a-<item>", "b-<item>" and "c-<item>" in each. */
const LONG_LIST: Value = { kind: "array", items: Array.from({ length: 3_000 }, (_, item) => ({
  kind: "array" as const, items: ["a", "b", "c"].map((letter) => ({ kind: "string" as const, value: `${letter}-${item}` })),
})) };

/** A seeded generator, so a failing timing can be run again. */
function seeded(seed: number) {
  let state = seed;
  return () => { state = (state * 1_103_515_245 + 12_345) % 2_147_483_648; return state / 2_147_483_648; };
}

/** Delays to try: children pages slower than the rest, faster, both, and random ones. */
const TIMINGS: { name: string; delay: (request: ExecuteCommandRequest) => number }[] = [
  { name: "pages slow", delay: (request) => request.id === "structure.children" ? 6 : 1 },
  { name: "pages fast", delay: (request) => request.id === "structure.children" ? 0 : 5 },
  { name: "state slow", delay: (request) => request.id === "structure.state" ? 8 : request.id === "structure.children" ? 3 : 0 },
  { name: "resolve slow", delay: (request) => request.id === "structure.resolve" ? 9 : request.id === "structure.children" ? 4 : 1 },
  ...[1, 2, 3].map((seed) => { const random = seeded(seed); return { name: `random ${seed}`, delay: () => Math.floor(random() * 8) }; }),
];

/** Counts the rows the tree shows after every change it makes to the page. */
function watchRows(gridElement: HTMLElement) {
  const counts: number[] = [];
  const observer = new MutationObserver(() => counts.push(gridElement.querySelectorAll('[role="row"]').length));
  observer.observe(gridElement, { childList: true, subtree: true });
  return { counts, stop: () => observer.disconnect() };
}

/** The selected row's label and value, in a pane. */
const paneSelection = (pane: number) => {
  // jsdom sends no scroll event when the view scrolls itself; a browser does.
  fireEvent.scroll(grids()[pane]!);
  const selectedRow = within(grids()[pane]!).getAllByRole("row").find((item) => item.getAttribute("aria-selected") === "true");
  return selectedRow ? `${selectedRow.querySelector(".structure-label")?.textContent} ${selectedRow.textContent?.match(/[abc]-\d+/)?.[0] ?? ""}` : null;
};

for (const item of [0, 1_500, 2_999]) {
  test(`Move Up in item ${item} of 3,000 keeps the moved row selected, at every timing, and the tree never empties`, async () => {
    for (const timing of TIMINGS) {
      core.load(LONG_LIST, 0);
      core.moves = [];
      core.undoSteps = [];
      core.delay = timing.delay;
      caret = core.rowAt([item, 1]).startByte;
      renderPanes();
      await waitFor(() => expect(paneSelection(0)).toBe(`1 b-${item}`), { timeout: 3_000 });
      const watch = watchRows(grids()[0]!);
      pressIn(0, "ArrowUp", { altKey: true });
      await waitFor(() => expect(core.revision).toBe(1));
      await waitFor(() => expect(paneSelection(0)).toBe(`0 b-${item}`), { timeout: 3_000 });
      // Settled: nothing more arrives that would move the selection again.
      await new Promise((resolve) => setTimeout(resolve, 40));
      expect(paneSelection(0), timing.name).toBe(`0 b-${item}`);
      watch.stop();
      expect(Math.min(...watch.counts), `${timing.name}: the tree emptied`).toBeGreaterThan(3);
      cleanup();
    }
  }, 30_000);
}

test("Undo, Redo, Duplicate, Delete, Add and a value edit keep the right row selected in two panes, at every timing", async () => {
  for (const timing of TIMINGS) {
    core.load(LONG_LIST, 0);
    core.moves = [];
    core.undoSteps = [];
    core.redoSteps = [];
    core.delay = timing.delay;
    caret = core.rowAt([2_000, 1]).startByte;
    const { external } = renderPanes(2);
    await waitFor(() => { expect(paneSelection(0)).toBe(`1 b-2000`); expect(paneSelection(1)).toBe(`1 b-2000`); }, { timeout: 3_000 });
    const watch = [watchRows(grids()[0]!), watchRows(grids()[1]!)];
    const settle = async (pane0: string, pane1: string) => {
      await waitFor(() => { expect(paneSelection(0)).toBe(pane0); expect(paneSelection(1)).toBe(pane1); }, { timeout: 3_000 });
      await new Promise((resolve) => setTimeout(resolve, 40));
      expect(paneSelection(0), timing.name).toBe(pane0);
      expect(paneSelection(1), timing.name).toBe(pane1);
    };
    // Duplicate "b": the copy is selected here, the other pane keeps "b".
    pressIn(0, "d", { metaKey: true });
    await settle("2 b-2000", "1 b-2000");
    // Delete the copy: "c" is selected here.
    pressIn(0, "Delete");
    await settle("2 c-2000", "1 b-2000");
    // Undo and Redo, from elsewhere: each pane follows its own row.
    external(() => core.undo());
    await settle("3 c-2000", "1 b-2000");
    external(() => core.redo());
    await settle("2 c-2000", "1 b-2000");
    // A value edit from the other pane, then Add after it there.
    pressIn(1, "Enter");
    const input = await screen.findByRole("textbox", { name: "Value" });
    fireEvent.change(input, { target: { value: "B" } });
    fireEvent.keyDown(input, { key: "Enter" });
    // The open editor also reads as "1 ", so wait until the new value is on show.
    await waitFor(() => {
      expect(screen.queryByRole("textbox", { name: "Value" })).toBeNull();
      expect(paneSelection(1)).toBe("1 ");
    }, { timeout: 3_000 });
    await settle("2 c-2000", "1 ");
    // Add after it there: the new item's value is edited; Escape leaves it empty.
    pressIn(1, "Enter", { metaKey: true });
    fireEvent.keyDown(await screen.findByRole("textbox", { name: "Value" }), { key: "Escape" });
    await settle("3 c-2000", "2 ");
    watch.forEach(({ stop }) => stop());
    for (const { counts } of watch) expect(Math.min(...counts), `${timing.name}: the tree emptied`).toBeGreaterThan(3);
    cleanup();
  }
}, 60_000);

test("holding Alt+Up and pressing Undo quickly: the newest revision wins, with the row and expanded rows kept", async () => {
  core.load(LONG_LIST, 0);
  core.delay = (request) => request.id === "structure.children" ? 5 : 2;
  caret = core.rowAt([1_000, 2]).startByte;
  const { external } = renderPanes();
  await waitFor(() => expect(paneSelection(0)).toBe("2 c-1000"), { timeout: 3_000 });
  // Key repeat: Alt+Up arrives again before the tree has been read after the first.
  pressIn(0, "ArrowUp", { altKey: true });
  await waitFor(() => expect(core.revision).toBe(1));
  pressIn(0, "ArrowUp", { altKey: true });
  pressIn(0, "ArrowUp", { altKey: true });
  await new Promise((resolve) => setTimeout(resolve, 60));
  const moved = core.revision;
  expect(moved).toBeGreaterThanOrEqual(1);
  await waitFor(() => expect(paneSelection(0)).toBe(`${2 - moved} c-1000`), { timeout: 3_000 });
  // Several undos in quick succession, from elsewhere.
  for (let step = 0; step < moved; step += 1) external(() => core.undo());
  await waitFor(() => expect(paneSelection(0)).toBe("2 c-1000"), { timeout: 3_000 });
  await new Promise((resolve) => setTimeout(resolve, 40));
  expect(paneSelection(0)).toBe("2 c-1000");
  // Root is scrolled away; the item holding the row is on show, still expanded.
  expect(paneRow(0, "1000")).toHaveAttribute("aria-expanded", "true");
});

test("a key pressed while the tree is read again acts on the row that was visible, or does nothing", async () => {
  for (const timing of TIMINGS) {
    core.load(LONG_LIST, 0);
    core.moves = [];
    core.undoSteps = [];
    core.edits = [];
    core.delay = timing.delay;
    caret = core.rowAt([500, 1]).startByte;
    renderPanes();
    await waitFor(() => expect(paneSelection(0)).toBe("1 b-500"), { timeout: 3_000 });
    pressIn(0, "ArrowUp", { altKey: true });
    // Pressed at once, and again a moment later, while the tree is still being read.
    pressIn(0, "Delete");
    await new Promise((resolve) => setTimeout(resolve, 3));
    pressIn(0, "Delete");
    await new Promise((resolve) => setTimeout(resolve, 60));
    const list = core.value.kind === "array" ? core.value.items[500] : undefined;
    const left = list?.kind === "array" ? list.items.map((value) => "value" in value ? value.value : "") : [];
    // The move happened; a Delete removed the row shown as selected ("b") or nothing.
    expect(left.includes("b-500") ? left : [...left, "b-500"].sort(), timing.name).toEqual(left.includes("b-500") ? ["b-500", "a-500", "c-500"].slice(0, left.length) : ["a-500", "b-500", "c-500"]);
    expect(left[left.length - 1], timing.name).toBe("c-500");
    cleanup();
  }
}, 30_000);


test("rows added or removed above the view keep the top row at the same place on screen", async () => {
  core.load(LONG_LIST, 0);
  caret = core.rowAt([1_500, 1]).startByte;
  const { external } = renderPanes();
  await waitFor(() => expect(paneSelection(0)).toBe("1 b-1500"));
  const grid = grids()[0]!;
  // jsdom has no layout: a 400 px view, about 16 rows.
  Object.defineProperty(grid, "clientHeight", { value: 400, configurable: true });
  // Item 1,494 at the top, 7 px of it scrolled away; "b" (line 1,503) is in view.
  act(() => { grid.scrollTop = 1_495 * 24 + 7; fireEvent.scroll(grid); });
  await waitFor(() => expect(paneRow(0, "1494")).toBeDefined());
  // Another view deletes item 10, far above: every row below moves up one line.
  external(() => { core.edit({ action: "delete", row: core.rowAt([10]).id }); });
  await waitFor(() => expect(core.revision).toBe(1));
  // The item holding "b" is now item 1,499.
  await waitFor(() => expect(paneRow(0, "1499")).toHaveAttribute("aria-expanded", "true"));
  expect(paneSelection(0)).toBe("1 b-1500");
  // The same row (now item 1,493) is at the top, at the same place: no jump.
  expect(grid.scrollTop).toBe(1_494 * 24 + 7);
  // Undo: back down one line, the same place on screen again.
  external(() => core.undo());
  await waitFor(() => expect(paneRow(0, "1500")).toHaveAttribute("aria-expanded", "true"));
  expect(paneSelection(0)).toBe("1 b-1500");
  expect(grid.scrollTop).toBe(1_495 * 24 + 7);
});

test("a row selected or collapsed while the tree is read again stays so after the switch", async () => {
  for (const timing of TIMINGS) {
    core.load(LONG_LIST, 0);
    core.moves = [];
    core.undoSteps = [];
    core.delay = timing.delay;
    caret = core.rowAt([500, 1]).startByte;
    const { external } = renderPanes();
    await waitFor(() => expect(paneSelection(0)).toBe("1 b-500"), { timeout: 3_000 });
    pressIn(0, "ArrowUp", { altKey: true });
    // While the old rows show: the row below "b" (that is "c") is chosen.
    pressIn(0, "ArrowDown");
    await waitFor(() => expect(core.revision).toBe(1));
    await new Promise((resolve) => setTimeout(resolve, 80));
    expect(paneSelection(0), timing.name).toBe("2 c-500");
    // Collapsing the item while the tree is read again: it stays collapsed.
    external(() => { core.edit({ action: "setValue", row: core.rowAt([0, 0]).id, value: "x" }); });
    pressIn(0, "ArrowLeft");
    pressIn(0, "ArrowLeft");
    await new Promise((resolve) => setTimeout(resolve, 80));
    expect(paneRow(0, "500"), timing.name).toHaveAttribute("aria-expanded", "false");
    expect(paneSelection(0), timing.name).toBe("500 ");
    cleanup();
  }
}, 30_000);

test("after a reload from disk, the place is kept where rows can be matched", async () => {
  core.load(LONG_LIST, 0);
  core.delay = (request) => request.id === "structure.children" ? 4 : 1;
  caret = core.rowAt([1_500, 1]).startByte;
  const { external } = renderPanes();
  await waitFor(() => expect(paneSelection(0)).toBe("1 b-1500"), { timeout: 3_000 });
  const grid = grids()[0]!;
  Object.defineProperty(grid, "clientHeight", { value: 400, configurable: true });
  act(() => { grid.scrollTop = 1_495 * 24 + 7; fireEvent.scroll(grid); });
  const watch = watchRows(grid);
  // The file changed on disk, below the view: the last value. A reload starts a new revision
  // with no Tree moves, so rows are matched by path, and every path still matches.
  const changed = structuredClone(LONG_LIST) as { kind: "array"; items: { kind: "array"; items: { kind: "string"; value: string }[] }[] };
  changed.items[2_999]!.items[2]!.value = "changed on disk";
  external(() => { core.load(changed, core.revision + 1); core.moves = []; });
  await waitFor(() => expect(core.revision).toBe(1));
  await new Promise((resolve) => setTimeout(resolve, 80));
  watch.stop();
  expect(paneSelection(0)).toBe("1 b-1500");
  expect(grid.scrollTop).toBe(1_495 * 24 + 7);
  expect(Math.min(...watch.counts)).toBeGreaterThan(3);
});

test("scrolling by hand while the tree is read again is kept", async () => {
  core.load(LONG_LIST, 0);
  core.delay = (request) => request.id === "structure.children" ? 10 : 2;
  caret = core.rowAt([1_500, 1]).startByte;
  renderPanes();
  await waitFor(() => expect(paneSelection(0)).toBe("1 b-1500"), { timeout: 3_000 });
  const grid = grids()[0]!;
  Object.defineProperty(grid, "clientHeight", { value: 400, configurable: true });
  act(() => { grid.scrollTop = 1_495 * 24; fireEvent.scroll(grid); });
  pressIn(0, "ArrowUp", { altKey: true });
  await waitFor(() => expect(core.revision).toBe(1));
  // The user scrolls far away before the new rows arrive.
  act(() => { grid.scrollTop = 200 * 24; fireEvent.scroll(grid); });
  await new Promise((resolve) => setTimeout(resolve, 120));
  expect(grid.scrollTop).toBe(200 * 24);
});

/** An XML catalog as the core shows it: values, CDATA, mixed content, an entity, a comment. */
const CATALOG: Value = { kind: "node", row: { kind: "element", key: "catalog" }, children: [
  { kind: "node", row: { kind: "attribute", key: "version", value: "1.0" }, children: [] },
  { kind: "node", row: { kind: "comment", value: " a comment " }, children: [] },
  { kind: "node", row: { kind: "element", key: "title", value: "Tom & Jerry" }, children: [] },
  { kind: "node", row: { kind: "element", key: "raw" }, children: [{ kind: "node", row: { kind: "cData", value: "a < b" }, children: [] }] },
  { kind: "node", row: { kind: "element", key: "p", readOnly: true }, children: [
    { kind: "node", row: { kind: "text", value: "Mixed", readOnly: true }, children: [] },
    { kind: "node", row: { kind: "element", key: "b", value: "bold" }, children: [] },
  ] },
  { kind: "node", row: { kind: "element", key: "made", value: "&brand; Editor", readOnly: true }, children: [] },
  { kind: "node", row: { kind: "element", key: "none" }, children: [] },
  { kind: "node", row: { kind: "element", key: "cr", value: "a\rb" }, children: [] },
] };

/** Opens the catalog in Tree, expanded, and selects the row labelled `name`. */
async function openCatalog(name: string, props: Partial<Parameters<typeof StructureView>[0]> = {}) {
  core.kind = "xml";
  core.load(CATALOG, 0);
  const handlers = renderPanes(1, props);
  await waitFor(() => expect(paneRow(0, "catalog")).toBeDefined());
  fireEvent.mouseDown(paneRow(0, "catalog")!, { button: 0 });
  pressIn(0, "ArrowRight");
  await waitFor(() => expect(paneRow(0, name)).toBeDefined());
  fireEvent.mouseDown(paneRow(0, name)!, { button: 0 });
  return handlers;
}

test("in XML, Enter edits an attribute value or an element's text, as one setValue, and keeps line breaks", async () => {
  await openCatalog("@version");
  pressIn(0, "Enter");
  let input = await screen.findByRole("textbox", { name: "Value" });
  expect(input).toHaveValue("1.0");
  expect(input).toHaveAccessibleDescription(/Shift\+Enter.*new line/);
  fireEvent.change(input, { target: { value: "2.0\nbeta" } });
  fireEvent.keyDown(input, { key: "Enter" });
  await waitFor(() => expect(core.edits).toEqual([{ action: "setValue", row: core.rowAt([0]).id, value: "2.0\nbeta" }]));
  await waitFor(() => expect(screen.queryByRole("textbox")).toBeNull());

  fireEvent.mouseDown(paneRow(0, "title")!, { button: 0 });
  fireEvent.doubleClick(paneRow(0, "title")!.querySelector('[data-field="value"]')!);
  input = await screen.findByRole("textbox", { name: "Value" });
  expect(input).toHaveValue("Tom & Jerry");
  fireEvent.change(input, { target: { value: "Tom & Spike" } });
  fireEvent.keyDown(input, { key: "Enter" });
  await waitFor(() => expect(core.edits.at(-1)).toEqual({ action: "setValue", row: core.rowAt([2]).id, value: "Tom & Spike" }));
});

test("in XML, keys, types and the plist edits are not offered", async () => {
  await openCatalog("title");
  for (const [key, init] of [["F2", {}], ["ArrowUp", { altKey: true }], ["d", { metaKey: true }], ["Enter", { metaKey: true }], ["Delete", {}]] as const) {
    pressIn(0, key, init);
  }
  expect(screen.queryByRole("textbox", { name: "Key" })).toBeNull();
  fireEvent.contextMenu(paneRow(0, "title")!, { clientX: 10, clientY: 10 });
  const menu = await screen.findByRole("menu", { name: "Row" });
  const items = within(menu).getAllByRole("menuitem").map((item) => item.textContent ?? "");
  expect(items.some((item) => item.startsWith("Edit Value"))).toBe(true);
  for (const absent of ["Edit Key", "Change Type", "Add Item", "Duplicate", "Move Up", "Delete"]) {
    expect(items.some((item) => item.startsWith(absent)), absent).toBe(false);
  }
  fireEvent.keyDown(menu, { key: "Escape" });
  await new Promise((resolve) => setTimeout(resolve, 20));
  expect(core.edits).toEqual([]);
});

test("in XML, CDATA, mixed content, an entity, a comment and <name/> offer Show in Raw instead of an editor", async () => {
  const onShowInRaw = vi.fn();
  await openCatalog("raw", { onShowInRaw });
  const offer = async (name: string, why: RegExp) => {
    fireEvent.mouseDown(paneRow(0, name)!, { button: 0 });
    pressIn(0, "Enter");
    const dialog = await screen.findByRole("dialog", { name: /can't be edited in Tree/ });
    expect(dialog, name).toHaveTextContent(why);
    expect(screen.queryByRole("textbox")).toBeNull();
    return dialog;
  };
  // CDATA sits inside "raw": expand it first.
  fireEvent.mouseDown(paneRow(0, "raw")!, { button: 0 });
  pressIn(0, "ArrowRight");
  await waitFor(() => expect(paneRow(0, "CDATA")).toBeDefined());
  const dialog = await offer("CDATA", /CDATA/);
  fireEvent.click(within(dialog).getByRole("button", { name: "Show in Raw" }));
  expect(onShowInRaw).toHaveBeenCalledWith(core.rowAt([3, 0]).startByte);
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  for (const [name, why] of [["p", /mixes text and elements/], ["made", /entity/], ["comment", /Comment/], ["none", /no text/], ["cr", /carriage return/]] as const) {
    const shown = await offer(name, why);
    fireEvent.click(within(shown).getByRole("button", { name: "Cancel" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  }
  expect(core.edits).toEqual([]);
});

/** A binary property list as the core shows it: read-only rows, a UID and a null. */
const ARCHIVE: Value = { kind: "node", row: { kind: "dictionary", readOnly: true }, children: [
  { kind: "node", row: { kind: "string", key: "$archiver", value: "NSKeyedArchiver", readOnly: true }, children: [] },
  { kind: "node", row: { kind: "uid", key: "root", value: "1", readOnly: true }, children: [] },
  { kind: "node", row: { kind: "null", key: "nothing", readOnly: true }, children: [] },
] };

const binarySummary = (revision = "0"): DocumentSummary => ({
  documentId: "document-1", name: "Archive.plist", byteLen: "200", revision, encoding: "utf8", languageId: "plist",
  readOnly: true, binaryFormat: "binary property list",
  capabilities: { structure: { kind: "bplist", defaultMode: "tree" } },
} as DocumentSummary);

test("a binary property list shows a read-only tree, with Hex as its other view", async () => {
  core.kind = "bplist";
  core.load(ARCHIVE, 0);
  const onShowInRaw = vi.fn();
  const onChooseMode = vi.fn();
  render(<StructureView document={binarySummary()} active onStatus={vi.fn()} onChooseMode={onChooseMode}
    onShowInRaw={onShowInRaw} onUnavailable={vi.fn()} onDocumentChange={vi.fn()} />);
  await waitFor(() => expect(row("Root")).toBeDefined());
  fireEvent.mouseDown(row("Root")!, { button: 0 });
  press("ArrowRight");
  await waitFor(() => expect(row("root")).toBeDefined());
  // Keys head the first column, and the types a binary file adds have names.
  expect(within(row("root")!).getByText("UID")).toBeInTheDocument();
  expect(within(row("nothing")!).getByText("Null")).toBeInTheDocument();
  expect(screen.getByRole("group", { name: "Tree or Hex" })).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Hex" }));
  expect(onChooseMode).toHaveBeenCalledWith("raw");
  // Nothing edits it: no editor, no edit request, no edit in the menu.
  fireEvent.mouseDown(row("root")!, { button: 0 });
  for (const [key, init] of [["Enter", {}], ["F2", {}], ["Delete", {}], ["d", { metaKey: true }], ["ArrowUp", { altKey: true }], ["Enter", { metaKey: true }]] as const) {
    press(key, init);
  }
  fireEvent.doubleClick(row("root")!.querySelector('[data-field="value"]')!);
  expect(screen.queryByRole("textbox", { name: /Key|Value/ })).toBeNull();
  fireEvent.contextMenu(row("root")!, { clientX: 10, clientY: 10 });
  const menu = await screen.findByRole("menu", { name: "Row" });
  const items = within(menu).getAllByRole("menuitem").map((item) => item.textContent ?? "");
  expect(items.map((item) => item.replace(/[^A-Za-z ].*$/, "").trim())).toEqual(["Copy Value", "Copy Path", "Show in Hex"]);
  fireEvent.click(within(menu).getByRole("menuitem", { name: "Show in Hex" }));
  expect(onShowInRaw).toHaveBeenCalledWith(core.rowAt([1]).startByte);
  expect(screen.getByRole("button", { name: "Show in Hex" })).toBeInTheDocument();
  expect(screen.queryByRole("button", { name: "Show in Raw" })).toBeNull();
  expect(core.edits).toEqual([]);
});

test("a damaged binary property list offers Show in Hex at the problem", async () => {
  core.kind = "bplist";
  core.available = false;
  const onShowInRaw = vi.fn();
  render(<StructureView document={binarySummary()} active onStatus={vi.fn()} onChooseMode={vi.fn()}
    onShowInRaw={onShowInRaw} onUnavailable={vi.fn()} />);
  const alert = await screen.findByRole("alert");
  fireEvent.click(within(alert).getByRole("button", { name: "Show in Hex" }));
  expect(onShowInRaw).toHaveBeenCalledWith("12");
});
