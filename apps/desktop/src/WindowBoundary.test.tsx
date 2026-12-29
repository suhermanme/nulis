import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import "@testing-library/jest-dom/vitest";
import { afterEach, expect, test, vi } from "vitest";
import { WindowBoundary } from "./WindowBoundary";

afterEach(() => { cleanup(); vi.restoreAllMocks(); });

test("a window that fails to draw says so instead of going blank, and can be reloaded", () => {
  vi.spyOn(console, "error").mockImplementation(() => undefined);
  let broken = false;
  const Workbench = () => {
    if (broken) throw new RangeError("Not an integer");
    return <p>Workbench</p>;
  };
  const { rerender } = render(<WindowBoundary><Workbench /></WindowBoundary>);
  expect(screen.getByText("Workbench")).toBeInTheDocument();

  broken = true;
  rerender(<WindowBoundary><Workbench /></WindowBoundary>);
  expect(screen.getByRole("alert")).toHaveTextContent("Your open documents are still here");
  expect(screen.getByRole("alert")).toHaveTextContent("Not an integer");

  broken = false;
  fireEvent.click(screen.getByRole("button", { name: "Reload Window" }));
  expect(screen.getByText("Workbench")).toBeInTheDocument();
});
