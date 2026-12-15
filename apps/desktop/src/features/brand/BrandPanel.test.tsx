import { act, fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import ptBR from "@/i18n/locales/pt-BR.json";
import {
  applyBrandKit,
  createBrandKit,
  deleteBrandKit,
  fetchCaptionTemplates,
  loadAssetBrand,
  loadBrandKits,
  loadFonts,
  removeBrandKit,
  saveBrandKit,
  type BrandKit,
} from "@/lib/backend";
import { useAppStore } from "@/store/app";
import { makeAsset, makeProject } from "@/test/fixtures";

import { BrandPanel, glossaryFrom, opaque, withAlpha } from "./BrandPanel";

vi.mock("@/lib/backend");

function kit(overrides: Partial<BrandKit> = {}): BrandKit {
  return {
    version: 1,
    id: "acme",
    name: "Acme",
    colours: {
      primary: "#1F2A44FF",
      secondary: "#000000FF",
      text: "#FFFFFFFF",
      accent: "#FFC82EFF",
    },
    fonts: [],
    logo: null,
    intro: null,
    outro: null,
    template: { base: "minimalista", fontFamily: null, text: null, outline: null, highlight: null },
    glossary: ["Acme"],
    ...overrides,
  };
}

const TEMPLATE = JSON.stringify({ id: "minimalista", name: "Minimalista" });

/** Renders the panel and lets the kits and the applied kit arrive. */
async function show(asset = makeAsset({ id: 1 })) {
  const view = render(<BrandPanel asset={asset} />);
  await act(async () => {});
  return view;
}

describe("brand kit helpers", () => {
  it("turns kit colours into colour inputs and back", () => {
    expect(opaque("#1F2A44FF")).toBe("#1f2a44");
    expect(withAlpha("#1f2a44")).toBe("#1F2A44FF");
  });

  it("reads one glossary term per line", () => {
    expect(glossaryFrom(" Acme \r\n\nParecerEdit\n")).toEqual(["Acme", "ParecerEdit"]);
  });
});

describe("BrandPanel", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    useAppStore.setState(useAppStore.getInitialState(), true);
    useAppStore.getState().setProject(makeProject([makeAsset({ id: 1 })]));
    vi.mocked(fetchCaptionTemplates).mockResolvedValue([TEMPLATE]);
    vi.mocked(loadFonts).mockResolvedValue();
    vi.mocked(loadBrandKits).mockResolvedValue([kit()]);
    vi.mocked(loadAssetBrand).mockResolvedValue(null);
  });

  it("applies a kit to the video and takes it off", async () => {
    const applied = { kitId: "acme", kitName: "Acme", missing: false };
    vi.mocked(applyBrandKit).mockResolvedValue(applied);
    vi.mocked(removeBrandKit).mockResolvedValue(null);
    await show();
    expect(screen.getByText(ptBR.brand.noneApplied)).toBeVisible();
    await act(async () => {
      fireEvent.click(screen.getByRole("button", { name: ptBR.brand.apply }));
    });
    expect(applyBrandKit).toHaveBeenCalledExactlyOnceWith(1, "acme");
    expect(screen.getByText("Kit aplicado: Acme")).toBeVisible();
    await act(async () => {
      fireEvent.click(screen.getByRole("button", { name: ptBR.brand.remove }));
    });
    expect(removeBrandKit).toHaveBeenCalledExactlyOnceWith(1);
    expect(screen.getByText(ptBR.brand.noneApplied)).toBeVisible();
  });

  it("warns when the applied kit is gone", async () => {
    vi.mocked(loadAssetBrand).mockResolvedValue({ kitId: "x", kitName: "X", missing: true });
    await show();
    expect(screen.getByRole("alert")).toHaveTextContent(ptBR.brand.missing);
  });

  it("creates a kit and saves its edits, glossary included", async () => {
    vi.mocked(loadBrandKits).mockResolvedValue([]);
    vi.mocked(createBrandKit).mockResolvedValue(kit({ id: "novo", name: "Novo", glossary: [] }));
    vi.mocked(saveBrandKit).mockImplementation((saved) => Promise.resolve(saved));
    await show();
    expect(screen.getByText(ptBR.brand.empty)).toBeVisible();
    fireEvent.change(screen.getByLabelText(ptBR.brand.newName), { target: { value: " Novo " } });
    await act(async () => {
      fireEvent.click(screen.getByRole("button", { name: ptBR.brand.create }));
    });
    expect(createBrandKit).toHaveBeenCalledExactlyOnceWith("Novo");

    const save = screen.getByRole("button", { name: ptBR.brand.save });
    expect(save).toBeDisabled();
    fireEvent.change(screen.getByLabelText(ptBR.brand.glossary), {
      target: { value: "Acme\n\nParecerEdit" },
    });
    fireEvent.change(screen.getByLabelText(ptBR.brand.colours.accent), {
      target: { value: "#00ff00" },
    });
    await act(async () => {
      fireEvent.click(save);
    });
    expect(saveBrandKit).toHaveBeenCalledExactlyOnceWith(
      expect.objectContaining({
        id: "novo",
        glossary: ["Acme", "ParecerEdit"],
        colours: expect.objectContaining({ accent: "#00FF00FF" }),
      }),
    );
    expect(save).toBeDisabled();
  });

  it("asks before deleting a kit", async () => {
    vi.mocked(deleteBrandKit).mockResolvedValue(true);
    await show();
    fireEvent.click(screen.getByRole("button", { name: ptBR.brand.delete }));
    expect(deleteBrandKit).not.toHaveBeenCalled();
    await act(async () => {
      fireEvent.click(screen.getByRole("button", { name: "Confirmar: apagar Acme" }));
    });
    expect(deleteBrandKit).toHaveBeenCalledExactlyOnceWith("acme");
    expect(screen.getByText(ptBR.brand.empty)).toBeVisible();
  });
});
