import type { Dispatch, RefObject, SetStateAction } from "react";
import {
  activeDocumentId as tabActiveDocument, extractPane, groupTabs, isWorkspace, listPanes, movePane,
  nextPaneId, nextTabId, nextWorkspaceName, splitPane, ungroupTab,
  type DropZone, type LayoutResult, type WorkTab,
} from "./layout";

/**
 * What can be done to the tab strip and the panes of the active tab: group,
 * ungroup, split, move, cycle, reorder and rename. Each reads the latest tabs
 * through the refs, so quick repeats build on each other.
 */
export function tabActions({
  tabsRef, activeTabIdRef, setTabs, setActiveTabId, setRenameRequest, updateActiveTab, closePaneView, setStatus,
}: {
  tabsRef: RefObject<WorkTab[]>;
  activeTabIdRef: RefObject<string | null>;
  setTabs: Dispatch<SetStateAction<WorkTab[]>>;
  setActiveTabId: Dispatch<SetStateAction<string | null>>;
  /** Asks the tab strip to select a workspace's name for typing over. */
  setRenameRequest: Dispatch<SetStateAction<{ tabId: string | null; signal: number }>>;
  updateActiveTab: (change: (tab: WorkTab) => WorkTab) => void;
  closePaneView: (paneId: string) => void;
  setStatus: (status: string) => void;
}) {
  const currentTab = () => tabsRef.current.find((tab) => tab.id === activeTabIdRef.current) ?? tabsRef.current[0];
  const applyTab = (result: LayoutResult) => {
    if (result.error !== undefined) { setStatus(result.error); return false; }
    const next = result.tab;
    setTabs((current) => current.map((tab) => tab.id === next.id ? next : tab));
    return true;
  };
  /** Drops a tab into the active tab's content: the two become one workspace. */
  const groupTab = (sourceTabId: string, targetPaneId: string, zone: DropZone) => {
    const current = tabsRef.current;
    const target = currentTab();
    const source = current.find((tab) => tab.id === sourceTabId);
    if (!target || !source || source.id === target.id) return;
    const fresh = !isWorkspace(target);
    const result = groupTabs(target, targetPaneId, zone, source, nextWorkspaceName(current));
    if (result.error !== undefined) { setStatus(result.error); return; }
    const grouped = result.tab;
    setTabs(current.filter((tab) => tab.id !== source.id).map((tab) => tab.id === grouped.id ? grouped : tab));
    setActiveTabId(grouped.id);
    // A new workspace starts with its name selected, ready to be typed over.
    if (fresh) setRenameRequest((request) => ({ tabId: grouped.id, signal: request.signal + 1 }));
    setStatus(`Grouped into ${grouped.name}`);
  };
  const groupWithNextTab = (zone: DropZone) => {
    const current = tabsRef.current;
    const target = currentTab();
    const next = target ? current[current.indexOf(target) + 1] : undefined;
    if (!target || !next) { setStatus("There is no next tab to group with"); return; }
    groupTab(next.id, target.activePane, zone);
  };
  const rearrangePane = (paneId: string, targetPaneId: string, zone: DropZone) => {
    const tab = currentTab();
    if (tab) applyTab(movePane(tab, paneId, targetPaneId, zone));
  };
  /** Lifts a pane out of its workspace into a tab of its own. */
  const popOutPane = (paneId: string, index?: number) => {
    const current = tabsRef.current;
    const tab = currentTab();
    const lifted = tab ? extractPane(tab, paneId, nextTabId(current)) : null;
    if (!tab || !lifted?.remaining) { setStatus("This tab has a single pane"); return; }
    const kept = current.map((item) => item.id === tab.id ? lifted.remaining as WorkTab : item);
    const at = index === undefined ? kept.findIndex((item) => item.id === tab.id) + 1 : Math.min(index, kept.length);
    setTabs([...kept.slice(0, at), lifted.extracted, ...kept.slice(at)]);
    setActiveTabId(lifted.extracted.id);
  };
  const ungroupWorkspace = () => {
    const current = tabsRef.current;
    const tab = currentTab();
    if (!tab || !isWorkspace(tab)) { setStatus("The active tab is not a workspace"); return; }
    const index = current.indexOf(tab);
    setTabs([...current.slice(0, index), ...ungroupTab(tab, current), ...current.slice(index + 1)]);
    setStatus(`Ungrouped ${tab.name}`);
  };
  /** Opens another view of the active document in a new pane. */
  const splitActive = (zone: "right" | "bottom") => {
    const tab = currentTab();
    const documentId = tab ? tabActiveDocument(tab) : null;
    if (!tab || !documentId) { setStatus("Open a document before splitting the editor"); return; }
    applyTab(splitPane(tab, tab.activePane, zone, documentId, nextPaneId(tabsRef.current), nextWorkspaceName(tabsRef.current)));
  };
  const toggleSplit = () => {
    const tab = currentTab();
    if (tab && isWorkspace(tab)) closePaneView(tab.activePane);
    else splitActive("right");
  };
  const cyclePane = (offset: number) => {
    updateActiveTab((tab) => {
      const panes = listPanes(tab.root);
      const index = panes.findIndex((pane) => pane.id === tab.activePane);
      return { ...tab, activePane: panes[(index + offset + panes.length) % panes.length].id };
    });
  };
  const reorderTab = (tabId: string, index: number) => {
    setTabs((current) => {
      const from = current.findIndex((tab) => tab.id === tabId);
      if (from < 0 || index < 0 || index >= current.length) return current;
      const next = [...current];
      const [moved] = next.splice(from, 1);
      next.splice(index, 0, moved);
      return next;
    });
  };
  const cycleTab = (offset: number) => {
    const current = tabsRef.current;
    if (current.length === 0) return;
    const index = current.findIndex((tab) => tab.id === activeTabIdRef.current);
    setActiveTabId(current[(index + offset + current.length) % current.length].id);
  };
  const shiftTab = (offset: number) => {
    const index = tabsRef.current.findIndex((tab) => tab.id === activeTabIdRef.current);
    if (index >= 0) reorderTab(tabsRef.current[index].id, index + offset);
  };
  const renameTab = (tabId: string, name: string) => {
    setTabs((current) => current.map((tab) => tab.id === tabId ? { ...tab, name } : tab));
    setStatus(`Workspace renamed to ${name}`);
  };
  const requestRename = () => {
    const tab = currentTab();
    if (!tab || !isWorkspace(tab)) { setStatus("Group tabs into a workspace before renaming it"); return; }
    setRenameRequest((request) => ({ tabId: tab.id, signal: request.signal + 1 }));
  };
  return {
    currentTab, groupTab, groupWithNextTab, rearrangePane, popOutPane, ungroupWorkspace, splitActive,
    toggleSplit, cyclePane, reorderTab, cycleTab, shiftTab, renameTab, requestRename,
  };
}
