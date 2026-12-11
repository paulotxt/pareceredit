import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import {
  addEffect,
  deleteEffect,
  fetchSoundLibrary,
  importSound,
  pickSoundFile,
  reportFailure,
  reportMediaError,
  setEffectState,
  setEffectVolume,
  suggestEffects,
} from "@/lib/backend";
import type { EffectView, EffectsView, SoundView } from "@/lib/types";
import { useAppStore } from "@/store/app";
import { playhead } from "@/store/playhead";
import { makeAsset, makeProject } from "@/test/fixtures";

import { EffectsPanel, nearestVolume, soundLabel } from "./EffectsPanel";

vi.mock("@/lib/backend");

const LIBRARY: SoundView[] = [
  {
    id: "pop-1",
    name: "",
    category: "pop",
    durationMs: 150,
    url: "http://sfx/pop-1",
    imported: false,
    license: "CC0",
  },
  {
    id: "user-abc",
    name: "Minha porta",
    category: "impact",
    durationMs: 900,
    url: "http://sfx/user-abc",
    imported: true,
    license: "gravação própria",
  },
];

function effect(overrides: Partial<EffectView> = {}): EffectView {
  return {
    id: 7,
    state: "suggested",
    manual: false,
    sound: "pop-1",
    startMs: 1500,
    sourceMs: 2500,
    lengthMs: 150,
    trimStartMs: 0,
    offsetMs: 0,
    volumeDb: -12,
    enabled: true,
    missing: false,
    cause: "scene",
    wordId: null,
    url: "http://sfx/pop-1",
    ...overrides,
  };
}

function view(effects: EffectView[]): EffectsView {
  return { assetId: 1, revision: 3, effects, marks: [], mode: "suggestions", intensity: "medium" };
}

describe("labels", () => {
  it("names a library sound by category and variant, an imported one by its name", () => {
    expect(soundLabel("pop-1", LIBRARY)).toBe("Pop 1");
    expect(soundLabel("bass_hit-3", LIBRARY)).toBe("Bass hit 3");
    expect(soundLabel("user-abc", LIBRARY)).toBe("Minha porta");
    expect(soundLabel("strange", LIBRARY)).toBe("strange");
  });

  it("picks the nearest volume offered", () => {
    expect(nearestVolume(-12)).toBe(-12);
    expect(nearestVolume(-13.1)).toBe(-14);
    expect(nearestVolume(20)).toBe(6);
  });
});

describe("EffectsPanel", () => {
  const asset = makeAsset({ id: 1 });

  beforeEach(() => {
    vi.clearAllMocks();
    useAppStore.setState(useAppStore.getInitialState(), true);
    useAppStore.getState().setProject(makeProject([asset]));
    useAppStore.getState().selectAsset(1);
    vi.mocked(fetchSoundLibrary).mockResolvedValue(LIBRARY);
    vi.mocked(suggestEffects).mockResolvedValue();
  });

  it("runs the engine with the mode and intensity chosen", async () => {
    useAppStore.getState().setEffects(view([]));
    render(<EffectsPanel asset={asset} onSeek={vi.fn()} />);
    fireEvent.change(screen.getByLabelText("Intensidade"), { target: { value: "high" } });
    fireEvent.click(screen.getByRole("button", { name: /Sugerir efeitos/ }));
    expect(suggestEffects).toHaveBeenCalledWith(1, "suggestions", "high");
    fireEvent.change(screen.getByLabelText("Modo"), { target: { value: "manual" } });
    // Manual with nothing pending: nothing to run.
    expect(screen.queryByRole("button", { name: /Sugerir efeitos/ })).toBeNull();
    await waitFor(() => expect(screen.getByText("Minha porta")).toBeInTheDocument());
  });

  it("in manual mode offers to clear only the suggestions it can clear", () => {
    // A suggestion whose volume the user changed is pinned: it waits for an answer.
    useAppStore.getState().setEffects(view([effect({ manual: true })]));
    const { unmount } = render(<EffectsPanel asset={asset} onSeek={vi.fn()} />);
    fireEvent.change(screen.getByLabelText("Modo"), { target: { value: "manual" } });
    expect(screen.queryByRole("button", { name: /Tirar as sugestões pendentes/ })).toBeNull();
    unmount();
    useAppStore.getState().setEffects(view([effect()]));
    render(<EffectsPanel asset={asset} onSeek={vi.fn()} />);
    fireEvent.change(screen.getByLabelText("Modo"), { target: { value: "manual" } });
    expect(
      screen.getByRole("button", { name: /Tirar as sugestões pendentes/ }),
    ).toBeInTheDocument();
  });

  it("accepts or refuses a suggestion, and seeks to it", () => {
    const onSeek = vi.fn();
    useAppStore.getState().setEffects(view([effect()]));
    render(<EffectsPanel asset={asset} onSeek={onSeek} />);
    fireEvent.click(screen.getByRole("button", { name: /Aceitar/ }));
    expect(setEffectState).toHaveBeenCalledWith(1, 7, "accepted");
    fireEvent.click(screen.getByRole("button", { name: /Recusar/ }));
    expect(setEffectState).toHaveBeenCalledWith(1, 7, "rejected");
    fireEvent.click(screen.getByTitle("Ir para o efeito"));
    expect(onSeek).toHaveBeenCalledWith(2.5);
  });

  it("changes the volume of an applied effect, deletes it, and warns of a missing sound", () => {
    useAppStore
      .getState()
      .setEffects(view([effect({ state: "accepted", missing: true, sound: "gone-1", url: null })]));
    render(<EffectsPanel asset={asset} onSeek={vi.fn()} />);
    expect(screen.getByRole("alert")).toHaveTextContent("gone-1");
    expect(screen.getByLabelText("Ativo")).toBeChecked();
    fireEvent.change(screen.getByLabelText("Volume"), { target: { value: "-6" } });
    expect(setEffectVolume).toHaveBeenCalledWith(1, 7, -6);
    fireEvent.click(screen.getByRole("button", { name: /Excluir/ }));
    expect(deleteEffect).toHaveBeenCalledWith(1, 7);
  });

  it("shows one notice when a sound cannot be played", async () => {
    const play = vi.spyOn(HTMLMediaElement.prototype, "play").mockImplementation(function (
      this: HTMLMediaElement,
    ) {
      // The file cannot be read: the element fires error and play fails.
      this.dispatchEvent(new Event("error"));
      return Promise.reject(new DOMException("no source", "NotSupportedError"));
    });
    useAppStore.getState().setEffects(view([]));
    render(<EffectsPanel asset={asset} onSeek={vi.fn()} />);
    fireEvent.click(await screen.findByRole("button", { name: "Ouvir Pop 1" }));
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(play).toHaveBeenCalledOnce();
    expect(reportMediaError).toHaveBeenCalledOnce();
    expect(reportFailure).not.toHaveBeenCalled();
    play.mockRestore();
  });

  it("keeps an effect the automatic mode accepted", () => {
    useAppStore.getState().setEffects(view([effect({ state: "accepted" })]));
    render(<EffectsPanel asset={asset} onSeek={vi.fn()} />);
    fireEvent.click(screen.getByRole("button", { name: /Manter/ }));
    expect(setEffectState).toHaveBeenCalledWith(1, 7, "accepted");
  });

  it("offers no keep for an effect already kept", () => {
    useAppStore.getState().setEffects(view([effect({ state: "accepted", manual: true })]));
    render(<EffectsPanel asset={asset} onSeek={vi.fn()} />);
    expect(screen.queryByRole("button", { name: /Manter/ })).toBeNull();
  });

  it("places a library sound at the playhead", async () => {
    useAppStore.getState().setEffects(view([]));
    playhead.seconds = 4.25;
    render(<EffectsPanel asset={asset} onSeek={vi.fn()} />);
    fireEvent.click(await screen.findByRole("button", { name: "Pôr Pop 1 no cursor" }));
    expect(addEffect).toHaveBeenCalledWith(1, { atMs: 4250 }, "pop-1");
  });

  it("imports a sound only with a license", async () => {
    vi.mocked(pickSoundFile).mockResolvedValue("C:\\sons\\estalo.wav");
    vi.mocked(importSound).mockResolvedValue({
      ...LIBRARY[1],
      id: "user-new",
      name: "estalo",
    } as SoundView);
    useAppStore.getState().setEffects(view([]));
    render(<EffectsPanel asset={asset} onSeek={vi.fn()} />);
    fireEvent.click(await screen.findByRole("button", { name: /Importar som/ }));
    fireEvent.click(screen.getByRole("button", { name: /Escolher arquivo/ }));
    await waitFor(() => expect(screen.getByLabelText("Nome")).toHaveValue("estalo"));
    const submit = screen.getByRole("button", { name: "Importar" });
    expect(submit).toBeDisabled();
    fireEvent.change(screen.getByLabelText("Licença"), { target: { value: "CC0" } });
    fireEvent.click(submit);
    expect(importSound).toHaveBeenCalledWith("C:\\sons\\estalo.wav", "estalo", "impact", "CC0");
    await waitFor(() => expect(screen.queryByLabelText("Licença")).toBeNull());
  });
});
