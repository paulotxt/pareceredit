import { fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import "@/i18n";
import {
  clearCache,
  fetchPreferences,
  openAppFolder,
  pickFolder,
  setCacheLimit,
  setFfmpegFolder,
  setPreferredEncoder,
} from "@/lib/backend";
import type { PreferencesView } from "@/lib/types";

import { PreferencesSettings } from "./PreferencesSettings";

vi.mock("@/lib/backend");

const VIEW: PreferencesView = {
  folders: {
    config: "C:\\Users\\ana\\AppData\\Roaming\\ParecerEdit",
    cache: "C:\\Users\\ana\\AppData\\Local\\ParecerEdit\\cache",
    models: "C:\\Users\\ana\\AppData\\Local\\ParecerEdit\\models",
    logs: "C:\\Users\\ana\\AppData\\Local\\ParecerEdit\\logs",
  },
  cache: { usedMb: 2560, files: 42, limitGb: 20 },
  ffmpeg: {
    origin: "bundled",
    path: "C:\\Program Files\\ParecerEdit\\ffmpeg\\ffmpeg.exe",
    version: "ffmpeg version 7.1",
    folder: null,
    skipped: null,
    restartNeeded: false,
  },
  encoders: [
    { name: "h264_nvenc", hardware: true },
    { name: "libopenh264", hardware: false },
  ],
  preferredEncoder: null,
  damagedCopies: [],
};

describe("PreferencesSettings", () => {
  beforeEach(() => {
    vi.mocked(fetchPreferences).mockResolvedValue(VIEW);
  });

  it("shows the folders, the cache and the FFmpeg in use", async () => {
    render(<PreferencesSettings />);
    expect(await screen.findByText("Em uso: 2,5 GB em 42 arquivos.")).toBeVisible();
    expect(
      screen.getByText("Em uso: o FFmpeg instalado com o ParecerEdit (ffmpeg version 7.1)"),
    ).toBeVisible();
    fireEvent.click(screen.getByRole("button", { name: "Abrir a pasta: Registros" }));
    expect(openAppFolder).toHaveBeenCalledWith("logs");
  });

  it("tells the user about a damaged configuration file and where its copy is", async () => {
    const copy = "C:\\Users\\ana\\AppData\\Roaming\\ParecerEdit\\settings.json.damaged";
    vi.mocked(fetchPreferences).mockResolvedValue({ ...VIEW, damagedCopies: [copy] });
    render(<PreferencesSettings />);
    const alert = await screen.findByRole("alert");
    expect(alert).toHaveTextContent("estava danificado");
    expect(alert).toHaveTextContent(copy);
  });

  it("says nothing about damaged files when there are none", async () => {
    render(<PreferencesSettings />);
    await screen.findByText("Em uso: 2,5 GB em 42 arquivos.");
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("changes the limit and the encoder, and clears the cache after a confirmation", async () => {
    vi.mocked(setCacheLimit).mockResolvedValue({ ...VIEW, cache: { ...VIEW.cache, limitGb: 50 } });
    vi.mocked(clearCache).mockResolvedValue({
      ...VIEW,
      cache: { usedMb: 0, files: 0, limitGb: 50 },
    });
    vi.mocked(setPreferredEncoder).mockResolvedValue({ ...VIEW, preferredEncoder: "libopenh264" });
    render(<PreferencesSettings />);
    fireEvent.change(await screen.findByLabelText("Limite"), { target: { value: "50" } });
    expect(setCacheLimit).toHaveBeenCalledWith(50);
    fireEvent.change(screen.getByLabelText("Encoder preferido"), {
      target: { value: "libopenh264" },
    });
    expect(setPreferredEncoder).toHaveBeenCalledWith("libopenh264");

    fireEvent.click(screen.getByRole("button", { name: "Limpar cache" }));
    expect(clearCache).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole("button", { name: "Apagar o cache agora" }));
    expect(clearCache).toHaveBeenCalled();
    expect(await screen.findByText("O cache está vazio.")).toBeVisible();
  });

  it("uses a folder of FFmpeg from the next start", async () => {
    vi.mocked(pickFolder).mockResolvedValue("C:\\ferramentas\\ffmpeg");
    vi.mocked(setFfmpegFolder).mockResolvedValue({
      ...VIEW,
      ffmpeg: { ...VIEW.ffmpeg, folder: "C:\\ferramentas\\ffmpeg", restartNeeded: true },
    });
    render(<PreferencesSettings />);
    fireEvent.click(await screen.findByRole("button", { name: "Usar meu FFmpeg…" }));
    expect(await screen.findByText("Vale na próxima vez que o ParecerEdit abrir.")).toBeVisible();
    expect(setFfmpegFolder).toHaveBeenCalledWith("C:\\ferramentas\\ffmpeg");
    expect(screen.getByRole("button", { name: "Voltar ao FFmpeg do ParecerEdit" })).toBeVisible();
  });
});
