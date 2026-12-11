import { fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import "@/i18n";
import { checkForUpdate, fetchUpdater, installUpdate } from "@/lib/backend";

import { UpdateSettings } from "./UpdateSettings";

vi.mock("@/lib/backend");

describe("UpdateSettings", () => {
  beforeEach(() => {
    vi.mocked(fetchUpdater).mockResolvedValue({ available: true, currentVersion: "1.0.0" });
  });

  it("shows nothing in a build without the update key", async () => {
    vi.mocked(fetchUpdater).mockResolvedValue({ available: false, currentVersion: "1.0.0" });
    const { container } = render(<UpdateSettings />);
    await vi.waitFor(() => expect(fetchUpdater).toHaveBeenCalled());
    expect(container).toBeEmptyDOMElement();
  });

  it("checks only when asked and says when this is the newest version", async () => {
    vi.mocked(checkForUpdate).mockResolvedValue(null);
    render(<UpdateSettings />);
    expect(await screen.findByText("Versão instalada: 1.0.0")).toBeVisible();
    expect(checkForUpdate).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole("button", { name: "Procurar atualização" }));
    expect(await screen.findByText("Esta é a versão mais recente.")).toBeVisible();
    expect(installUpdate).not.toHaveBeenCalled();
  });

  it("offers a newer version and installs it on request", async () => {
    vi.mocked(checkForUpdate).mockResolvedValue({ version: "1.1.0", notes: "Correções." });
    render(<UpdateSettings />);
    fireEvent.click(await screen.findByRole("button", { name: "Procurar atualização" }));
    expect(await screen.findByText("A versão 1.1.0 está disponível.")).toBeVisible();
    expect(screen.getByText("Correções.")).toBeVisible();
    fireEvent.click(screen.getByRole("button", { name: "Baixar e instalar" }));
    expect(installUpdate).toHaveBeenCalled();
  });

  it("keeps quiet when the check failed, which the backend reports", async () => {
    vi.mocked(checkForUpdate).mockResolvedValue(undefined);
    render(<UpdateSettings />);
    fireEvent.click(await screen.findByRole("button", { name: "Procurar atualização" }));
    await vi.waitFor(() => expect(checkForUpdate).toHaveBeenCalled());
    expect(screen.queryByText("Esta é a versão mais recente.")).toBeNull();
  });
});
