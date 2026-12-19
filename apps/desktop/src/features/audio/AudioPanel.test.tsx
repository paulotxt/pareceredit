import { act, fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import ptBR from "@/i18n/locales/pt-BR.json";
import {
  disableAudioChain,
  removeExternalAudio,
  renderVoicePreview,
  setAudioChain,
  syncExternalAudio,
} from "@/lib/backend";
import type { AudioView } from "@/lib/types";
import { useAppStore } from "@/store/app";
import { useUiStore } from "@/store/ui";
import { makeAsset, makeProject, makeTask } from "@/test/fixtures";

import { AudioPanel, DEFAULT_CHAIN, formatOffset, loudnessAt, meterFraction } from "./AudioPanel";

vi.mock("@/lib/backend");

const PREVIEW = {
  url: "http://stream.localhost/voice-1-abc",
  gainDb: 7.5,
  beforeLufs: -23.5,
  afterLufs: -16,
  before: [-30, -24, null],
  after: [-20, -16, -15],
  stepMs: 100,
};

function audio(overrides: Partial<AudioView> = {}): AudioView {
  return {
    assetId: 1,
    hasAudio: true,
    chain: null,
    targetLufs: null,
    preview: null,
    external: null,
    ...overrides,
  };
}

describe("loudness at the playhead", () => {
  it("reads the point of the curve under the playhead", () => {
    expect(loudnessAt(PREVIEW.after, 100, 0)).toBe(-20);
    expect(loudnessAt(PREVIEW.after, 100, 0.15)).toBe(-16);
    expect(loudnessAt(PREVIEW.before, 100, 0.25)).toBeNull();
    expect(loudnessAt(PREVIEW.after, 100, 0.31)).toBeNull();
    expect(loudnessAt(PREVIEW.after, 100, -1)).toBeNull();
  });

  it("places the level between -40 and 0 LUFS", () => {
    expect(meterFraction(-40)).toBe(0);
    expect(meterFraction(-20)).toBe(0.5);
    expect(meterFraction(-70)).toBe(0);
    expect(meterFraction(3)).toBe(1);
  });
});

describe("external sound offset", () => {
  it("reads in seconds with its sign", () => {
    expect(formatOffset(2500)).toBe("+2,500");
    expect(formatOffset(-40.5)).toBe("-0,041");
    expect(formatOffset(0)).toBe("0,000");
  });
});

describe("AudioPanel", () => {
  const asset = makeAsset({ id: 1 });

  beforeEach(() => {
    vi.clearAllMocks();
    useAppStore.setState(useAppStore.getInitialState(), true);
    useUiStore.setState({ audioBypass: false });
    useAppStore.getState().setProject(makeProject([asset]));
  });

  it("turns the chain on with the default settings", () => {
    useAppStore.getState().setAudio(audio());
    render(<AudioPanel asset={asset} />);
    expect(screen.getByText(ptBR.audio.off)).toBeVisible();
    fireEvent.click(screen.getByRole("button", { name: ptBR.audio.enable }));
    expect(setAudioChain).toHaveBeenCalledExactlyOnceWith(1, DEFAULT_CHAIN);
  });

  it("says when there is no sound to treat", () => {
    useAppStore.getState().setAudio(audio({ hasAudio: false }));
    render(<AudioPanel asset={asset} />);
    expect(screen.getByText(ptBR.audio.noAudio)).toBeVisible();
    expect(screen.queryByRole("button", { name: ptBR.audio.enable })).not.toBeInTheDocument();
  });

  it("changes one setting at a time and compares before and after", () => {
    const chain = { preset: "podcast", denoiseDb: 20, targetLufs: null };
    useAppStore.getState().setAudio(audio({ chain, targetLufs: -16, preview: PREVIEW }));
    render(<AudioPanel asset={asset} />);

    fireEvent.change(screen.getByLabelText(ptBR.audio.preset), { target: { value: "interview" } });
    expect(setAudioChain).toHaveBeenLastCalledWith(1, { ...chain, preset: "interview" });
    fireEvent.change(screen.getByLabelText(ptBR.audio.denoise), { target: { value: "0" } });
    expect(setAudioChain).toHaveBeenLastCalledWith(1, { ...chain, denoiseDb: 0 });
    fireEvent.change(screen.getByLabelText(ptBR.audio.target), { target: { value: "-14" } });
    expect(setAudioChain).toHaveBeenLastCalledWith(1, { ...chain, targetLufs: -14 });

    expect(screen.getByRole("meter", { name: ptBR.audio.meter.label })).toBeInTheDocument();
    expect(screen.getByText("+7,5 dB")).toBeVisible();
    const before = screen.getByRole("button", { name: ptBR.audio.before });
    expect(before).toHaveAttribute("aria-pressed", "false");
    fireEvent.click(before);
    expect(useUiStore.getState().audioBypass).toBe(true);
    expect(before).toHaveAttribute("aria-pressed", "true");
    expect(screen.getByText(ptBR.audio.meter.before)).toBeVisible();

    fireEvent.click(screen.getByRole("button", { name: ptBR.audio.disable }));
    expect(disableAudioChain).toHaveBeenCalledExactlyOnceWith(1);
  });

  it("with the sequence on screen, compares before and after in its player too", () => {
    const chain = { preset: "podcast", denoiseDb: 20, targetLufs: null };
    useAppStore.getState().setAudio(audio({ chain, targetLufs: -16, preview: PREVIEW }));
    useAppStore.getState().setSequence({
      revision: 1,
      clips: [
        {
          id: 1,
          assetId: 1,
          startUs: 0,
          endUs: 1_000_000,
          atUs: 0,
          durationUs: 1_000_000,
          entry: null,
          window: null,
        },
      ],
      durationUs: 1_000_000,
      videos: [{ assetId: 1, durationUs: 1_000_000, cuts: [] }],
      undo: null,
      redo: null,
    });
    render(<AudioPanel asset={asset} />);
    // The stages of the sequence play the treated voices (ADR 0027, item 9).
    const before = screen.getByRole("button", { name: ptBR.audio.before });
    expect(before).toBeEnabled();
    fireEvent.click(before);
    expect(useUiStore.getState().audioBypass).toBe(true);
    // Control: the chain is still set from the panel.
    fireEvent.change(screen.getByLabelText(ptBR.audio.preset), { target: { value: "interview" } });
    expect(setAudioChain).toHaveBeenLastCalledWith(1, { ...chain, preset: "interview" });
  });

  it("shows the render and offers to try again after a failure", () => {
    const chain = { preset: "podcast", denoiseDb: 20, targetLufs: null };
    useAppStore.getState().setAudio(audio({ chain, targetLufs: -16 }));
    useAppStore
      .getState()
      .upsertTask(makeTask({ id: 7, kind: "voicePreview", status: "running", progress: 0.42 }));
    const { rerender } = render(<AudioPanel asset={asset} />);
    expect(screen.getByRole("status")).toHaveTextContent("42%");
    // Before and after need the treated voice.
    expect(screen.getByRole("button", { name: ptBR.audio.before })).toBeDisabled();

    useAppStore
      .getState()
      .upsertTask(
        makeTask({ id: 7, kind: "voicePreview", status: "failed", error: "disco cheio" }),
      );
    rerender(<AudioPanel asset={asset} />);
    expect(screen.getByRole("alert")).toHaveTextContent("disco cheio");
    fireEvent.click(screen.getByRole("button", { name: ptBR.audio.retry }));
    expect(renderVoicePreview).toHaveBeenCalledExactlyOnceWith(1);
  });

  it("lines up a sound recorded apart and gives the camera's back", async () => {
    vi.mocked(syncExternalAudio).mockResolvedValue("lapela.wav");
    useAppStore.getState().setAudio(audio());
    const { rerender } = render(<AudioPanel asset={asset} />);
    expect(screen.getByText(ptBR.audio.external.none)).toBeVisible();
    await act(async () => {
      fireEvent.click(screen.getByRole("button", { name: ptBR.audio.external.sync }));
    });
    expect(syncExternalAudio).toHaveBeenCalledExactlyOnceWith(1);

    // The task is named after the file chosen.
    useAppStore
      .getState()
      .upsertTask(
        makeTask({ id: 9, kind: "sync", subject: "lapela.wav", status: "running", progress: 0.5 }),
      );
    rerender(<AudioPanel asset={asset} />);
    expect(screen.getByText(/50%/)).toBeVisible();
    expect(screen.getByRole("button", { name: ptBR.audio.external.sync })).toBeDisabled();
    useAppStore.getState().upsertTask(
      makeTask({
        id: 9,
        kind: "sync",
        subject: "lapela.wav",
        status: "failed",
        error: "sem par",
      }),
    );
    rerender(<AudioPanel asset={asset} />);
    expect(screen.getByRole("alert")).toHaveTextContent("sem par");

    useAppStore.getState().setAudio(
      audio({
        external: { path: "C:\\som\\lapela.wav", offsetMs: 2500, peak: 0.93, present: false },
      }),
    );
    rerender(<AudioPanel asset={asset} />);
    expect(screen.getByText(/lapela\.wav/)).toBeVisible();
    expect(screen.getByText(/\+2,500 s/)).toBeVisible();
    expect(screen.getByText(/93%/)).toBeVisible();
    expect(screen.getByText(ptBR.audio.external.missing)).toBeVisible();
    fireEvent.click(screen.getByRole("button", { name: ptBR.audio.external.remove }));
    expect(removeExternalAudio).toHaveBeenCalledExactlyOnceWith(1);
  });
});
