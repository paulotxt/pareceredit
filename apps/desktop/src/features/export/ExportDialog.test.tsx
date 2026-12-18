import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import ptBR from "@/i18n/locales/pt-BR.json";
import { DEFAULT_EXPORT_OPTIONS } from "@/store/ui";

import { ExportDialog, formatRate, readOptions } from "./ExportDialog";

describe("export options", () => {
  it("reads the form back into what the Rust side takes", () => {
    expect(readOptions("1080p", "source", "preset", 20)).toEqual({
      preset: "1080p",
      frameRate: null,
      quality: null,
      bitrateKbps: null,
    });
    expect(readOptions("vertical", "3", "quality", 60)).toEqual({
      preset: "vertical",
      frameRate: [30_000, 1_001],
      quality: 51,
      bitrateKbps: null,
    });
    expect(readOptions("4k", "2", "bitrate", 12_345.6)).toEqual({
      preset: "4k",
      frameRate: [25, 1],
      quality: null,
      bitrateKbps: 12_346,
    });
  });

  it("for the sequence, says what the export of several videos does", () => {
    render(
      <ExportDialog
        options={DEFAULT_EXPORT_OPTIONS}
        sequence
        onExport={vi.fn()}
        onClose={vi.fn()}
      />,
    );
    expect(screen.getByRole("dialog", { name: ptBR.export.sequenceTitle })).toBeTruthy();
    expect(screen.getByText(ptBR.export.sequenceHint)).toBeTruthy();
    // The rate given by no option is the one of the sequence, not of a video.
    expect(screen.getByRole("option", { name: ptBR.export.sequenceRate })).toBeTruthy();
    expect(screen.queryByRole("option", { name: ptBR.export.sourceRate })).toBeNull();
  });

  it("writes rates as people read them", () => {
    expect(formatRate([25, 1])).toBe("25");
    expect(formatRate([30_000, 1_001])).toBe("29,970");
  });

  it("starts from the last choice and is closed by Escape", () => {
    const onExport = vi.fn();
    const onClose = vi.fn();
    render(
      <ExportDialog
        options={{ ...DEFAULT_EXPORT_OPTIONS, bitrateKbps: 4_000 }}
        onExport={onExport}
        onClose={onClose}
      />,
    );
    expect(screen.getByLabelText(ptBR.export.bitrateValue)).toHaveValue(4_000);
    fireEvent.change(screen.getByLabelText(ptBR.export.frameRate), { target: { value: "2" } });
    fireEvent.click(screen.getByRole("button", { name: ptBR.export.confirm }));
    expect(onExport).toHaveBeenCalledExactlyOnceWith({
      preset: "original",
      frameRate: [25, 1],
      quality: null,
      bitrateKbps: 4_000,
    });
    fireEvent.keyDown(window, { key: "Escape" });
    expect(onClose).toHaveBeenCalledOnce();
  });

  it("warns about the resolution available for the chosen preset", async () => {
    const upscaleFor = vi.fn((preset: string) =>
      Promise.resolve(
        preset === "vertical"
          ? { format: 1.776, zooms: [2.1, 2.664] }
          : { format: null, zooms: [] },
      ),
    );
    render(
      <ExportDialog
        options={DEFAULT_EXPORT_OPTIONS}
        onExport={vi.fn()}
        onClose={vi.fn()}
        upscaleFor={upscaleFor}
      />,
    );
    expect(upscaleFor).toHaveBeenLastCalledWith(DEFAULT_EXPORT_OPTIONS.preset);
    expect(screen.queryByRole("status")).toBeNull();
    fireEvent.change(screen.getByLabelText(ptBR.export.preset), {
      target: { value: "vertical" },
    });
    expect(await screen.findByRole("status")).toHaveTextContent(
      "O formato amplia a imagem 1,78× para caber na saída.",
    );
    expect(screen.getByRole("status")).toHaveTextContent(
      "2 zooms passam da resolução disponível: ampliação de até 2,66×.",
    );
  });
});
