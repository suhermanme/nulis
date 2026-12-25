// @vitest-environment jsdom
import "@testing-library/jest-dom/vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import type { StructureRow } from "./contracts";
import { StructureCellEditor, base64ToHex } from "./StructureCellEditor";

afterEach(cleanup);

const data: StructureRow = { id: 4, kind: "data", depth: 1, index: 0, childCount: 0, key: "Blob", value: "SGk=", startByte: "0", endByte: "9" };

test("Base64 shows as hex pairs, and junk is not Base64", () => {
  expect(base64ToHex("SGk=")).toBe("48 69");
  expect(base64ToHex("SG\nk=")).toBe("48 69");
  expect(base64ToHex("not base64!")).toBeNull();
});

test("data can be typed as hex, and the commit says which", () => {
  const onCommit = vi.fn();
  render(<StructureCellEditor row={data} field="value" initial="SGk=" fields={["key", "type", "value"]} onCommit={onCommit} onCancel={vi.fn()} />);
  fireEvent.click(screen.getByRole("button", { name: "Show as hex" }));
  const input = screen.getByRole("textbox", { name: "Value" });
  expect(input).toHaveValue("48 69");
  fireEvent.change(input, { target: { value: "48 69 21" } });
  fireEvent.keyDown(input, { key: "Enter" });
  expect(onCommit).toHaveBeenCalledWith({ field: "value", value: "48 69 21", format: "hex", next: null, changed: true });
});

test("Shift+Tab commits and asks for the cell before; a second blur does not commit again", () => {
  const onCommit = vi.fn();
  render(<StructureCellEditor row={data} field="value" initial="SGk=" fields={["key", "type", "value"]} onCommit={onCommit} onCancel={vi.fn()} />);
  const input = screen.getByRole("textbox", { name: "Value" });
  fireEvent.keyDown(input, { key: "Tab", shiftKey: true });
  fireEvent.blur(input);
  expect(onCommit).toHaveBeenCalledTimes(1);
  expect(onCommit).toHaveBeenCalledWith({ field: "value", value: "SGk=", format: "base64", next: "type", changed: false });
});
