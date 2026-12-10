import { act, fireEvent, render, screen, within } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import i18n from "@/i18n";
import ptBR from "@/i18n/locales/pt-BR.json";
import {
  downloadModel,
  fetchModels,
  pickModelToImport,
  removeModel,
  selectModel,
} from "@/lib/backend";
import type { ModelsView, ModelView } from "@/lib/types";
import { useAppStore } from "@/store/app";
import { makeTask } from "@/test/fixtures";

import { ModelsSettings } from "./ModelsSettings";

vi.mock("@/lib/backend");

function model(id: string, overrides: Partial<ModelView> = {}): ModelView {
  return {
    id,
    sizeMb: 190,
    installed: false,
    downloadedMb: 0,
    minRamGb: 4,
    recommended: false,
    selected: false,
    ...overrides,
  };
}

const VIEW: ModelsView = {
  models: [
    model("small-q5_1", { installed: true, recommended: true, selected: true }),
    model("base-q5_1", { sizeMb: 59, installed: true }),
    model("large-v3-turbo-q5_0", { sizeMb: 574, downloadedMb: 120 }),
  ],
  ramTenthsGb: 157,
  vramTenthsGb: null,
  usesGpu: false,
};

const row = (id: string) =>
  screen
    .getAllByRole("listitem")
    .find((item) => item.textContent?.includes(i18n.t(`models.name.${id}` as never))) ??
  (() => {
    throw new Error(`no row for ${id}`);
  })();

describe("ModelsSettings", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    useAppStore.setState(useAppStore.getInitialState(), true);
    vi.mocked(fetchModels).mockResolvedValue(VIEW);
    vi.mocked(selectModel).mockResolvedValue();
    vi.mocked(removeModel).mockResolvedValue();
  });

  it("describes the machine and each model", async () => {
    render(<ModelsSettings />);
    expect(
      await screen.findByText(
        `${i18n.t("models.machine.noGpu", { ram: "15,7" })} ${ptBR.models.machine.onCpu}`,
      ),
    ).toBeVisible();
    const small = row("small-q5_1");
    expect(small).toHaveTextContent(ptBR.models.status.installed);
    expect(small).toHaveTextContent(ptBR.models.recommended);
    expect(small).toHaveTextContent(ptBR.models.selected);
    expect(row("large-v3-turbo-q5_0")).toHaveTextContent(
      i18n.t("models.status.partial", { done: 120, size: 574 }),
    );
  });

  it("uses, downloads, resumes and removes models", async () => {
    render(<ModelsSettings />);
    await screen.findAllByRole("listitem");
    fireEvent.click(within(row("base-q5_1")).getByRole("button", { name: ptBR.models.use }));
    expect(selectModel).toHaveBeenCalledExactlyOnceWith("base-q5_1");
    // The model in use has nothing to choose.
    expect(
      within(row("small-q5_1")).queryByRole("button", { name: ptBR.models.use }),
    ).not.toBeInTheDocument();
    fireEvent.click(
      within(row("large-v3-turbo-q5_0")).getByRole("button", { name: ptBR.models.resume }),
    );
    expect(downloadModel).toHaveBeenCalledExactlyOnceWith("large-v3-turbo-q5_0");
    fireEvent.click(within(row("base-q5_1")).getByRole("button", { name: ptBR.models.remove }));
    expect(removeModel).toHaveBeenCalledExactlyOnceWith("base-q5_1");
    fireEvent.click(screen.getByRole("button", { name: ptBR.models.import }));
    expect(pickModelToImport).toHaveBeenCalledOnce();
  });

  it("follows a download in progress and reads the models again when it ends", async () => {
    render(<ModelsSettings />);
    await screen.findAllByRole("listitem");
    expect(fetchModels).toHaveBeenCalledTimes(1);
    act(() => {
      useAppStore
        .getState()
        .upsertTask(
          makeTask({ id: 7, kind: "model", subject: "large-v3-turbo-q5_0", progress: 0.5 }),
        );
    });
    expect(row("large-v3-turbo-q5_0")).toHaveTextContent(
      i18n.t("models.status.working", { percent: 50 }),
    );
    // No second download while one runs.
    expect(
      within(row("large-v3-turbo-q5_0")).queryByRole("button", { name: ptBR.models.resume }),
    ).not.toBeInTheDocument();
    act(() => {
      useAppStore
        .getState()
        .upsertTask(
          makeTask({ id: 7, kind: "model", subject: "large-v3-turbo-q5_0", status: "succeeded" }),
        );
    });
    await vi.waitFor(() => expect(fetchModels).toHaveBeenCalledTimes(3));
  });

  it("says so when the models cannot be read", async () => {
    const quiet = vi.spyOn(console, "error").mockImplementation(() => {});
    vi.mocked(fetchModels).mockRejectedValue(new Error("disk"));
    render(<ModelsSettings />);
    expect(await screen.findByRole("alert")).toHaveTextContent(ptBR.models.failed);
    quiet.mockRestore();
  });
});
