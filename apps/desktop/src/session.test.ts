import { expect, test } from "vitest";
import type { DocumentSummary, WorkbenchSession } from "./contracts";
import { documentTab } from "./layout";
import { restoredLayout, sessionToSave } from "./session";

const doc = (documentId: string, extra: Partial<DocumentSummary> = {}): DocumentSummary => ({
  documentId, name: documentId, byteLen: "0", revision: "0", encoding: "utf8", ...extra,
});

const saved = (extra: Partial<WorkbenchSession>): WorkbenchSession => ({
  schemaVersion: 2, workspaceRoot: null, documents: [], layouts: [], activeLayout: null,
  sidebarVisible: true, sidebarWidth: 260, activePanel: "files", viewModes: {}, ...extra,
});

test("a saved session keeps restorable files, their view modes and chosen languages, and drops the rest", () => {
  const documents = [
    doc("a", { sourcePath: "/notes/a.md", languageId: "python", languageOverride: true }),
    doc("b", { sourcePath: "/notes/b.txt", languageId: "plaintext" }),
    // Untitled with no checkpoint yet: nothing to restore it from.
    doc("c"),
  ];
  const tabs = [documentTab("tab-1", "pane-1", "a"), documentTab("tab-2", "pane-2", "b"), documentTab("tab-3", "pane-3", "c")];

  const session = sessionToSave({
    tabs, documents, activeTabId: "tab-3", workspaceRoot: "/notes",
    sidebarVisible: false, sidebarWidth: 300, activePanel: "files", viewModes: { b: "hex" },
  });

  expect(session.documents).toEqual(["path:/notes/a.md", "path:/notes/b.txt"]);
  expect(session.layouts.map((tab) => tab.id)).toEqual(["tab-1", "tab-2"]);
  // The active tab could not be kept, so the first saved one is active.
  expect(session.activeLayout).toBe("tab-1");
  expect(session.viewModes).toEqual({ "path:/notes/a.md": "text", "path:/notes/b.txt": "hex" });
  // Only a language chosen with View As is remembered.
  expect(session.languages).toEqual({ "path:/notes/a.md": "python" });
  expect(session).toMatchObject({ workspaceRoot: "/notes", sidebarVisible: false, sidebarWidth: 300 });
});

test("a restored session shows every reopened file, keeps the saved active tab, and restores view modes", () => {
  const restored = saved({
    documents: ["path:/notes/a.md", "path:/notes/b.txt", "path:/gone.txt"],
    layouts: [documentTab("tab-1", "pane-1", "path:/gone.txt"), documentTab("tab-2", "pane-2", "path:/notes/a.md")],
    activeLayout: "tab-2",
    viewModes: { "path:/notes/a.md": "hex" },
  });
  const reopened = [doc("a", { sourcePath: "/notes/a.md" }), doc("b", { sourcePath: "/notes/b.txt" })];
  const resolved = new Map([["path:/notes/a.md", "a"], ["path:/notes/b.txt", "b"]]);

  const layout = restoredLayout(restored, reopened, resolved);

  // The missing file's tab is gone; b, which no layout showed, gets a tab of its own.
  expect(layout.tabs.map((tab) => tab.root.kind === "pane" ? tab.root.activeTab : null)).toEqual(["a", "b"]);
  expect(layout.activeTabId).toBe("tab-2");
  expect(layout.viewModes).toEqual({ a: "hex", b: "text" });
});
