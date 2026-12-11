import { fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import "@/i18n";
import { relinkAsset, relinkFromFolder } from "@/lib/backend";
import { makeAsset } from "@/test/fixtures";

import { InfoPanel } from "./InfoPanel";

vi.mock("@/lib/backend");

describe("Relink", () => {
  beforeEach(() => {
    vi.mocked(relinkAsset).mockResolvedValue();
  });

  it("offers to find a missing file, by itself or in a folder", async () => {
    vi.mocked(relinkFromFolder).mockResolvedValue({
      relinked: 2,
      stillMissing: 1,
      unreadable: ["D:\\gravações\\trancado: Acesso negado"],
    });
    render(<InfoPanel asset={makeAsset({ id: 7, missing: true })} />);
    fireEvent.click(screen.getByRole("button", { name: "Localizar o arquivo…" }));
    expect(relinkAsset).toHaveBeenCalledWith(7);

    fireEvent.click(screen.getByRole("button", { name: "Procurar numa pasta…" }));
    expect(
      await screen.findByText(/2 arquivos reencontrados\. 1 continua ausente\./),
    ).toBeVisible();
    expect(screen.getByText("1 item não pôde ser lido na busca:")).toBeVisible();
    expect(screen.getByText("D:\\gravações\\trancado: Acesso negado")).toBeVisible();
  });

  it("says nothing when the user gives up choosing the folder", async () => {
    vi.mocked(relinkFromFolder).mockResolvedValue(null);
    render(<InfoPanel asset={makeAsset({ missing: true })} />);
    fireEvent.click(screen.getByRole("button", { name: "Procurar numa pasta…" }));
    await vi.waitFor(() => expect(relinkFromFolder).toHaveBeenCalled());
    expect(screen.queryByText(/reencontrad/)).toBeNull();
  });

  it("is not offered for a file that is where it was imported from", () => {
    render(<InfoPanel asset={makeAsset({ missing: false })} />);
    expect(screen.queryByRole("button", { name: "Localizar o arquivo…" })).toBeNull();
  });
});
