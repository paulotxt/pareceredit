import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import "@/i18n";

import { CommandPalette, matching, type PaletteCommand } from "./CommandPalette";

const command = (id: string, label: string): PaletteCommand => ({ id, label, run: vi.fn() });

describe("matching", () => {
  const all = [command("a", "Ir para: Configurações"), command("b", "Exportar o vídeo")];

  it("finds every word, without case or accents", () => {
    expect(matching(all, "").map((c) => c.id)).toEqual(["a", "b"]);
    expect(matching(all, "CONFIGURACOES").map((c) => c.id)).toEqual(["a"]);
    expect(matching(all, "video exp").map((c) => c.id)).toEqual(["b"]);
    expect(matching(all, "nada")).toEqual([]);
  });
});

describe("CommandPalette", () => {
  it("chooses with the arrows, runs with Enter and closes with Esc", () => {
    const commands = [command("a", "Primeiro"), command("b", "Segundo")];
    const onClose = vi.fn();
    render(<CommandPalette commands={commands} onClose={onClose} />);
    const search = screen.getByRole("combobox");
    fireEvent.keyDown(search, { key: "ArrowDown" });
    expect(screen.getByRole("option", { name: "Segundo" })).toHaveAttribute(
      "aria-selected",
      "true",
    );
    fireEvent.keyDown(search, { key: "ArrowDown" });
    fireEvent.keyDown(search, { key: "Enter" });
    expect(commands[0]?.run).toHaveBeenCalled();
    expect(onClose).toHaveBeenCalledTimes(1);
    fireEvent.keyDown(search, { key: "Escape" });
    expect(onClose).toHaveBeenCalledTimes(2);
  });

  it("says so when nothing matches", () => {
    render(<CommandPalette commands={[command("a", "Primeiro")]} onClose={vi.fn()} />);
    fireEvent.change(screen.getByRole("combobox"), { target: { value: "zzz" } });
    expect(screen.getByText("Nenhum comando com esse nome.")).toBeVisible();
  });
});
