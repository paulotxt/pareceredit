import { fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import ptBR from "@/i18n/locales/pt-BR.json";
import { disableAudioChain, renderVoicePreview, setAudioChain } from "@/lib/backend";
import type { AudioView } from "@/lib/types";
import { useAppStore } from "@/store/app";
import { useUiStore } from "@/store/ui";
import { makeAsset, makeProject, makeTask } from "@/test/fixtures";

import { AudioPanel, DEFAULT_CHAIN, loudnessAt, meterFraction } from "./AudioPanel";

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
});
