import { useEffect, useId, useLayoutEffect, useRef, useState, type FocusEvent, type KeyboardEvent } from "react";
import type { PlistType, StructureRow } from "./contracts";

/** Which part of a row is being edited. */
export type StructureField = "key" | "type" | "value";

export const PLIST_TYPES: readonly { type: PlistType; label: string }[] = [
  { type: "string", label: "String" },
  { type: "integer", label: "Integer" },
  { type: "real", label: "Real" },
  { type: "boolean", label: "Boolean" },
  { type: "date", label: "Date" },
  { type: "data", label: "Data" },
  { type: "dictionary", label: "Dictionary" },
  { type: "array", label: "Array" },
];

/** A row's kind as a property list type, if it is one. */
export function plistTypeOf(row: StructureRow): PlistType | null {
  return PLIST_TYPES.some(({ type }) => type === row.kind) ? row.kind as PlistType : null;
}

/** Base64 as hex pairs ("48 69"), or null when it is not Base64. */
export function base64ToHex(base64: string): string | null {
  let binary: string;
  try {
    binary = atob(base64.replace(/\s+/g, ""));
  } catch {
    return null;
  }
  const pairs = new Array<string>(binary.length);
  for (let at = 0; at < binary.length; at += 1) {
    pairs[at] = binary.charCodeAt(at).toString(16).padStart(2, "0").toUpperCase();
  }
  return pairs.join(" ");
}

/**
 * Hex pairs as Base64, by the core's rules: whitespace is ignored, an
 * optional `0x` may lead, and the rest must be complete pairs of digits 0-9
 * and A-F. Null otherwise, so nothing is guessed.
 */
export function hexToBase64(hex: string): string | null {
  const compact = hex.replace(/\s+/g, "");
  const digits = /^0x/i.test(compact) ? compact.slice(2) : compact;
  // No digits is empty Data, as in the core.
  if (digits.length % 2 !== 0 || !/^[0-9a-f]*$/i.test(digits)) return null;
  const bytes = new Uint8Array(digits.length / 2);
  for (let at = 0; at < bytes.length; at += 1) bytes[at] = Number.parseInt(digits.slice(at * 2, at * 2 + 2), 16);
  // In chunks: one call with a million arguments overflows the stack.
  let binary = "";
  for (let at = 0; at < bytes.length; at += 0x8000) binary += String.fromCharCode(...bytes.subarray(at, at + 0x8000));
  return btoa(binary);
}

const HEX_RULE = "Hex needs complete pairs of digits 0-9 and A-F, such as 48 65 6C";

/** What finishing a cell edit asks for. */
export interface CellCommit {
  field: StructureField;
  value: string;
  format?: "base64" | "hex";
  /** Tab: move on to the next part of the row afterwards. */
  next?: StructureField | null;
  /** False when the cell holds what it started with: nothing to write. */
  changed: boolean;
}

/** The most lines a cell editor shows before it scrolls. */
const MAX_EDITOR_LINES = 8;

/**
 * Editing one cell of a Tree row in place: Enter saves, Escape cancels,
 * Tab and Shift+Tab save and move to the next or previous cell, and in a
 * string or key Shift+Enter starts a new line. A text cell is a textarea,
 * so line breaks are kept as typed or pasted.
 *
 * The core checks and writes the value. If it refuses, the cell stays open
 * with the typed text and the reason beside it. Leaving the cell (a click
 * elsewhere) saves too; a refused value then stays open, unfocused, until
 * Enter tries again or Escape cancels. An editor that is taken away (the
 * document changed, the view closed) never saves.
 */
export function StructureCellEditor({ row, field, initial, fields, onCommit, onCancel }: {
  row: StructureRow;
  field: StructureField;
  /** The full value, when the row shows a shortened one. */
  initial: string;
  /** The cells this row can edit, in order, for Tab. */
  fields: readonly StructureField[];
  /** Resolves with the core's reason when it refuses, or null. */
  onCommit(commit: CellCommit): Promise<string | null>;
  onCancel(): void;
}) {
  const [draft, setDraft] = useState(initial);
  const [format, setFormat] = useState<"base64" | "hex">("base64");
  const [problem, setProblem] = useState<string | null>(null);
  const [above, setAbove] = useState(false);
  const inputRef = useRef<HTMLTextAreaElement & HTMLSelectElement>(null);
  const boxRef = useRef<HTMLSpanElement>(null);
  const busy = useRef(false);
  const gone = useRef(false);
  // The text the core last refused: leaving the cell again does not resend it.
  const refused = useRef<string | null>(null);
  const hintId = useId();
  const problemId = useId();
  // Text that may hold line breaks: a plist string or key, an XML attribute value or element text.
  const multiline = field === "key" || (field === "value" && (row.kind === "string" || row.kind === "attribute" || row.kind === "element"));
  const isData = row.kind === "data" && field === "value";

  useEffect(() => {
    inputRef.current?.focus();
    if (inputRef.current instanceof HTMLTextAreaElement) inputRef.current.select();
  }, []);
  // The cleanup runs before the element leaves the page, so a blur from its
  // removal is ignored. StrictMode mounts twice: each mount starts live again.
  useLayoutEffect(() => {
    gone.current = false;
    return () => { gone.current = true; };
  }, []);

  const lines = draft.split("\n").length;
  const tall = lines > 1 || problem !== null;
  // A tall editor opens upward when there is no room below it in the tree.
  useLayoutEffect(() => {
    const box = boxRef.current;
    const scroller = box?.closest(".structure-grid");
    if (!box || !scroller || !tall) { setAbove(false); return; }
    const space = scroller.getBoundingClientRect().bottom - box.getBoundingClientRect().top;
    setAbove(space < box.offsetHeight + 4 && box.getBoundingClientRect().top - scroller.getBoundingClientRect().top > space);
  }, [tall, lines]);

  const commit = async (next: StructureField | null, fromBlur = false) => {
    if (busy.current || gone.current) return;
    if (fromBlur && refused.current === draft) return;
    busy.current = true;
    const reason = await onCommit({ field, value: draft, ...(isData ? { format } : {}), next, changed: draft !== initial });
    busy.current = false;
    if (gone.current) return;
    // Accepted: the editor is closing, and the focus moving away must not save again.
    if (reason === null) { gone.current = true; return; }
    refused.current = draft;
    setProblem(reason);
  };
  const cancel = () => {
    if (gone.current) return;
    // Cancelled: moving the focus back to the tree must not save.
    gone.current = true;
    onCancel();
  };

  const onKeyDown = (event: KeyboardEvent<HTMLElement>) => {
    event.stopPropagation();
    // An input method is composing: its Enter, Escape and Tab are its own.
    if (event.nativeEvent.isComposing) return;
    if (event.key === "Enter" && event.shiftKey && multiline) return; // A new line, typed by the textarea.
    if (event.key === "Enter") { event.preventDefault(); void commit(null); }
    else if (event.key === "Escape") { event.preventDefault(); cancel(); }
    else if (event.key === "Tab") {
      event.preventDefault();
      const at = fields.indexOf(field);
      void commit(fields[at + (event.shiftKey ? -1 : 1)] ?? null);
    }
  };
  const onBlur = (event: FocusEvent<HTMLElement>) => {
    // Moving within the cell (to the Base64 | Hex switch) is still editing.
    if (event.relatedTarget instanceof Node && boxRef.current?.contains(event.relatedTarget)) return;
    void commit(null, true);
  };

  const label = field === "key" ? "Key" : field === "type" ? "Type" : "Value";
  if (field === "type" || (field === "value" && row.kind === "boolean")) {
    return <span ref={boxRef} className="structure-cell-editing" onMouseDown={(event) => event.stopPropagation()}>
      <select ref={inputRef} className="structure-cell-editor" aria-label={label} value={draft}
        aria-invalid={problem !== null} aria-describedby={problem !== null ? problemId : undefined}
        onChange={(event) => setDraft(event.currentTarget.value)} onKeyDown={onKeyDown} onBlur={onBlur}>
        {field === "type"
          ? PLIST_TYPES.map(({ type, label: name }) => <option key={type} value={type}>{name}</option>)
          : <><option value="true">true</option><option value="false">false</option></>}
      </select>
      {problem !== null ? <span id={problemId} className="structure-cell-problem" role="alert">{problem}</span> : null}
    </span>;
  }
  const hint = multiline ? "Enter saves, Shift+Enter starts a new line, Escape cancels" : "Enter saves, Escape cancels";
  return <span ref={boxRef} className={`structure-cell-editing${tall ? " tall" : ""}${above ? " above" : ""}`}
    onMouseDown={(event) => event.stopPropagation()} onDoubleClick={(event) => event.stopPropagation()}>
    <span className="structure-cell-field">
      <textarea ref={inputRef} className="structure-cell-editor" aria-label={label} value={draft} spellCheck={false}
        rows={Math.min(lines, MAX_EDITOR_LINES)} wrap="off" aria-multiline={multiline}
        aria-invalid={problem !== null} aria-describedby={problem !== null ? `${problemId} ${hintId}` : hintId}
        placeholder={row.kind === "date" ? "2026-12-25T09:30:00Z" : undefined}
        onChange={(event) => { setDraft(event.currentTarget.value); if (problem === HEX_RULE) setProblem(null); }}
        onKeyDown={onKeyDown} onBlur={onBlur} />
      {isData ? <button type="button" className="structure-cell-format" aria-label={`Show as ${format === "base64" ? "hex" : "Base64"}`}
        onMouseDown={(event) => event.preventDefault()}
        onClick={() => {
          if (format === "base64") {
            const hex = base64ToHex(draft);
            if (hex === null) setProblem("Data must be Base64 text, such as SGVsbG8=");
            else { setDraft(hex); setFormat("hex"); setProblem(null); }
          } else {
            const base64 = hexToBase64(draft);
            // Never guessed: anything but complete pairs stays as typed, in Hex.
            if (base64 === null) setProblem(HEX_RULE);
            else { setDraft(base64); setFormat("base64"); setProblem(null); }
          }
          inputRef.current?.focus();
        }}>{format === "base64" ? "Base64" : "Hex"}</button> : null}
    </span>
    {problem !== null ? <span id={problemId} className="structure-cell-problem" role="alert">{problem}</span> : null}
    <span id={hintId} className="structure-cell-hint">{hint}</span>
  </span>;
}
