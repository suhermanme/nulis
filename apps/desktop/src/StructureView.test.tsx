// @vitest-environment jsdom
import "@testing-library/jest-dom/vitest";
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type { DocumentSummary, ExecuteCommandRequest, StructurePathStep, StructureRow } from "./contracts";
import { executeCommand, getViewport } from "./ipc";
import { StructureView } from "./StructureView";
import { writeText } from "@tauri-apps/plugin-clipboard-manager";

vi.mock("./ipc", () => ({ executeCommand: vi.fn(), getViewport: vi.fn() }));
vi.mock("@tauri-apps/plugin-clipboard-manager", () => ({ writeText: vi.fn().mockResolvedValue(undefined) }));

/** A value in the fake core's property list. */
type Value =
  | { kind: "dictionary"; entries: [string, Value][] }
  | { kind: "array"; items: Value[] }
  | { kind: "string" | "integer" | "boolean"; value: string };

interface FakeNode { row: StructureRow; parent: number | null; children: number[] }

/** A small stand-in for the core: rows in pre-order, ids valid for one revision. */
class FakeCore {
  revision = 0;
  available = true;
  kind: "plist" | "xml" = "plist";
  nodes: FakeNode[] = [];
  roots: number[] = [];

  load(value: Value, revision: number) {
    this.revision = revision;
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
        : current.kind === "array" ? current.items.map((item) => [undefined, item]) : [];
      const start = byte;
      byte += 10;
      this.nodes.push({
        parent, children: [],
        row: {
          id, kind: current.kind, depth, index, childCount: childValues.length, key,
          value: "value" in current ? current.value : undefined,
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

  handle(request: ExecuteCommandRequest): unknown {
    const args = request.arguments as Record<string, unknown>;
    switch (request.id) {
      case "structure.state":
        return this.available
          ? { revision: String(this.revision), kind: this.kind, available: true, rootCount: this.roots.length, rowCount: this.nodes.length }
          : { revision: String(this.revision), kind: "plist", available: false, reason: "line 2: expected a value", problemByte: "12", rootCount: 0, rowCount: 0 };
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
      case "structure.resolve": {
        this.check(args.expectedRevision);
        const rows = (args.paths as StructurePathStep[][]).map((path) => {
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
        return { revision: String(this.revision), path: `/${steps.join("/")}`, value: this.nodes[args.row as number]!.row.value };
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
  vi.mocked(executeCommand).mockReset().mockImplementation(async (request: ExecuteCommandRequest) => core.handle(request) as never);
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
