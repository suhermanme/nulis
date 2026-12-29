import { expect, test, vi } from "vitest";
import type { DocumentSummary, WorkbenchSession } from "./contracts";
import { documentTab } from "./layout";
import { executeCommand } from "./ipc";
import { reopenSessionDocuments, restoredLayout, sessionToSave } from "./session";

vi.mock("./ipc", () => ({ executeCommand: vi.fn() }));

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

test("only explicit Tree or Raw choices are saved, by reference, and they come back by document", () => {
  const plist = { structure: { kind: "plist" as const, defaultMode: "tree" as const } };
  const documents = [
    doc("info", { sourcePath: "/p/Info.plist", capabilities: plist }),
    doc("feed", { sourcePath: "/p/feed.xml", capabilities: { structure: { kind: "xml", defaultMode: "raw" } } }),
    // A choice left over for a document without a tree view is not written.
    doc("notes", { sourcePath: "/p/notes.txt" }),
  ];
  const tabs = documents.map((document, index) => documentTab(`tab-${index + 1}`, `pane-${index + 1}`, document.documentId));
  const base = { tabs, documents, activeTabId: "tab-1", workspaceRoot: null, sidebarVisible: true, sidebarWidth: 260,
    activePanel: "files" as const, viewModes: {} };

  const none = sessionToSave(base);
  expect(none.structureModes).toBeUndefined();
  expect(JSON.stringify(none)).not.toContain("structureModes");

  const chosen = sessionToSave({ ...base, structureModes: { info: "raw", notes: "tree" } });
  expect(chosen.structureModes).toEqual({ "path:/p/Info.plist": "raw" });

  const restored = restoredLayout(saved({ ...chosen }), documents, new Map([
    ["path:/p/Info.plist", "info"], ["path:/p/feed.xml", "feed"], ["path:/p/notes.txt", "notes"],
  ]));
  expect(restored.structureModes).toEqual({ info: "raw" });
  // A session written before Tree existed loads unchanged.
  expect(restoredLayout(saved({}), documents, new Map()).structureModes).toEqual({});
});

test("a binary property list is saved as hex and restored by its structure mode alone", () => {
  const bplist = doc("p", {
    sourcePath: "/prefs/p.plist", binaryFormat: "binary property list", readOnly: true,
    capabilities: { structure: { kind: "bplist", defaultMode: "tree" } },
  });
  const tabs = [documentTab("tab-1", "pane-1", "p")];
  const session = sessionToSave({
    tabs, documents: [bplist], activeTabId: "tab-1", workspaceRoot: null,
    sidebarVisible: true, sidebarWidth: 260, activePanel: "files", viewModes: { p: "text" },
    structureModes: { p: "raw" },
  });
  expect(session.viewModes).toEqual({ "path:/prefs/p.plist": "hex" });
  expect(session.structureModes).toEqual({ "path:/prefs/p.plist": "raw" });
  // An older session with hex and no structure mode: no explicit choice, so Tree (the default).
  const resolved = new Map([["path:/prefs/p.plist", "p"]]);
  const layout = restoredLayout(saved({
    documents: ["path:/prefs/p.plist"], viewModes: { "path:/prefs/p.plist": "text" },
  }), [bplist], resolved);
  expect(layout.viewModes).toEqual({ p: "hex" });
  expect(layout.structureModes).toEqual({});
});

test("drawing the window again shows the documents the core has open, unsaved ones included", async () => {
  const notes = doc("a", { sourcePath: "/notes/a.md", dirty: true });
  const untitled = doc("b", { name: "Untitled 1", recoveryId: "document-x", dirty: true });
  // Opened after the session was last saved.
  const newest = doc("c", { name: "Untitled 2", recoveryId: "document-y" });
  vi.mocked(executeCommand).mockImplementation(async (request) => (
    request.id === "editor.summaries" ? [notes, untitled, newest] : notes) as never);

  const { reopened, resolved } = await reopenSessionDocuments(saved({
    documents: ["path:/notes/a.md", "recovery:document-x", "recovery:document-gone"],
  }));

  expect(reopened).toEqual([notes, untitled, newest]);
  expect(resolved.get("recovery:document-x")).toBe("b");
  // One that is not open keeps its place until its checkpoint is restored.
  expect(resolved.get("recovery:document-gone")).toMatch(/document-gone$/);
});
