import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import {
  addMusic,
  adjustDuckRegion,
  deleteOverlay,
  pickMusicFile,
  setDucking,
  setMusicVolume,
  setOverlayPlacement,
} from "@/lib/backend";
import { useAppStore } from "@/store/app";
import { playhead } from "@/store/playhead";
import { makeAsset, makeProject } from "@/test/fixtures";

import { overlayBox } from "./OverlayLayer";
import { TracksPanel } from "./TracksPanel";
import type { Tracks } from "./types";

vi.mock("@/lib/backend");

function tracks(overrides: Partial<Tracks> = {}): Tracks {
  return {
    assetId: 1,
    revision: 4,
    music: [
      {
        id: 21,
        startMs: 0,
        endMs: 30_000,
        trimMs: 0,
        fileMs: 120_000,
        volumeDb: -12,
        fadeInMs: 500,
        fadeOutMs: 2000,
        ducked: true,
        name: "trilha ação.mp3",
        path: "C:\\músicas\\trilha ação.mp3",
        missing: false,
        url: "http://music/21",
        beatsMs: [],
        bpm: null,
      },
    ],
    overlays: [
      {
        id: 31,
        startMs: 10_000,
        endMs: 15_000,
        trimMs: 0,
        fileMs: 0,
        image: true,
        x: 0.88,
        y: 0.12,
        width: 0.18,
        opacity: 1,
        layer: 1,
        aspect: 1,
        name: "logo.png",
        path: "C:\\marca\\logo.png",
        missing: true,
        url: "http://overlay/31",
      },
    ],
    ducking: { enabled: true, depthDb: 15, attackMs: 250, releaseMs: 500 },
    regions: [
      {
        sourceAtUs: 2_000_000,
        attackStartMs: 1750,
        speechStartMs: 2000,
        speechEndMs: 4000,
        releaseEndMs: 4500,
        depthDb: 0,
        adjusted: true,
      },
    ],
    waitingForAnalysis: false,
    inOnedrive: false,
    ...overrides,
  };
}

describe("TracksPanel", () => {
  const asset = makeAsset({ id: 1 });

  beforeEach(() => {
    vi.clearAllMocks();
    useAppStore.setState(useAppStore.getInitialState(), true);
    useAppStore.getState().setProject(makeProject([asset]));
    useAppStore.getState().selectAsset(1);
    playhead.seconds = 0;
  });

  it("lists the music and the overlays, and says which file is missing", () => {
    useAppStore.getState().setTracks(tracks());
    render(<TracksPanel asset={asset} />);
    expect(screen.getByText("trilha ação.mp3")).toBeInTheDocument();
    expect(screen.getByText("logo.png")).toBeInTheDocument();
    expect(screen.getByText(/O arquivo não está em C:\\marca\\logo\.png/)).toBeInTheDocument();
    expect(screen.getByText("1 músicas, 1 sobreposições")).toBeInTheDocument();
  });

  it("sends a typed value once, when Enter is pressed", () => {
    useAppStore.getState().setTracks(tracks());
    render(<TracksPanel asset={asset} />);
    const volume = screen.getByLabelText("Volume (dB)");
    // An emptied field sends nothing.
    fireEvent.change(volume, { target: { value: "" } });
    fireEvent.keyDown(volume, { key: "Enter" });
    fireEvent.change(volume, { target: { value: "-6" } });
    fireEvent.change(volume, { target: { value: "-60" } });
    expect(setMusicVolume).not.toHaveBeenCalled();
    fireEvent.keyDown(volume, { key: "Enter" });
    // Kept inside its range.
    expect(setMusicVolume).toHaveBeenCalledWith(1, 21, -40);
    fireEvent.change(screen.getByLabelText("Profundidade (dB)"), { target: { value: "24" } });
    fireEvent.blur(screen.getByLabelText("Profundidade (dB)"));
    expect(setDucking).toHaveBeenCalledWith(1, {
      enabled: true,
      depthDb: 24,
      attackMs: 250,
      releaseMs: 500,
    });
  });

  it("places, deletes and resets", () => {
    useAppStore.getState().setTracks(tracks());
    render(<TracksPanel asset={asset} />);
    fireEvent.change(screen.getByLabelText("Camada"), { target: { value: "2" } });
    expect(setOverlayPlacement).toHaveBeenCalledWith(1, 31, {
      x: 0.88,
      y: 0.12,
      width: 0.18,
      opacity: 1,
      layer: 2,
    });
    fireEvent.click(screen.getByRole("button", { name: "Excluir a sobreposição logo.png" }));
    expect(deleteOverlay).toHaveBeenCalledWith(1, 31);
    fireEvent.click(screen.getByRole("button", { name: /Voltar ao padrão/ }));
    expect(adjustDuckRegion).toHaveBeenCalledWith(1, 2_000_000, "default");
  });

  it("adds music where the playhead is on the edited timeline", async () => {
    useAppStore.getState().setTracks(tracks({ music: [] }));
    useAppStore.getState().setEdits({
      assetId: 1,
      revision: 4,
      operations: [
        {
          id: 1,
          kind: "cut",
          startMs: 500,
          endMs: 1500,
          state: "accepted",
          manual: true,
          confidence: null,
          gainCdb: null,
          reason: null,
          text: null,
        },
      ],
      sourceDurationMs: 60_000,
      outputDurationMs: 59_000,
      undo: null,
      redo: null,
    });
    playhead.seconds = 3;
    vi.mocked(pickMusicFile).mockResolvedValue("C:\\músicas\\nova.mp3");
    render(<TracksPanel asset={asset} />);
    fireEvent.click(screen.getByRole("button", { name: /Adicionar música/ }));
    await waitFor(() => expect(addMusic).toHaveBeenCalledWith(1, "C:\\músicas\\nova.mp3", 2000));
  });

  it("says when the ducking waits for the voice analysis", () => {
    useAppStore.getState().setTracks(tracks({ waitingForAnalysis: true, inOnedrive: true }));
    render(<TracksPanel asset={asset} />);
    expect(screen.getByText(/quando a análise de voz terminar/)).toBeInTheDocument();
    expect(screen.getByText(/pasta do OneDrive/)).toBeInTheDocument();
  });
});

describe("overlay placement", () => {
  it("keeps the file's proportions on the picture", () => {
    // A square logo 18% wide on a 16:9 picture.
    const box = overlayBox({ x: 0.88, y: 0.12, width: 0.18, aspect: 1 }, 9 / 16);
    expect(box.left).toBeCloseTo(0.79);
    expect(box.width).toBeCloseTo(0.18);
    expect(box.height).toBeCloseTo(0.32);
    expect(box.top).toBeCloseTo(-0.04);
  });
});
