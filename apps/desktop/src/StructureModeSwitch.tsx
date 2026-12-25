import type { StructureKind, StructureMode } from "./contracts";
import { IconButton } from "./icons";

/** What the other view is called: Hex for a binary property list, else Raw. */
export const otherViewName = (kind: StructureKind | undefined) => kind === "bplist" ? "Hex" : "Raw";

/** Tree | Raw for a property list or XML document, Tree | Hex for a binary property list. Both choices are remembered. */
export function StructureModeSwitch({ mode, kind, onChoose }: {
  mode: StructureMode;
  kind?: StructureKind;
  onChoose(mode: StructureMode): void;
}) {
  const other = otherViewName(kind);
  return <div className="markdown-mode-switch structure-mode-switch" role="group" aria-label={`Tree or ${other}`}>
    <IconButton icon="tree" label="Tree" tooltip="Show the document as a tree" pressed={mode === "tree"}
      onClick={() => onChoose("tree")} />
    {kind === "bplist"
      ? <IconButton icon="hex" label="Hex" tooltip="Show the bytes" pressed={mode === "raw"}
        onClick={() => onChoose("raw")} />
      : <IconButton icon="editor" label="Raw" tooltip="Show and edit the text" pressed={mode === "raw"}
        onClick={() => onChoose("raw")} />}
  </div>;
}
