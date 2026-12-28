import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import "@testing-library/jest-dom/vitest";
import { afterEach, expect, test, vi } from "vitest";
import { PaneBoundary } from "./PaneBoundary";

afterEach(() => { cleanup(); vi.restoreAllMocks(); });

test("a view that fails to draw leaves the rest of the window alone and can be reloaded", () => {
  vi.spyOn(console, "error").mockImplementation(() => undefined);
  let broken = true;
  const View = () => {
    if (broken) throw new RangeError("Not an integer");
    return <p>Document text</p>;
  };
  render(<><button type="button">Save</button><PaneBoundary><View /></PaneBoundary></>);
  expect(screen.getByRole("button", { name: "Save" })).toBeInTheDocument();
  expect(screen.getByRole("alert")).toHaveTextContent("Not an integer");

  broken = false;
  fireEvent.click(screen.getByRole("button", { name: "Reload view" }));
  expect(screen.getByText("Document text")).toBeInTheDocument();
  expect(screen.queryByRole("alert")).not.toBeInTheDocument();
});
