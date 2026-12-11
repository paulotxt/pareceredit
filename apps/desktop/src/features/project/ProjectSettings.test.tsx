import { fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import "@/i18n";
import { fetchProjectSettings, loadGlossary, renameProject } from "@/lib/backend";

import { ProjectSettings } from "./ProjectSettings";

vi.mock("@/lib/backend");

const VIEW = {
  name: "Entrevista",
  path: "C:\\projetos\\ação\\entrevista.autoedit",
  createdAt: 1_765_000_000,
  appVersion: "1.0.0",
  schemaVersion: 5,
};

describe("ProjectSettings", () => {
  beforeEach(() => {
    vi.mocked(fetchProjectSettings).mockResolvedValue(VIEW);
    vi.mocked(loadGlossary).mockResolvedValue(["Ceuma"]);
    vi.mocked(renameProject).mockResolvedValue({ ...VIEW, name: "Entrevista final" });
  });

  it("renames the project and shows its terms and its file", async () => {
    render(<ProjectSettings onClose={vi.fn()} />);
    const name = await screen.findByLabelText("Nome do projeto");
    const rename = screen.getByRole("button", { name: "Renomear" });
    expect(rename).toBeDisabled();
    expect(screen.getByText(VIEW.path)).toBeVisible();
    expect(await screen.findByDisplayValue("Ceuma")).toBeVisible();
    fireEvent.change(name, { target: { value: "  Entrevista final " } });
    fireEvent.click(rename);
    expect(renameProject).toHaveBeenCalledWith("  Entrevista final ");
    expect(await screen.findByDisplayValue("Entrevista final")).toBeVisible();
    fireEvent.change(name, { target: { value: "   " } });
    expect(rename).toBeDisabled();
  });

  it("closes with Esc and says when it cannot be read", async () => {
    vi.mocked(fetchProjectSettings).mockResolvedValue(null);
    const onClose = vi.fn();
    render(<ProjectSettings onClose={onClose} />);
    expect(
      await screen.findByText("Não foi possível ler as configurações do projeto."),
    ).toBeVisible();
    fireEvent.keyDown(window, { key: "Escape" });
    expect(onClose).toHaveBeenCalled();
  });
});
