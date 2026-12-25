// @vitest-environment jsdom
import "@testing-library/jest-dom/vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import type { StructureRow } from "./contracts";
import { StrictMode } from "react";
import { StructureCellEditor, base64ToHex, hexToBase64 } from "./StructureCellEditor";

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

const text = (value: string): StructureRow => ({ id: 2, kind: "string", depth: 1, index: 0, childCount: 0, key: "Name", value, startByte: "0", endByte: "9" });
const accept = () => vi.fn<(commit: unknown) => Promise<string | null>>().mockResolvedValue(null);

test("a multi-line string keeps every line break when one character changes", async () => {
  const onCommit = accept();
  const value = "line 1\nline 2\nline 3";
  render(<StructureCellEditor row={text(value)} field="value" initial={value} fields={["key", "type", "value"]} onCommit={onCommit} onCancel={vi.fn()} />);
  const input = screen.getByRole("textbox", { name: "Value" });
  expect(input).toHaveValue(value);
  fireEvent.change(input, { target: { value: "line 1\nline X\nline 3" } });
  fireEvent.keyDown(input, { key: "Enter" });
  await waitFor(() => expect(onCommit).toHaveBeenCalledWith(expect.objectContaining({ value: "line 1\nline X\nline 3", changed: true })));
});

test("Shift+Enter adds a line instead of saving, and the cell says so", () => {
  const onCommit = accept();
  render(<StructureCellEditor row={text("one")} field="value" initial="one" fields={["value"]} onCommit={onCommit} onCancel={vi.fn()} />);
  const input = screen.getByRole("textbox", { name: "Value" });
  expect(input).toHaveAccessibleDescription(/Shift\+Enter.*new line/);
  fireEvent.keyDown(input, { key: "Enter", shiftKey: true });
  expect(onCommit).not.toHaveBeenCalled();
  // Pasted text with line breaks is kept, though the value started on one line.
  fireEvent.change(input, { target: { value: "pasted\r\nlines\nhere" } });
  expect((input as HTMLTextAreaElement).value.split("\n")).toHaveLength(3);
});

test("a key with a line break opens in an editor that keeps it", () => {
  render(<StructureCellEditor row={text("v")} field="key" initial={"two\nlines"} fields={["key", "type", "value"]} onCommit={accept()} onCancel={vi.fn()} />);
  expect(screen.getByRole("textbox", { name: "Key" })).toHaveValue("two\nlines");
});

test("hex with an incomplete or invalid pair stays as typed, in Hex, and says why", () => {
  render(<StructureCellEditor row={data} field="value" initial="SGk=" fields={["value"]} onCommit={accept()} onCancel={vi.fn()} />);
  fireEvent.click(screen.getByRole("button", { name: "Show as hex" }));
  const input = screen.getByRole("textbox", { name: "Value" });
  for (const typed of ["48 zz", "48 6Z", "48 6", "0x4"]) {
    fireEvent.change(input, { target: { value: typed } });
    fireEvent.click(screen.getByRole("button", { name: "Show as Base64" }));
    expect(input).toHaveValue(typed);
    expect(screen.getByRole("button", { name: "Show as Base64" })).toBeInTheDocument();
    expect(input).toHaveAccessibleDescription(/pairs of digits/);
  }
  fireEvent.change(input, { target: { value: "0x4869" } });
  fireEvent.click(screen.getByRole("button", { name: "Show as Base64" }));
  expect(input).toHaveValue("SGk=");
});

test("Data close to 1 MiB converts to hex and back without loss", () => {
  const bytes = new Uint8Array(1_000_000).map((_, at) => (at * 31 + 7) % 256);
  let binary = "";
  for (let at = 0; at < bytes.length; at += 0x8000) binary += String.fromCharCode(...bytes.subarray(at, at + 0x8000));
  const base64 = btoa(binary);
  render(<StructureCellEditor row={{ ...data, value: base64.slice(0, 200), valueTruncated: true }} field="value" initial={base64} fields={["value"]} onCommit={accept()} onCancel={vi.fn()} />);
  fireEvent.click(screen.getByRole("button", { name: "Show as hex" }));
  const input = screen.getByRole("textbox", { name: "Value" }) as HTMLTextAreaElement;
  expect(input.value.length).toBe(bytes.length * 3 - 1);
  fireEvent.click(screen.getByRole("button", { name: "Show as Base64" }));
  expect(input.value).toBe(base64);
});

test("a refused value keeps the cell open with the typed text and the reason beside it", async () => {
  const onCommit = vi.fn<(commit: unknown) => Promise<string | null>>().mockResolvedValue("<integer> must hold a whole number, not \"twelve\"");
  const onCancel = vi.fn();
  const row: StructureRow = { ...text("12"), kind: "integer" };
  render(<StructureCellEditor row={row} field="value" initial="12" fields={["value"]} onCommit={onCommit} onCancel={onCancel} />);
  const input = screen.getByRole("textbox", { name: "Value" });
  fireEvent.change(input, { target: { value: "twelve" } });
  fireEvent.keyDown(input, { key: "Enter" });
  await waitFor(() => expect(input).toHaveAccessibleDescription(/must hold a whole number/));
  expect(input).toHaveValue("twelve");
  expect(input).toHaveAttribute("aria-invalid", "true");
  // Enter again tries again; Escape cancels.
  fireEvent.keyDown(input, { key: "Enter" });
  await waitFor(() => expect(onCommit).toHaveBeenCalledTimes(2));
  fireEvent.keyDown(input, { key: "Escape" });
  expect(onCancel).toHaveBeenCalledTimes(1);
});

test("clicking elsewhere with a refused value leaves the cell open, unfocused, with the reason", async () => {
  const onCommit = vi.fn<(commit: unknown) => Promise<string | null>>().mockResolvedValue("This dictionary already has the key “Count”");
  render(<><button type="button">elsewhere</button>
    <StructureCellEditor row={text("v")} field="key" initial="Name" fields={["key"]} onCommit={onCommit} onCancel={vi.fn()} /></>);
  const input = screen.getByRole("textbox", { name: "Key" });
  fireEvent.change(input, { target: { value: "Count" } });
  screen.getByRole("button", { name: "elsewhere" }).focus();
  fireEvent.blur(input, { relatedTarget: screen.getByRole("button", { name: "elsewhere" }) });
  await waitFor(() => expect(input).toHaveAccessibleDescription(/already has the key/));
  expect(onCommit).toHaveBeenCalledTimes(1);
  expect(input).toHaveValue("Count");
  expect(document.activeElement).toBe(screen.getByRole("button", { name: "elsewhere" }));
  // Blurring again with the same refused text does not ask the core again.
  fireEvent.blur(input);
  expect(onCommit).toHaveBeenCalledTimes(1);
});

test("an editor taken away (a re-read, a closed view) never commits", () => {
  const onCommit = accept();
  const view = render(<StructureCellEditor row={text("v")} field="value" initial="v" fields={["value"]} onCommit={onCommit} onCancel={vi.fn()} />);
  const input = screen.getByRole("textbox", { name: "Value" });
  fireEvent.change(input, { target: { value: "unconfirmed" } });
  view.unmount();
  expect(onCommit).not.toHaveBeenCalled();
});

test("Enter and Escape work under StrictMode, as the app runs in development", async () => {
  const onCommit = accept();
  const onCancel = vi.fn();
  const view = render(<StrictMode><StructureCellEditor row={text("one")} field="value" initial="one" fields={["value"]} onCommit={onCommit} onCancel={onCancel} /></StrictMode>);
  let input = screen.getByRole("textbox", { name: "Value" });
  fireEvent.change(input, { target: { value: "two" } });
  fireEvent.keyDown(input, { key: "Enter" });
  await waitFor(() => expect(onCommit).toHaveBeenCalledWith(expect.objectContaining({ value: "two" })));
  view.unmount();
  render(<StrictMode><StructureCellEditor row={text("one")} field="value" initial="one" fields={["value"]} onCommit={onCommit} onCancel={onCancel} /></StrictMode>);
  input = screen.getByRole("textbox", { name: "Value" });
  fireEvent.keyDown(input, { key: "Escape" });
  expect(onCancel).toHaveBeenCalledTimes(1);
});

test("Enter, Escape and Tab are ignored while an input method is composing", () => {
  const onCommit = accept();
  const onCancel = vi.fn();
  render(<StructureCellEditor row={text("か")} field="value" initial="か" fields={["key", "value"]} onCommit={onCommit} onCancel={onCancel} />);
  const input = screen.getByRole("textbox", { name: "Value" });
  for (const key of ["Enter", "Escape", "Tab"]) fireEvent.keyDown(input, { key, isComposing: true });
  expect(onCommit).not.toHaveBeenCalled();
  expect(onCancel).not.toHaveBeenCalled();
});

test("empty Data switches to hex and back as empty Data", () => {
  expect(hexToBase64("")).toBe("");
  expect(hexToBase64("  ")).toBe("");
  expect(hexToBase64("0x")).toBe("");
  render(<StructureCellEditor row={{ ...data, value: "" }} field="value" initial="" fields={["value"]} onCommit={accept()} onCancel={vi.fn()} />);
  fireEvent.click(screen.getByRole("button", { name: "Show as hex" }));
  fireEvent.click(screen.getByRole("button", { name: "Show as Base64" }));
  const input = screen.getByRole("textbox", { name: "Value" });
  expect(input).toHaveValue("");
  expect(input).not.toHaveAttribute("aria-invalid", "true");
  expect(screen.getByRole("button", { name: "Show as hex" })).toBeInTheDocument();
});
