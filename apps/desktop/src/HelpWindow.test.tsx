import { cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import "@testing-library/jest-dom/vitest";
import { afterEach, expect, test } from "vitest";
import userGuide from "../../../docs/USER_GUIDE.md?raw";
import { HELP_SECTIONS, HelpWindow } from "./HelpWindow";
import { REGEX_HELP } from "./FindReplacePanel";

afterEach(cleanup);

test("every chapter of the user guide is a Help section with its own icon", () => {
  const chapters = [...userGuide.matchAll(/^## (.+)$/gm)].map((match) => match[1]!.trim());
  const titles = HELP_SECTIONS.map((section) => section.title);
  expect(titles.filter((title) => title !== "Building Plugins")).toEqual(chapters);
  // "document" is the fallback icon; only the Files chapter uses it on purpose.
  expect(HELP_SECTIONS.filter((section) => section.icon === "document").map((section) => section.title)).toEqual(["Files"]);
});

test("Help search finds the features added in M27–M30", () => {
  render(<HelpWindow mode="inline" onClose={() => undefined} />);
  const search = screen.getByRole("searchbox", { name: "Search help" });
  const sections = (text: string) => {
    fireEvent.change(search, { target: { value: text } });
    return within(screen.getByRole("tablist")).getAllByRole("tab").map((tab) => tab.textContent);
  };
  expect(sections("Quick Open")).toEqual(expect.arrayContaining(["Files", "Keyboard Shortcuts", "Limits"]));
  expect(sections("Paste from History")).toEqual(expect.arrayContaining(["Editing", "Limits"]));
  expect(sections("Convert Line Endings")).toEqual(["Languages and Encodings"]);
  expect(sections("Show in Places")).toEqual(expect.arrayContaining(["Files", "File View"]));
  expect(sections("batik")).toEqual(expect.arrayContaining(["About and License"]));
});

test("Help opens at a topic, such as the regex section the Find window links to", () => {
  const scrolled: string[] = [];
  HTMLElement.prototype.scrollIntoView = function scrollIntoView(this: HTMLElement) { scrolled.push(this.textContent ?? ""); };
  render(<HelpWindow mode="inline" onClose={() => undefined}
    topic={{ id: 1, section: REGEX_HELP.section, heading: REGEX_HELP.heading }} />);
  expect(screen.getByRole("tab", { name: "Search" })).toHaveAttribute("aria-selected", "true");
  expect(scrolled).toEqual(["Regular expressions"]);
});

test("Help search finds the features added in M31–M34", () => {
  render(<HelpWindow mode="inline" onClose={() => undefined} />);
  const search = screen.getByRole("searchbox", { name: "Search help" });
  const sections = (text: string) => {
    fireEvent.change(search, { target: { value: text } });
    return within(screen.getByRole("tablist")).queryAllByRole("tab").map((tab) => tab.textContent);
  };
  expect(sections("Search in column")).toContain("Search");
  expect(sections("lookbehind")).toContain("Search");
  expect(sections("Validate YAML")).toContain("Tools");
  expect(sections("<integer>")).toContain("Tools");
  expect(sections("Property List")).toContain("Languages and Encodings");
  expect(sections("Paper Current")).toContain("Settings and Themes");
});

test("a link to a heading in another chapter opens that chapter at the heading", () => {
  const scrolled: string[] = [];
  HTMLElement.prototype.scrollIntoView = function scrollIntoView(this: HTMLElement) { scrolled.push(this.textContent ?? ""); };
  render(<HelpWindow mode="inline" onClose={() => undefined} topic={{ id: 1, section: "getting-started" }} />);
  // Getting Started links to "Line endings", which is in Languages and Encodings.
  fireEvent.click(screen.getAllByRole("button", { name: "Line endings" })[0]!);
  expect(screen.getByRole("tab", { name: "Languages and Encodings" })).toHaveAttribute("aria-selected", "true");
  expect(scrolled).toEqual(["Line endings"]);
});

test("every link inside the user guide leads to a heading Help can show", () => {
  const slug = (title: string) => title.toLocaleLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-|-$/g, "");
  const headings = new Set([...userGuide.matchAll(/^#{2,4} (.+)$/gm)].map((match) => slug(match[1]!.trim())));
  const links = [...userGuide.matchAll(/\]\(#([^)]+)\)/g)].map((match) => match[1]!);
  expect(links.length).toBeGreaterThan(0);
  expect(links.filter((link) => !headings.has(link))).toEqual([]);
});

test("Help shows the Tree chapter's tables, and search finds Tree where the guide mentions it", () => {
  HTMLElement.prototype.scrollIntoView = function scrollIntoView() { /* not under test */ };
  render(<HelpWindow mode="inline" onClose={() => undefined} topic={{ id: 1, section: "tools" }} />);
  const tables = screen.getAllByRole("table");
  const documents = tables.find((table) => within(table).queryByRole("columnheader", { name: "What Tree edits" }));
  expect(documents).toBeDefined();
  expect(within(documents!).getAllByRole("row")).toHaveLength(4);
  // A "|" written as "\|" in a table cell stays inside its cell.
  expect(screen.getByRole("cell", { name: /Hex in the Tree \| Hex switch/ })).toBeInTheDocument();
  const search = screen.getByRole("searchbox", { name: "Search help" });
  fireEvent.change(search, { target: { value: "Tree view" } });
  const found = within(screen.getByRole("tablist")).getAllByRole("tab").map((tab) => tab.textContent);
  expect(found).toEqual(expect.arrayContaining(["Getting Started", "Files", "Tools", "Limits"]));
  fireEvent.change(search, { target: { value: "Rename the key" } });
  expect(within(screen.getByRole("tablist")).getAllByRole("tab").map((tab) => tab.textContent)).toEqual(["Keyboard Shortcuts"]);
});
