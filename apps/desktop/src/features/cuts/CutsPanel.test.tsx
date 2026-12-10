import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import i18n from "@/i18n";
import ptBR from "@/i18n/locales/pt-BR.json";
import { acceptAllCuts, prepareAsset, setOperationState, suggestCuts } from "@/lib/backend";
import type { EditView, OperationView } from "@/lib/types";
import { useAppStore } from "@/store/app";
import { makeAsset, makeProject, makeTask } from "@/test/fixtures";

import { CutsPanel } from "./CutsPanel";

vi.mock("@/lib/backend");

function operation(overrides: Partial<OperationView> = {}): OperationView {
  return {
    id: 1,
    kind: "cut",
    startMs: 3100,
    endMs: 4440,
    state: "suggested",
    manual: false,
    confidence: 100,
    gainCdb: null,
    reason: "silence",
    text: null,
    ...overrides,
  };
}

function edits(operations: OperationView[], outputDurationMs = 44_340): EditView {
  return {
    assetId: 1,
    revision: 3,
    operations,
    sourceDurationMs: 44_340,
    outputDurationMs,
    undo: null,
    redo: null,
  };
}

/** Puts an asset in the store, selected, and renders its panel. */
function show(asset = makeAsset({ analysed: true }), view: EditView | null = null) {
  useAppStore.getState().setProject(makeProject([asset]));
  useAppStore.getState().setEdits(view);
  const onSeek = vi.fn();
  render(<CutsPanel asset={asset} onSeek={onSeek} />);
  return onSeek;
}

/** The `index`-th row of the review list. */
function row(index: number): HTMLElement {
  const found = screen.getAllByRole("listitem")[index];
  if (found === undefined) throw new Error(`there is no row ${index}`);
  return found;
}

const mainButton = (text: string) =>
  screen.getByRole("button", { name: `${ptBR.cuts.button.label}: ${text}` });

describe("CutsPanel", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    useAppStore.setState(useAppStore.getInitialState(), true);
  });

  it("waits for the analysis and shows its progress", () => {
    const asset = makeAsset({ analysed: false });
    useAppStore.getState().setProject(makeProject([asset]));
    useAppStore
      .getState()
      .upsertTask(makeTask({ kind: "analysis", stage: "audio", progress: 0.37 }));
    render(<CutsPanel asset={asset} onSeek={vi.fn()} />);
    expect(screen.getByRole("status")).toHaveTextContent(ptBR.cuts.state.analysing);
    expect(mainButton(i18n.t("cuts.button.analysing", { percent: 37 }))).toBeDisabled();
    // The intensity cannot be chosen before there is something to cut.
    expect(screen.getByRole("radio", { name: ptBR.cuts.intensity.dynamic })).toBeDisabled();
  });

  it("offers to analyse when no task is doing it", () => {
    const asset = makeAsset({ analysed: false });
    useAppStore.getState().setProject(makeProject([asset]));
    // The analysis was cancelled, and the proxy of the same file is running.
    useAppStore.getState().upsertTask(makeTask({ id: 1, kind: "analysis", status: "cancelled" }));
    useAppStore.getState().upsertTask(makeTask({ id: 2, kind: "proxy" }));
    render(<CutsPanel asset={asset} onSeek={vi.fn()} />);

    expect(screen.getByRole("status")).toHaveTextContent(ptBR.cuts.state.notAnalysed);
    expect(screen.getByText(ptBR.cuts.notAnalysedHint)).toBeVisible();
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
    fireEvent.click(mainButton(ptBR.cuts.button.analyse));
    expect(prepareAsset).toHaveBeenCalledExactlyOnceWith(1);
    expect(suggestCuts).not.toHaveBeenCalled();
  });

  it("says that the analysis failed, why, and offers to try again", () => {
    const asset = makeAsset({ analysed: false });
    useAppStore.getState().setProject(makeProject([asset]));
    // An older attempt that worked does not hide the failure of the last one.
    useAppStore.getState().upsertTask(makeTask({ id: 3, kind: "analysis", status: "succeeded" }));
    useAppStore.getState().upsertTask(
      makeTask({
        id: 5,
        kind: "analysis",
        status: "failed",
        error: "ffmpeg exited with code 1",
      }),
    );
    const { rerender } = render(<CutsPanel asset={asset} onSeek={vi.fn()} />);

    expect(screen.getByRole("status")).toHaveTextContent(ptBR.cuts.state.failed);
    const alert = screen.getByRole("alert");
    expect(alert).toHaveTextContent(ptBR.cuts.failedHint);
    expect(alert).toHaveTextContent(
      i18n.t("errors.detail", { detail: "ffmpeg exited with code 1" }),
    );
    fireEvent.click(mainButton(ptBR.cuts.button.retry));
    expect(prepareAsset).toHaveBeenCalledExactlyOnceWith(1);

    // The new attempt takes the place of the failure.
    useAppStore
      .getState()
      .upsertTask(makeTask({ id: 6, kind: "analysis", status: "queued", progress: null }));
    rerender(<CutsPanel asset={asset} onSeek={vi.fn()} />);
    expect(screen.getByRole("status")).toHaveTextContent(ptBR.cuts.state.analysing);
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
    expect(mainButton(i18n.t("cuts.button.analysing", { percent: 0 }))).toBeDisabled();
  });

  it("says so when the media has no audio or the original is gone", () => {
    const { unmount } = render(
      <CutsPanel asset={makeAsset({ analysed: false, audio: [] })} onSeek={vi.fn()} />,
    );
    expect(mainButton(ptBR.cuts.button.noAudio)).toBeDisabled();
    unmount();
    render(<CutsPanel asset={makeAsset({ analysed: false, missing: true })} onSeek={vi.fn()} />);
    expect(mainButton(ptBR.media.missing)).toBeDisabled();
  });

  it("suggests with the chosen intensity", async () => {
    show(makeAsset({ analysed: true }), edits([]));
    expect(screen.getByRole("status")).toHaveTextContent(ptBR.cuts.state.ready);
    expect(screen.getByText(ptBR.cuts.list.empty)).toBeVisible();

    // Balanced is the default.
    fireEvent.click(mainButton(ptBR.cuts.button.suggest));
    expect(suggestCuts).toHaveBeenLastCalledWith(1, { mode: "preset", intensity: "balanced" });
    // The controls come back when the run ends.
    await waitFor(() => expect(mainButton(ptBR.cuts.button.suggest)).toBeEnabled());

    fireEvent.click(screen.getByRole("radio", { name: ptBR.cuts.intensity.dynamic }));
    expect(screen.getByText(ptBR.cuts.intensity.dynamicHint)).toBeVisible();
    fireEvent.click(mainButton(ptBR.cuts.button.suggest));
    expect(suggestCuts).toHaveBeenLastCalledWith(1, { mode: "preset", intensity: "dynamic" });
  });

  it("sends every rule in the custom mode", () => {
    show(makeAsset({ analysed: true }), edits([]));
    fireEvent.click(screen.getByRole("radio", { name: ptBR.cuts.intensity.custom }));
    fireEvent.change(screen.getByLabelText(ptBR.cuts.custom.minSilence), {
      target: { value: "450" },
    });
    fireEvent.change(screen.getByLabelText(ptBR.cuts.custom.breathGain), {
      target: { value: "18" },
    });
    fireEvent.click(mainButton(ptBR.cuts.button.suggest));
    expect(suggestCuts).toHaveBeenLastCalledWith(1, {
      mode: "custom",
      params: {
        minSilenceMs: 450,
        keptPauseMs: 250,
        marginBeforeMs: 90,
        marginAfterMs: 140,
        breaths: "attenuate",
        breathGainCdb: -1800,
      },
    });

    // Cutting breaths needs no gain.
    fireEvent.change(screen.getByLabelText(ptBR.cuts.custom.breaths), {
      target: { value: "cut" },
    });
    expect(screen.queryByLabelText(ptBR.cuts.custom.breathGain)).not.toBeInTheDocument();
  });

  it("lists the suggestions and lets the user decide each one or all", () => {
    const onSeek = show(
      makeAsset({ analysed: true }),
      edits(
        [
          operation({ id: 1 }),
          operation({
            id: 2,
            kind: "gain",
            startMs: 11_688,
            endMs: 11_988,
            gainCdb: -1200,
            confidence: 80,
          }),
          operation({
            id: 3,
            startMs: 21_180,
            endMs: 23_516,
            state: "accepted",
            manual: true,
            confidence: null,
          }),
        ],
        42_004,
      ),
    );
    expect(screen.getByRole("status")).toHaveTextContent(
      i18n.t("cuts.state.suggestions", { count: 2 }),
    );
    expect(
      screen.getByText(i18n.t("cuts.summary", { source: "0:44", output: "0:42", saved: "0:02" })),
    ).toBeVisible();

    const rows = within(screen.getByRole("list", { name: ptBR.cuts.list.label })).getAllByRole(
      "listitem",
    );
    expect(rows).toHaveLength(3);
    expect(rows[0]).toHaveTextContent(ptBR.cuts.item.cut);
    expect(rows[0]).toHaveTextContent(i18n.t("cuts.item.confidence", { percent: 100 }));
    expect(rows[1]).toHaveTextContent(ptBR.cuts.item.gain);
    expect(rows[1]).toHaveTextContent(i18n.t("cuts.item.gain_value", { db: -12 }));
    expect(rows[2]).toHaveTextContent(ptBR.cuts.item.manual);
    expect(rows[2]).toHaveTextContent(ptBR.cuts.status.accepted);

    fireEvent.click(within(row(0)).getByRole("button", { name: ptBR.cuts.item.accept }));
    expect(setOperationState).toHaveBeenLastCalledWith(1, 1, "accepted");
    fireEvent.click(within(row(0)).getByRole("button", { name: ptBR.cuts.item.reject }));
    expect(setOperationState).toHaveBeenLastCalledWith(1, 1, "rejected");
    // Pressing the decision an item already has undoes it.
    fireEvent.click(within(row(2)).getByRole("button", { name: ptBR.cuts.item.accept }));
    expect(setOperationState).toHaveBeenLastCalledWith(1, 3, "suggested");

    fireEvent.click(screen.getByRole("button", { name: ptBR.cuts.acceptAll }));
    expect(acceptAllCuts).toHaveBeenCalledExactlyOnceWith(1);

    // Clicking the text of an item goes to it.
    fireEvent.click(within(row(1)).getByRole("button", { name: /0:11\.7 a 0:12\.0/ }));
    expect(onSeek).toHaveBeenLastCalledWith(11.688);
  });

  it("reviews from the keyboard: A accepts, R rejects, arrows move", () => {
    show(
      makeAsset({ analysed: true }),
      edits([operation({ id: 1 }), operation({ id: 2, startMs: 9100, endMs: 10_000 })]),
    );
    row(0).focus();
    fireEvent.keyDown(row(0), { key: "a" });
    expect(setOperationState).toHaveBeenLastCalledWith(1, 1, "accepted");
    fireEvent.keyDown(row(0), { key: "ArrowDown" });
    expect(row(1)).toHaveFocus();
    fireEvent.keyDown(row(1), { key: "R" });
    expect(setOperationState).toHaveBeenLastCalledWith(1, 2, "rejected");
    // With Ctrl the key belongs to a shortcut of the app, not to the list.
    fireEvent.keyDown(row(1), { key: "a", ctrlKey: true });
    expect(setOperationState).toHaveBeenCalledTimes(2);
  });

  it("shows the module as applied once everything is decided", () => {
    show(
      makeAsset({ analysed: true }),
      edits([operation({ state: "accepted" }), operation({ id: 2, state: "rejected" })], 43_000),
    );
    expect(screen.getByRole("status")).toHaveTextContent(ptBR.cuts.state.applied);
    expect(screen.queryByRole("button", { name: ptBR.cuts.acceptAll })).not.toBeInTheDocument();
    expect(mainButton(ptBR.cuts.button.again)).toBeEnabled();
  });

  it("ignores edits that belong to another asset", () => {
    const asset = makeAsset({ id: 1, analysed: true });
    useAppStore.getState().setProject(makeProject([asset, makeAsset({ id: 2 })]));
    // An answer that arrives late, for an asset that is not selected.
    useAppStore.getState().setEdits({ ...edits([operation()]), assetId: 2 });
    render(<CutsPanel asset={asset} onSeek={vi.fn()} />);
    expect(screen.queryByRole("list", { name: ptBR.cuts.list.label })).not.toBeInTheDocument();
    expect(useAppStore.getState().edits).toBeNull();
  });

  it("shows a long list a page at a time", () => {
    const many = Array.from({ length: 250 }, (_, index) =>
      operation({ id: index + 1, startMs: index * 2400, endMs: index * 2400 + 800 }),
    );
    show(makeAsset({ analysed: true }), edits(many));
    expect(screen.getAllByRole("listitem")).toHaveLength(100);
    fireEvent.click(screen.getByRole("button", { name: i18n.t("cuts.list.more", { count: 150 }) }));
    expect(screen.getAllByRole("listitem")).toHaveLength(200);
    fireEvent.click(screen.getByRole("button", { name: i18n.t("cuts.list.more", { count: 50 }) }));
    expect(screen.getAllByRole("listitem")).toHaveLength(250);
    expect(screen.queryByRole("button", { name: /Mostrar mais/ })).not.toBeInTheDocument();
  });
});
