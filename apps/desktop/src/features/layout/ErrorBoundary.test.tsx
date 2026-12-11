import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import "@/i18n";
import { logInterfaceError } from "@/lib/backend";

import { ErrorBoundary } from "./ErrorBoundary";

vi.mock("@/lib/backend");

let broken = true;
function Fragile() {
  if (broken) throw new Error("drawing failed");
  return <p>desenhado</p>;
}

describe("ErrorBoundary", () => {
  it("logs a drawing failure, tells the user and lets them try again", () => {
    vi.spyOn(console, "error").mockImplementation(() => {});
    render(
      <ErrorBoundary>
        <Fragile />
      </ErrorBoundary>,
    );
    expect(screen.getByRole("alert")).toHaveTextContent("Uma parte da tela falhou");
    expect(logInterfaceError).toHaveBeenCalledWith(
      expect.stringContaining("render: Error: drawing failed"),
    );
    broken = false;
    fireEvent.click(screen.getByRole("button", { name: "Tentar de novo" }));
    expect(screen.getByText("desenhado")).toBeVisible();
  });
});
