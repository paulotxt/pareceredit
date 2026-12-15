import { act, fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import {
  addFrameHold,
  addWordZoom,
  setColour,
  setFrameFormat,
  setWordZoom,
  zoomMarkedWords,
} from "@/lib/backend";
import { useAppStore } from "@/store/app";
import { playhead } from "@/store/playhead";
import { makeAsset, makeProject } from "@/test/fixtures";

import { ImagePanel } from "./ImagePanel";
import type { Frame } from "./types";

vi.mock("@/lib/backend");

function frame(overrides: Partial<Frame> = {}): Frame {
  return {
    assetId: 1,
    preset: "1080p",
    sourceWidth: 1920,
    sourceHeight: 1080,
    format: { aspect: "9:16", mode: "center" },
    facesAvailable: false,
    effectiveAspect: "9:16",
    outputWidth: 1080,
    outputHeight: 1920,
    formatUpscale: 1.776,
    holds: [{ id: 5, startMs: 2000, endMs: 4000, x: 0.2, y: 0.5 }],
    zooms: [
      {
        id: 9,
        wordId: 3,
        word: "ação",
        startMs: 1000,
        endMs: 1400,
        scale: 1.5,
        style: "smooth",
        point: null,
        auto: true,
        cut: false,
        upscale: 2.66,
      },
      {
        id: 10,
        wordId: 4,
        word: "cortada",
        startMs: 5000,
        endMs: 5400,
        scale: 1.25,
        style: "punch",
        point: null,
        auto: false,
        cut: true,
        upscale: null,
      },
    ],
    windows: [],
    colour: null,
    colourTableUrl: null,
    colourTableSize: 65,
    colourError: null,
    hdr: false,
    ...overrides,
  };
}

describe("ImagePanel", () => {
  const asset = makeAsset({ id: 1 });

  beforeEach(() => {
    vi.clearAllMocks();
    useAppStore.setState(useAppStore.getInitialState(), true);
    useAppStore.getState().setProject(makeProject([asset]));
    useAppStore.getState().selectAsset(1);
    useAppStore.getState().setTranscript({
      assetId: 1,
      model: "base",
      words: [
        {
          id: 3,
          text: "ação",
          startMs: 1000,
          endMs: 1400,
          confidence: 1,
          filler: false,
          removed: false,
          suggestion: null,
        },
      ],
    });
    playhead.seconds = 0;
  });

  it("says how much the format and each zoom enlarge the picture (S9-A2)", () => {
    useAppStore.getState().setFrame(frame());
    render(<ImagePanel asset={asset} />);
    expect(
      screen.getByText("A imagem será ampliada 1,78× para caber na saída."),
    ).toBeInTheDocument();
    expect(
      screen.getByText("Passa da resolução disponível: a imagem será ampliada 2,66× no pico."),
    ).toBeInTheDocument();
    expect(screen.getAllByText(/Passa da resolução disponível/)).toHaveLength(1);
    expect(screen.getByText("Saída com o preset atual: 1080×1920")).toBeInTheDocument();
    expect(screen.getByText(/A palavra foi cortada/)).toBeInTheDocument();
  });

  it("has no face option: the face model is not installed (B8)", () => {
    useAppStore.getState().setFrame(frame());
    render(<ImagePanel asset={asset} />);
    expect(screen.queryByText(/rosto/i)).not.toBeInTheDocument();
    fireEvent.change(screen.getByLabelText("Proporção da saída"), { target: { value: "1:1" } });
    expect(setFrameFormat).toHaveBeenCalledWith(1, "1:1");
    fireEvent.change(screen.getByLabelText("Proporção da saída"), { target: { value: "source" } });
    expect(setFrameFormat).toHaveBeenCalledWith(1, null);
  });

  it("says when the Vertical preset wins over the format", () => {
    useAppStore.getState().setFrame(frame({ format: { aspect: "4:5", mode: "center" } }));
    render(<ImagePanel asset={asset} />);
    expect(screen.getByText(/O preset Vertical da exportação usa 9:16/)).toBeInTheDocument();
  });

  it("fixes the framing at the cursor, only with a format", () => {
    playhead.seconds = 7.25;
    useAppStore.getState().setFrame(frame());
    const { unmount } = render(<ImagePanel asset={asset} />);
    fireEvent.click(screen.getByRole("button", { name: "Fixar enquadramento no cursor" }));
    expect(addFrameHold).toHaveBeenCalledWith(1, 7250, 9250, 0.5, 0.5);
    unmount();
    useAppStore.getState().setFrame(frame({ format: null, effectiveAspect: null }));
    render(<ImagePanel asset={asset} />);
    expect(screen.getByText("Escolha um formato para enquadrar a imagem.")).toBeInTheDocument();
  });

  it("zooms on the word under the cursor, and says when there is none", () => {
    useAppStore.getState().setFrame(frame());
    render(<ImagePanel asset={asset} />);
    playhead.seconds = 3;
    fireEvent.click(screen.getByRole("button", { name: "Zoom na palavra do cursor" }));
    expect(addWordZoom).not.toHaveBeenCalled();
    expect(screen.getByText("Nenhuma palavra mantida no cursor.")).toBeInTheDocument();
    playhead.seconds = 1.2;
    fireEvent.click(screen.getByRole("button", { name: "Zoom na palavra do cursor" }));
    expect(addWordZoom).toHaveBeenCalledWith(1, 3, { scale: 1.25, style: "smooth", point: null });
    fireEvent.click(screen.getByRole("button", { name: "Zoom nas palavras marcadas" }));
    expect(zoomMarkedWords).toHaveBeenCalledWith(1);
  });

  it("sends a scale out of range as typed: it is refused, never clamped", () => {
    useAppStore.getState().setFrame(frame());
    render(<ImagePanel asset={asset} />);
    const [scale] = screen.getAllByLabelText("Escala (×)");
    if (scale === undefined) throw new Error("no scale field");
    // An emptied field sends nothing.
    fireEvent.change(scale, { target: { value: "" } });
    fireEvent.keyDown(scale, { key: "Enter" });
    expect(setWordZoom).not.toHaveBeenCalled();
    fireEvent.change(scale, { target: { value: "2.5" } });
    fireEvent.keyDown(scale, { key: "Enter" });
    expect(setWordZoom).toHaveBeenCalledWith(1, 9, { scale: 2.5, style: "smooth", point: null });
  });

  it("changes the colour one value at a time, and takes it away", () => {
    useAppStore.getState().setFrame(
      frame({
        colour: {
          lut: { sha256: "ab", title: "Quente", size: 33 },
          intensity: 70,
          exposure: 0,
          contrast: 0,
          saturation: 100,
        },
      }),
    );
    render(<ImagePanel asset={asset} />);
    expect(screen.getByText("LUT: Quente (33³)")).toBeInTheDocument();
    const exposure = screen.getByLabelText("Exposição (EV)");
    fireEvent.change(exposure, { target: { value: "1" } });
    fireEvent.blur(exposure);
    expect(setColour).toHaveBeenCalledWith(1, {
      lut: { sha256: "ab", title: "Quente", size: 33 },
      intensity: 70,
      exposure: 1,
      contrast: 0,
      saturation: 100,
    });
    fireEvent.click(screen.getByRole("button", { name: "Tirar a cor" }));
    expect(setColour).toHaveBeenLastCalledWith(1, null);
  });

  it("says when the LUT of the colour is gone", () => {
    useAppStore
      .getState()
      .setFrame(
        frame({ colourError: 'the LUT "Quente" is not in the LUT folder: import it again' }),
      );
    render(<ImagePanel asset={asset} />);
    expect(screen.getByRole("alert")).toHaveTextContent(/A cor não aparece na prévia/);
  });

  it("says that an HDR source is exported in SDR", () => {
    useAppStore.getState().setFrame(frame({ hdr: true }));
    render(<ImagePanel asset={asset} />);
    expect(screen.getByText(/Vídeo HDR: a exportação sai em SDR/)).toBeInTheDocument();
    // An SDR source says nothing.
    act(() => useAppStore.getState().setFrame(frame()));
    expect(screen.queryByText(/Vídeo HDR/)).toBeNull();
  });
});
