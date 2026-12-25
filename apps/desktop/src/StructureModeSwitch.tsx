import type { StructureMode } from "./contracts";
import { IconButton } from "./icons";

/** Tree | Raw for a property list or XML document. Both choices are remembered. */
export function StructureModeSwitch({ mode, onChoose }: {
  mode: StructureMode;
  onChoose(mode: StructureMode): void;
}) {
  return <div className="markdown-mode-switch structure-mode-switch" role="group" aria-label="Tree or Raw">
    <IconButton icon="tree" label="Tree" tooltip="Show the document as a tree" pressed={mode === "tree"}
      onClick={() => onChoose("tree")} />
    <IconButton icon="editor" label="Raw" tooltip="Show and edit the text" pressed={mode === "raw"}
      onClick={() => onChoose("raw")} />
  </div>;
}
