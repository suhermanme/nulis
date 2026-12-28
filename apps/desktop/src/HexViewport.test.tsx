import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import "@testing-library/jest-dom/vitest";
import { useState } from "react";
import { afterEach, beforeAll, expect, test, vi } from "vitest";
import type { DocumentSummary } from "./contracts";
import { HexViewport } from "./HexViewport";
import { executeCommand, getHexViewport } from "./ipc";

vi.mock("./ipc", () => ({
  getHexViewport: vi.fn().mockResolvedValue({
    documentId: "document-1",
    revision: "0",
    documentByteLen: "4",
    bytesPerRow: 16,
    rows: [{ startByte: "0", bytes: [0x41, 0x00, 0xff, 0x20] }],
    selections: [{ anchorByte: "0", activeByte: "0" }],
  }),
  executeCommand: vi.fn().mockResolvedValue({
    document: {
      documentId: "document-1",
      name: "bytes.bin",
      byteLen: "4",
      revision: "1",
      encoding: "utf8",
    },
    caret: { byteOffset: "0", highNibble: false },
  }),
}));

vi.mock("@tauri-apps/plugin-clipboard-manager", () => ({
  writeText: vi.fn().mockResolvedValue(undefined),
}));

beforeAll(() => {
  class ResizeObserverStub {
    observe() {}
    disconnect() {}
  }
  vi.stubGlobal("ResizeObserver", ResizeObserverStub);
});

afterEach(() => {
  cleanup();
  vi.clearAllMocks();
});

test("renders synchronized hexadecimal and ASCII bytes and dispatches nibble edits", async () => {
  const onDocumentChange = vi.fn();
  render(
    <HexViewport
      document={{
        documentId: "document-1",
        name: "bytes.bin",
        byteLen: "4",
        revision: "0",
        encoding: "utf8",
      }}
      onDocumentChange={onDocumentChange}
      onStatus={() => undefined}
    />,
  );

  const grid = await screen.findByRole("grid", { name: "bytes.bin hexadecimal editor" });
  expect(screen.getByRole("button", { name: "Byte 0 high nibble 4" })).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Byte 0 ASCII A" })).toBeInTheDocument();

  fireEvent.keyDown(grid, { key: "F" });
  await waitFor(() => expect(executeCommand).toHaveBeenCalledWith({
    id: "hex.typeNibble",
    context: { windowId: "main", documentId: "document-1" },
    arguments: { expectedRevision: "0", highNibble: true, nibble: 15, overwrite: true },
  }));
  await waitFor(() => expect(onDocumentChange).toHaveBeenCalledWith(expect.objectContaining({
    revision: "1",
  })));
});

test("keeps the hexadecimal DOM bounded for a ten-gibibyte document", async () => {
  const rows = Array.from({ length: 4096 }, (_, index) => ({
    startByte: String(index * 16),
    bytes: Array.from({ length: 16 }, () => 0),
  }));
  vi.mocked(getHexViewport).mockResolvedValueOnce({
    documentId: "document-1",
    revision: "0",
    documentByteLen: String(10 * 1024 * 1024 * 1024),
    bytesPerRow: 16,
    rows,
    selections: [{ anchorByte: "0", activeByte: "0" }],
    next: { byteOffset: String(rows.length * 16) },
  });
  const { container } = render(
    <HexViewport
      document={{
        documentId: "document-1",
        name: "huge.bin",
        byteLen: String(10 * 1024 * 1024 * 1024),
        revision: "0",
        encoding: "utf8",
      }}
      onDocumentChange={() => undefined}
      onStatus={() => undefined}
    />,
  );

  await screen.findByRole("grid", { name: "huge.bin hexadecimal editor" });
  await waitFor(() => expect(container.querySelectorAll(".hex-row").length).toBeGreaterThan(0));
  expect(container.querySelectorAll(".hex-row").length).toBeLessThanOrEqual(40);
  expect(container.querySelector(".hex-virtual-rows")).toHaveStyle({
    height: `${rows.length * 24}px`,
  });
});

test("digits typed faster than the core answers all arrive, and the view stays where it was", async () => {
  // 256 rows of zeros; the caret starts at byte 3200 (row 200).
  const bytes = Array.from({ length: 4096 }, () => 0);
  let revision = 0;
  let caret = { byteOffset: "3200", highNibble: true };
  const refused: string[] = [];
  const later = () => new Promise((resolve) => setTimeout(resolve, 20));
  vi.mocked(getHexViewport).mockImplementation(async () => {
    await later();
    return {
      documentId: "document-1", revision: String(revision), documentByteLen: "4096", bytesPerRow: 16,
      rows: Array.from({ length: 256 }, (_, row) => ({ startByte: String(row * 16), bytes: bytes.slice(row * 16, row * 16 + 16) })),
      selections: [{ anchorByte: caret.byteOffset, activeByte: caret.byteOffset }],
    };
  });
  const summary = (): DocumentSummary => ({
    documentId: "document-1", name: "bytes.bin", byteLen: "4096", revision: String(revision), encoding: "utf8",
  });
  vi.mocked(executeCommand).mockImplementation((async (request: { id: string; arguments: Record<string, unknown> }) => {
    await later();
    const given = request.arguments;
    if (given.expectedRevision !== String(revision)) { refused.push(request.id); throw new Error("stale revision"); }
    const at = Number(caret.byteOffset);
    const nibble = given.nibble as number;
    bytes[at] = given.highNibble ? nibble * 16 + (bytes[at]! & 15) : (bytes[at]! & 240) + nibble;
    caret = given.highNibble ? { byteOffset: String(at), highNibble: false } : { byteOffset: String(at + 1), highNibble: true };
    revision += 1;
    return { document: summary(), caret };
  }) as never);
  function View() {
    const [shown, setShown] = useState(summary());
    return <HexViewport document={shown} onDocumentChange={setShown} onStatus={() => undefined} />;
  }
  render(<View />);
  const grid = await screen.findByRole("grid", { name: "bytes.bin hexadecimal editor" });
  grid.scrollTop = 4700;
  fireEvent.scroll(grid);
  for (const key of ["1", "2", "a", "B"]) fireEvent.keyDown(grid, { key });
  await act(async () => { await new Promise((resolve) => setTimeout(resolve, 500)); });
  expect(refused).toEqual([]);
  expect(bytes.slice(3200, 3202)).toEqual([0x12, 0xab]);
  expect(grid.scrollTop).toBe(4700);
});
