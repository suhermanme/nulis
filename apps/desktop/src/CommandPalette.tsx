import { useMemo, useState } from "react";
import { PALETTE_COMMANDS } from "./commands";
import type { CommandDescriptor, DocumentCapabilities } from "./contracts";

/** The command palette's state: open or not, the query, the highlighted row, and the matching commands. */
export function useCommandPalette({ commands, tools, toolAvailable }: {
  commands: CommandDescriptor[];
  /** The focused document's tools; the palette offers a tool command only while it exists. */
  tools: DocumentCapabilities | null;
  toolAvailable: (commandId: string) => boolean;
}) {
  const [paletteOpen, setPaletteOpen] = useState(false);
  const [paletteQuery, setPaletteQuery] = useState("");
  const [paletteIndex, setPaletteIndex] = useState(0);
  const paletteCommands = useMemo(() => {
    const query = paletteQuery.trim().toLocaleLowerCase();
    return commands.filter((command) => PALETTE_COMMANDS.has(command.id)
      || command.category.startsWith("Plugin ·"))
      .filter((command) => !command.id.startsWith("tools.") || toolAvailable(command.id))
      .filter((command) => !query
        || `${command.title} ${command.category} ${command.id}`.toLocaleLowerCase().includes(query))
      .slice(0, 100);
    // `toolAvailable` depends only on the focused document's tools.
  }, [commands, paletteQuery, tools]);
  return { paletteOpen, setPaletteOpen, paletteQuery, setPaletteQuery, paletteIndex, setPaletteIndex, paletteCommands };
}

/** The palette dialog: a search box over the matching commands. */
export function CommandPalette({ palette, onRun, disabledReason }: {
  palette: ReturnType<typeof useCommandPalette>;
  onRun: (command: CommandDescriptor) => Promise<void>;
  /** Why a command is off right now ("Switch to Raw"), or nothing when it can run. */
  disabledReason?: (commandId: string) => string | undefined;
}) {
  const { setPaletteOpen, paletteQuery, setPaletteQuery, paletteIndex, setPaletteIndex, paletteCommands } = palette;
  return <div className="palette-backdrop" role="presentation"
    onMouseDown={(event) => { if (event.target === event.currentTarget) setPaletteOpen(false); }}>
    <section className="command-palette" role="dialog" aria-modal="true" aria-label="Command palette">
      <input autoFocus aria-label="Search commands" placeholder="Type a command" value={paletteQuery}
        onChange={(event) => { setPaletteQuery(event.currentTarget.value); setPaletteIndex(0); }}
        onKeyDown={(event) => {
          if (event.key === "ArrowDown") { event.preventDefault(); setPaletteIndex((index) => Math.min(index + 1, paletteCommands.length - 1)); }
          if (event.key === "ArrowUp") { event.preventDefault(); setPaletteIndex((index) => Math.max(index - 1, 0)); }
          const chosen = paletteCommands[paletteIndex];
          if (event.key === "Enter" && chosen && !disabledReason?.(chosen.id)) { event.preventDefault(); void onRun(chosen); }
          if (event.key === "Escape") setPaletteOpen(false);
        }} />
      <div className="palette-results" role="listbox" aria-label="Commands">
        {paletteCommands.map((command, index) => {
          const reason = disabledReason?.(command.id);
          return <button type="button" role="option"
            aria-selected={index === paletteIndex} aria-disabled={reason ? true : undefined}
            className={`${index === paletteIndex ? "selected" : ""}${reason ? " unavailable" : ""}`}
            key={command.id} onMouseEnter={() => setPaletteIndex(index)}
            onClick={() => { if (!reason) void onRun(command); }}>
            <span>{command.title}</span><small>{reason ?? command.category}</small>
          </button>;
        })}
        {paletteCommands.length === 0 ? <p>No matching commands</p> : null}
      </div>
    </section>
  </div>;
}
