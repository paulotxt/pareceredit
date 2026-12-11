import { act, fireEvent, render, screen, within } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import i18n from "@/i18n";
import ptBR from "@/i18n/locales/pt-BR.json";
import {
  correctWord,
  deleteWords,
  loadGlossary,
  markWord,
  replaceText,
  restoreWords,
  saveGlossary,
  setOperationState,
  transcribeAsset,
} from "@/lib/backend";
import type { TranscriptView, WordView } from "@/lib/types";
import { useAppStore } from "@/store/app";
import { makeAsset, makeProject, makeTask } from "@/test/fixtures";

import { paragraphs, TranscriptPanel, wordAt } from "./TranscriptPanel";

vi.mock("@/lib/backend");

function word(
  id: number,
  text: string,
  startMs: number,
  overrides: Partial<WordView> = {},
): WordView {
  return {
    id,
    text,
    startMs,
    endMs: startMs + 400,
    confidence: 95,
    filler: false,
    removed: false,
    suggestion: null,
    ...overrides,
  };
}

const WORDS: WordView[] = [
  word(1, "Olá,", 1000),
  word(2, "pessoal.", 1400),
  // A pause of more than a second: a new paragraph.
  word(3, "É,", 3000, { filler: true, suggestion: 9 }),
  word(4, "edisão", 3400, { confidence: 40 }),
  word(5, "de", 3800, { removed: true }),
  word(6, "vídeo.", 4200),
];

function transcript(words = WORDS): TranscriptView {
  return { assetId: 1, model: "small-q5_1", words };
}

function show(view: TranscriptView | null, asset = makeAsset({ analysed: true })) {
  useAppStore.getState().setProject(makeProject([asset]));
  useAppStore.getState().setTranscript(view);
  const onSeek = vi.fn();
  render(<TranscriptPanel asset={asset} onSeek={onSeek} />);
  return onSeek;
}

const text = () => screen.getByRole("textbox", { name: ptBR.transcript.text });
/** The state of the transcription, at the top of the panel. */
const state = () => screen.getAllByRole("status")[0];
const wordIn = (label: string) => within(text()).getByText(label);

describe("wordAt and paragraphs", () => {
  it("finds the word being played, and none in a pause", () => {
    expect(wordAt(WORDS, 1000)).toBe(0);
    expect(wordAt(WORDS, 1399)).toBe(0);
    expect(wordAt(WORDS, 1400)).toBe(1);
    // Between "pessoal." (ends at 1.8 s) and "É," (starts at 3 s).
    expect(wordAt(WORDS, 2500)).toBe(-1);
    expect(wordAt(WORDS, 500)).toBe(-1);
    expect(wordAt(WORDS, 4599)).toBe(5);
    expect(wordAt([], 1000)).toBe(-1);
  });

  it("starts a paragraph after a pause of a second or more", () => {
    expect(paragraphs(WORDS)).toEqual([
      [0, 1],
      [2, 3, 4, 5],
    ]);
    expect(paragraphs([])).toEqual([]);
  });
});

describe("TranscriptPanel", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    vi.mocked(loadGlossary).mockResolvedValue(["ParecerEdit"]);
    vi.mocked(saveGlossary).mockResolvedValue(true);
    vi.mocked(replaceText).mockResolvedValue(2);
    useAppStore.setState(useAppStore.getInitialState(), true);
  });

  it("waits for the analysis of the sound before transcribing", () => {
    show(null, makeAsset({ analysed: false }));
    expect(state()).toHaveTextContent(ptBR.transcript.state.waitingAnalysis);
    expect(screen.getByRole("button", { name: ptBR.transcript.start })).toBeDisabled();
  });

  it("transcribes on request and shows the progress", () => {
    show(null);
    expect(state()).toHaveTextContent(ptBR.transcript.state.none);
    fireEvent.click(screen.getByRole("button", { name: ptBR.transcript.start }));
    expect(transcribeAsset).toHaveBeenCalledExactlyOnceWith(1);

    act(() => {
      useAppStore
        .getState()
        .upsertTask(makeTask({ kind: "transcription", stage: "transcribing", progress: 0.42 }));
    });
    expect(state()).toHaveTextContent(i18n.t("transcript.state.running", { percent: 42 }));
    expect(screen.getByRole("button", { name: ptBR.transcript.start })).toBeDisabled();
  });

  it("says why a transcription failed and offers to try again", () => {
    useAppStore.getState().setProject(makeProject([makeAsset({ analysed: true })]));
    useAppStore
      .getState()
      .upsertTask(makeTask({ kind: "transcription", status: "failed", error: "no model" }));
    render(<TranscriptPanel asset={makeAsset({ analysed: true })} onSeek={vi.fn()} />);
    expect(state()).toHaveTextContent(ptBR.transcript.state.failed);
    expect(screen.getByRole("alert")).toHaveTextContent(
      i18n.t("errors.detail", { detail: "no model" }),
    );
    fireEvent.click(screen.getByRole("button", { name: ptBR.transcript.retry }));
    expect(transcribeAsset).toHaveBeenCalledOnce();
  });

  it("shows the words, marks the removed, the doubtful and the suggested ones", () => {
    show(transcript());
    expect(state()).toHaveTextContent(i18n.t("transcript.state.done", { count: 6 }));
    expect(wordIn("de")).toHaveClass("line-through");
    expect(wordIn("edisão")).toHaveClass("decoration-dotted");
    expect(wordIn("edisão")).toHaveAttribute(
      "title",
      i18n.t("transcript.lowConfidence", { percent: 40 }),
    );
    expect(wordIn("É,")).toHaveClass("bg-warning/20");
    // Two paragraphs, split at the long pause.
    expect(within(text()).getAllByRole("paragraph")).toHaveLength(2);
  });

  it("seeks to a word, selects a stretch with shift and deletes it", () => {
    const onSeek = show(transcript());
    fireEvent.click(wordIn("pessoal."));
    expect(onSeek).toHaveBeenLastCalledWith(1.4);
    fireEvent.click(wordIn("edisão"), { shiftKey: true });
    // A shift click extends the selection without moving the player.
    expect(onSeek).toHaveBeenCalledOnce();
    expect(
      screen.getByText(
        i18n.t("transcript.selection", { count: 3, start: "0:01.4", end: "0:03.8" }),
      ),
    ).toBeVisible();
    fireEvent.keyDown(text(), { key: "Delete" });
    expect(deleteWords).toHaveBeenCalledExactlyOnceWith(1, [2, 3, 4]);
  });

  it("restores a selection that is all deleted", () => {
    show(transcript());
    fireEvent.click(wordIn("de"));
    fireEvent.click(screen.getByRole("button", { name: ptBR.transcript.restore }));
    expect(restoreWords).toHaveBeenCalledExactlyOnceWith(1, [5]);
    expect(deleteWords).not.toHaveBeenCalled();
  });

  it("accepts or rejects the cut suggested over a word in one click", () => {
    show(transcript());
    fireEvent.click(wordIn("É,"));
    fireEvent.click(screen.getByRole("button", { name: ptBR.transcript.acceptSuggestion }));
    expect(setOperationState).toHaveBeenLastCalledWith(1, 9, "accepted");
    fireEvent.click(screen.getByRole("button", { name: ptBR.transcript.rejectSuggestion }));
    expect(setOperationState).toHaveBeenLastCalledWith(1, 9, "rejected");
  });

  it("marks a word as a highlight or an impact for the sound effects", () => {
    show(transcript());
    act(() =>
      useAppStore.setState({
        effects: {
          assetId: 1,
          revision: 1,
          effects: [],
          marks: [{ wordId: 6, level: "impact" }],
          mode: "suggestions",
          intensity: "medium",
        },
      }),
    );
    expect(wordIn("vídeo.")).toHaveAttribute("data-mark", "impact");
    fireEvent.click(wordIn("pessoal."));
    fireEvent.click(screen.getByRole("button", { name: ptBR.transcript.markHighlight }));
    expect(markWord).toHaveBeenLastCalledWith(1, 2, "highlight");
    // A marked word offers to clear its mark.
    fireEvent.click(wordIn("vídeo."));
    const clear = screen.getByRole("button", { name: ptBR.transcript.unmark });
    expect(clear).toHaveAttribute("aria-pressed", "true");
    fireEvent.click(clear);
    expect(markWord).toHaveBeenLastCalledWith(1, 6, null);
    // A removed word is not marked.
    fireEvent.click(wordIn("de"));
    expect(screen.queryByRole("button", { name: ptBR.transcript.markImpact })).toBeNull();
  });

  it("corrects a word with a double click", () => {
    show(transcript());
    fireEvent.doubleClick(wordIn("edisão"));
    const input = screen.getByRole("textbox", {
      name: i18n.t("transcript.editWord", { word: "edisão" }),
    });
    fireEvent.change(input, { target: { value: "edição" } });
    fireEvent.keyDown(input, { key: "Enter" });
    expect(correctWord).toHaveBeenCalledExactlyOnceWith(1, 4, "edição");
    // Escape leaves the word as it was.
    fireEvent.doubleClick(wordIn("vídeo."));
    fireEvent.keyDown(
      screen.getByRole("textbox", { name: i18n.t("transcript.editWord", { word: "vídeo." }) }),
      { key: "Escape" },
    );
    expect(correctWord).toHaveBeenCalledOnce();
  });

  it("replaces a word everywhere and says how many changed", async () => {
    show(transcript());
    const form = screen.getByRole("form", { name: ptBR.transcript.replace.label });
    fireEvent.change(within(form).getByRole("textbox", { name: ptBR.transcript.replace.find }), {
      target: { value: "vídeo" },
    });
    fireEvent.change(within(form).getByRole("textbox", { name: ptBR.transcript.replace.with }), {
      target: { value: "filme" },
    });
    fireEvent.click(within(form).getByRole("button", { name: ptBR.transcript.replace.all }));
    expect(replaceText).toHaveBeenCalledExactlyOnceWith(1, "vídeo", "filme");
    expect(
      await within(form).findByText(i18n.t("transcript.replace.done", { count: 2 })),
    ).toBeVisible();
  });

  it("loads the glossary of the project and stores it when it changes", async () => {
    show(transcript());
    const glossary = screen.getByRole("textbox", { name: ptBR.transcript.glossary });
    expect(await screen.findByDisplayValue("ParecerEdit")).toBe(glossary);
    fireEvent.change(glossary, { target: { value: "ParecerEdit, Insta 4K, " } });
    fireEvent.blur(glossary);
    expect(saveGlossary).toHaveBeenCalledExactlyOnceWith(["ParecerEdit", "Insta 4K"]);
  });
});
