import { fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import i18n from "@/i18n";
import ptBR from "@/i18n/locales/pt-BR.json";
import { correctWord, setOperationState } from "@/lib/backend";
import type { EditView, OperationView, WordView } from "@/lib/types";
import { useAppStore } from "@/store/app";
import { makeAsset, makeProject } from "@/test/fixtures";

import { ReviewQueue, reviewItems } from "./ReviewQueue";

vi.mock("@/lib/backend");

function operation(
  id: number,
  startMs: number,
  overrides: Partial<OperationView> = {},
): OperationView {
  return {
    id,
    kind: "cut",
    startMs,
    endMs: startMs + 500,
    state: "suggested",
    manual: false,
    confidence: 90,
    gainCdb: null,
    reason: "silence",
    text: null,
    ...overrides,
  };
}

function word(id: number, text: string, startMs: number, confidence: number): WordView {
  return {
    id,
    text,
    startMs,
    endMs: startMs + 300,
    confidence,
    filler: false,
    removed: false,
    suggestion: null,
  };
}

const OPERATIONS = [
  // A sure cut of silence: not worth a look.
  operation(1, 1000),
  // On the edge.
  operation(2, 6000, { confidence: 55 }),
  operation(3, 3000, { reason: "take", text: "Hoje vamos falar sobre", confidence: 100 }),
  operation(4, 9000, { reason: "filler", text: "tipo", confidence: 70 }),
  // Already decided: not in the queue.
  operation(5, 7000, { reason: "filler", state: "rejected" }),
  // A breath turned down is not a cut.
  operation(6, 8000, { kind: "gain", reason: "breath", confidence: null }),
];
const WORDS = [word(10, "edisão", 4000, 35), word(11, "vídeo", 4500, 98)];

function edits(operations = OPERATIONS): EditView {
  return {
    assetId: 1,
    revision: 3,
    operations,
    sourceDurationMs: 20_000,
    outputDurationMs: 20_000,
    undo: null,
    redo: null,
  };
}

describe("reviewItems", () => {
  it("lists what is uncertain, in the order it happens", () => {
    const items = reviewItems(OPERATIONS, WORDS);
    expect(items.map((item) => item.key)).toEqual(["op-3", "word-10", "op-2", "op-4"]);
  });

  it("leaves out words already removed by a cut", () => {
    expect(reviewItems([], [{ ...word(12, "hum", 100, 20), removed: true }])).toEqual([]);
  });
});

describe("ReviewQueue", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    useAppStore.setState(useAppStore.getInitialState(), true);
    const asset = makeAsset({ analysed: true });
    useAppStore.getState().setProject(makeProject([asset]));
    useAppStore.getState().setEdits(edits());
    useAppStore.getState().setTranscript({ assetId: 1, model: "small-q5_1", words: WORDS });
  });

  const rows = () => screen.getAllByRole("listitem");

  it("names each kind of decision and quotes its words", () => {
    render(<ReviewQueue asset={makeAsset({ analysed: true })} onSeek={vi.fn()} />);
    expect(screen.getByRole("status")).toHaveTextContent(i18n.t("review.count", { count: 4 }));
    expect(rows()[0]).toHaveTextContent(ptBR.review.kind.take);
    expect(rows()[0]).toHaveTextContent(i18n.t("review.quote", { text: "Hoje vamos falar sobre" }));
    expect(rows()[1]).toHaveTextContent(
      i18n.t("review.wordDetail", { text: "edisão", percent: 35 }),
    );
    expect(rows()[2]).toHaveTextContent(ptBR.review.kind.silence);
    expect(rows()[3]).toHaveTextContent(ptBR.review.kind.filler);
  });

  it("accepts and rejects suggestions with A and R, and moves with the arrows", () => {
    const onSeek = vi.fn();
    render(<ReviewQueue asset={makeAsset({ analysed: true })} onSeek={onSeek} />);
    const [take, , edge] = rows();
    if (take === undefined || edge === undefined) throw new Error("rows missing");
    fireEvent.keyDown(take, { key: "a" });
    expect(setOperationState).toHaveBeenLastCalledWith(1, 3, "accepted");
    fireEvent.keyDown(edge, { key: "r" });
    expect(setOperationState).toHaveBeenLastCalledWith(1, 2, "rejected");
    take.focus();
    fireEvent.keyDown(take, { key: "ArrowDown" });
    expect(rows()[1]).toHaveFocus();
    fireEvent.keyDown(edge, { key: "Enter" });
    expect(onSeek).toHaveBeenLastCalledWith(6);
  });

  it("takes A, R and the arrows with the queue open, before any item has the focus", () => {
    render(<ReviewQueue asset={makeAsset({ analysed: true })} onSeek={vi.fn()} />);
    fireEvent.keyDown(document.body, { key: "a" });
    expect(setOperationState).toHaveBeenLastCalledWith(1, 3, "accepted");
    expect(rows()[0]).toHaveFocus();
    (document.activeElement as HTMLElement).blur();
    fireEvent.keyDown(document.body, { key: "ArrowUp" });
    expect(rows().at(-1)).toHaveFocus();
    // Typing elsewhere is left alone.
    (document.activeElement as HTMLElement).blur();
    const field = document.createElement("input");
    document.body.append(field);
    vi.mocked(setOperationState).mockClear();
    fireEvent.keyDown(field, { key: "r" });
    expect(setOperationState).not.toHaveBeenCalled();
    field.remove();
  });

  it("confirms a doubtful word with A, or corrects it with R", () => {
    render(<ReviewQueue asset={makeAsset({ analysed: true })} onSeek={vi.fn()} />);
    const row = rows()[1];
    if (row === undefined) throw new Error("row missing");
    fireEvent.keyDown(row, { key: "a" });
    expect(correctWord).toHaveBeenLastCalledWith(1, 10, "edisão");
    fireEvent.keyDown(row, { key: "r" });
    const input = screen.getByRole("textbox", {
      name: i18n.t("transcript.editWord", { word: "edisão" }),
    });
    fireEvent.change(input, { target: { value: "edição" } });
    fireEvent.keyDown(input, { key: "Enter" });
    expect(correctWord).toHaveBeenLastCalledWith(1, 10, "edição");
  });

  it("says when there is nothing to review", () => {
    useAppStore.getState().setEdits(edits([operation(1, 1000)]));
    useAppStore.getState().setTranscript({ assetId: 1, model: null, words: [] });
    render(<ReviewQueue asset={makeAsset({ analysed: true })} onSeek={vi.fn()} />);
    expect(screen.getByText(ptBR.review.empty)).toBeVisible();
    expect(screen.queryByRole("list")).not.toBeInTheDocument();
  });
});
