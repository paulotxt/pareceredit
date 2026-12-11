import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import ptBR from "@/i18n/locales/pt-BR.json";
import {
  defaultBatchFolder,
  deleteRecipe,
  fetchCaptionTemplates,
  loadRecipes,
  pickBatchInputs,
  saveRecipe,
  startBatch,
} from "@/lib/backend";
import type { RecipeView, RecipesView as Recipes } from "@/lib/types";
import { useAppStore } from "@/store/app";
import { makeTask } from "@/test/fixtures";

import { RecipesView } from "./RecipesView";

vi.mock("@/lib/backend");

const REELS: RecipeView = {
  name: "Reels",
  cuts: "dynamic",
  transcribe: true,
  captions: null,
  audio: { preset: "podcast", denoiseDb: 20, targetLufs: -14 },
  export: { preset: "vertical", frameRate: null, quality: null, bitrateKbps: null },
};

function listed(recipes: RecipeView[], broken: string[] = []): Recipes {
  return { recipes, broken };
}

describe("RecipesView", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    useAppStore.setState(useAppStore.getInitialState(), true);
    vi.mocked(fetchCaptionTemplates).mockResolvedValue([]);
  });

  it("lists the recipes, with the ones that cannot be read", async () => {
    vi.mocked(loadRecipes).mockResolvedValue(listed([REELS], ["futura.json: newer"]));
    render(<RecipesView />);
    expect(
      await screen.findByText("Cortes dinâmicos · Transcrição · Podcast · Vertical 1080 × 1920"),
    ).toBeVisible();
    expect(screen.getByRole("alert")).toHaveTextContent("futura.json: newer");
  });

  it("saves a new recipe with the chosen steps", async () => {
    vi.mocked(loadRecipes).mockResolvedValue(listed([]));
    vi.mocked(saveRecipe).mockResolvedValue(listed([REELS]));
    render(<RecipesView />);
    expect(await screen.findByText(ptBR.sections.recipes.empty)).toBeVisible();
    fireEvent.click(screen.getByRole("button", { name: ptBR.recipes.new }));
    fireEvent.change(screen.getByLabelText(ptBR.recipes.name), { target: { value: "Aulas" } });
    fireEvent.change(screen.getByLabelText(ptBR.recipes.cuts), { target: { value: "soft" } });
    fireEvent.click(screen.getByLabelText(ptBR.recipes.audio));
    fireEvent.change(screen.getByLabelText(ptBR.export.preset), {
      target: { value: "quick_test" },
    });
    fireEvent.click(screen.getByRole("button", { name: ptBR.recipes.save }));
    expect(saveRecipe).toHaveBeenCalledExactlyOnceWith(
      {
        name: "Aulas",
        cuts: "soft",
        transcribe: false,
        captions: null,
        audio: null,
        export: { preset: "quick_test", frameRate: null, quality: null, bitrateKbps: null },
      },
      false,
    );
    expect(
      await screen.findByText("Cortes dinâmicos · Transcrição · Podcast · Vertical 1080 × 1920"),
    ).toBeVisible();
  });

  it("deletes a recipe only on the second click", async () => {
    vi.mocked(loadRecipes).mockResolvedValue(listed([REELS]));
    vi.mocked(deleteRecipe).mockResolvedValue(listed([]));
    render(<RecipesView />);
    fireEvent.click(await screen.findByRole("button", { name: "Excluir a receita Reels" }));
    expect(deleteRecipe).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole("button", { name: "Confirmar exclusão de Reels" }));
    expect(deleteRecipe).toHaveBeenCalledExactlyOnceWith("Reels");
    expect(await screen.findByText(ptBR.sections.recipes.empty)).toBeVisible();
  });

  it("runs a batch and shows each file as it ends", async () => {
    vi.mocked(loadRecipes).mockResolvedValue(listed([REELS]));
    vi.mocked(pickBatchInputs).mockResolvedValue(["C:\\vídeos\\aulas"]);
    vi.mocked(defaultBatchFolder).mockResolvedValue("C:\\vídeos\\aulas\\editados");
    vi.mocked(startBatch).mockResolvedValue(9);
    render(<RecipesView />);
    const start = await screen.findByRole("button", { name: ptBR.batch.start });
    expect(start).toBeDisabled();
    fireEvent.click(screen.getByRole("button", { name: ptBR.batch.addFolder }));
    expect(await screen.findByText("C:\\vídeos\\aulas\\editados")).toBeVisible();
    fireEvent.click(start);
    await waitFor(() =>
      expect(startBatch).toHaveBeenCalledExactlyOnceWith(
        ["C:\\vídeos\\aulas"],
        "Reels",
        "C:\\vídeos\\aulas\\editados",
      ),
    );

    const store = useAppStore.getState();
    store.upsertTask(makeTask({ id: 9, kind: "batch", subject: "Reels", progress: 0.5 }));
    store.addBatchFile({
      task: 9,
      index: 1,
      total: 2,
      input: "C:\\vídeos\\aulas\\cortado.mp4",
      status: "failed",
      output: null,
      failure: "truncated",
      error: "the file is cut short or damaged",
    });
    expect(await screen.findByText("Processando: 1 de 2 arquivos")).toBeVisible();
    expect(screen.getByText("O arquivo está incompleto ou danificado.")).toBeVisible();
    expect(screen.getByText("Detalhe técnico: the file is cut short or damaged")).toBeVisible();
    store.addBatchFile({
      task: 9,
      index: 2,
      total: 2,
      input: "C:\\vídeos\\aulas\\aula 1.mp4",
      status: "done",
      output: "C:\\vídeos\\aulas\\editados\\aula 1 - Reels.mp4",
      failure: null,
      error: null,
    });
    store.upsertTask(
      makeTask({ id: 9, kind: "batch", subject: "Reels", status: "failed", error: "1 of 2" }),
    );
    expect(await screen.findByText("O lote terminou com falhas: 1 of 2")).toBeVisible();
    expect(screen.getByText(/Exportado — C:\\vídeos\\aulas\\aula 1\.mp4/)).toBeVisible();
  });
});
