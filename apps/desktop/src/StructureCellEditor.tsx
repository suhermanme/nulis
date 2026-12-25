import { useEffect, useRef, useState, type KeyboardEvent } from "react";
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
  try {
    return Array.from(atob(base64.replace(/\s+/g, "")), (character) =>
      character.charCodeAt(0).toString(16).padStart(2, "0").toUpperCase()).join(" ");
  } catch {
    return null;
  }
}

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

/**
 * Editing one cell of a Tree row in place: Enter commits, Escape cancels,
 * Tab and Shift+Tab commit and move to the next or previous cell. The
 * typed text is only presentation; the core checks and writes it.
 */
export function StructureCellEditor({ row, field, initial, fields, onCommit, onCancel }: {
  row: StructureRow;
  field: StructureField;
  /** The full value, when the row shows a shortened one. */
  initial: string;
  /** The cells this row can edit, in order, for Tab. */
  fields: readonly StructureField[];
  onCommit(commit: CellCommit): void;
  onCancel(): void;
}) {
  const [draft, setDraft] = useState(initial);
  const [format, setFormat] = useState<"base64" | "hex">("base64");
  const inputRef = useRef<HTMLInputElement & HTMLSelectElement>(null);
  const done = useRef(false);

  useEffect(() => {
    inputRef.current?.focus();
    if (inputRef.current instanceof HTMLInputElement) inputRef.current.select();
  }, []);

  const commit = (next: StructureField | null = null) => {
    if (done.current) return;
    done.current = true;
    onCommit({ field, value: draft, ...(row.kind === "data" && field === "value" ? { format } : {}), next, changed: draft !== initial });
  };
  const cancel = () => {
    if (done.current) return;
    done.current = true;
    onCancel();
  };

  const onKeyDown = (event: KeyboardEvent<HTMLElement>) => {
    event.stopPropagation();
    if (event.key === "Enter") { event.preventDefault(); commit(); }
    else if (event.key === "Escape") { event.preventDefault(); cancel(); }
    else if (event.key === "Tab") {
      event.preventDefault();
      const at = fields.indexOf(field);
      const next = fields[at + (event.shiftKey ? -1 : 1)] ?? null;
      commit(next);
    }
  };

  const label = field === "key" ? "Key" : field === "type" ? "Type" : "Value";
  if (field === "type") {
    return <select ref={inputRef} className="structure-cell-editor" aria-label={label} value={draft}
      onChange={(event) => setDraft(event.currentTarget.value)} onKeyDown={onKeyDown} onMouseDown={(event) => event.stopPropagation()} onBlur={() => commit()}>
      {PLIST_TYPES.map(({ type, label: name }) => <option key={type} value={type}>{name}</option>)}
    </select>;
  }
  if (field === "value" && row.kind === "boolean") {
    return <select ref={inputRef} className="structure-cell-editor" aria-label={label} value={draft}
      onChange={(event) => setDraft(event.currentTarget.value)} onKeyDown={onKeyDown} onMouseDown={(event) => event.stopPropagation()} onBlur={() => commit()}>
      <option value="true">true</option>
      <option value="false">false</option>
    </select>;
  }
  return <span className="structure-cell-editing" onMouseDown={(event) => event.stopPropagation()}
    onDoubleClick={(event) => event.stopPropagation()}>
    <input ref={inputRef} className="structure-cell-editor" aria-label={label} value={draft} spellCheck={false}
      placeholder={row.kind === "date" ? "2026-12-25T09:30:00Z" : undefined}
      onChange={(event) => setDraft(event.currentTarget.value)} onKeyDown={onKeyDown}
      onBlur={(event) => {
        // Moving to the Base64 | Hex switch is still editing.
        if (event.relatedTarget instanceof HTMLElement && event.relatedTarget.dataset.cellFormat) return;
        commit();
      }} />
    {row.kind === "data" && field === "value" ? <button type="button" data-cell-format="true"
      className="structure-cell-format" aria-label={`Show as ${format === "base64" ? "hex" : "Base64"}`}
      onMouseDown={(event) => event.preventDefault()}
      onClick={() => {
        if (format === "base64") {
          const hex = base64ToHex(draft);
          if (hex !== null) { setDraft(hex); setFormat("hex"); }
        } else {
          const pairs = draft.replace(/\s+/g, "").match(/.{1,2}/g) ?? [];
          try {
            setDraft(btoa(String.fromCharCode(...pairs.map((pair) => parseInt(pair, 16)))));
            setFormat("base64");
          } catch {
            // Not hex yet: stay as typed.
          }
        }
        inputRef.current?.focus();
      }}>{format === "base64" ? "Base64" : "Hex"}</button> : null}
  </span>;
}
