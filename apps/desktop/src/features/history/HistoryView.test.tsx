import { render, screen, within } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import ptBR from "@/i18n/locales/pt-BR.json";
import { fetchHistory } from "@/lib/backend";
import type { EditView, HistoryEntryView } from "@/lib/types";
import { useAppStore } from "@/store/app";
import { makeAsset, makeProject } from "@/test/fixtures";

import { HistoryView } from "./HistoryView";

vi.mock("@/lib/backend");

const entry = (overrides: Partial<HistoryEntryView>): HistoryEntryView => ({
  id: 1,
  kind: "cuts.suggest",
  at: 1_765_000_000,
  undone: false,
  ...overrides,
});

function edits(revision: number): EditView {
  return {
    assetId: 1,
    revision,
    operations: [],
    sourceDurationMs: 15_000,
    outputDurationMs: 15_000,
    undo: null,
    redo: null,
  };
}

describe("HistoryView", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    useAppStore.setState(useAppStore.getInitialState(), true);
    useAppStore.getState().setProject(makeProject([makeAsset()]));
  });

  it("lists the edits newest first, naming each and marking the undone ones", async () => {
    vi.mocked(fetchHistory).mockResolvedValue([
      entry({ id: 3, kind: "cuts.accept_all", undone: true }),
      entry({ id: 2, kind: "cuts.adjust" }),
      // A kind this version has no sentence for still gets a line.
      entry({ id: 1, kind: "captions.restyle" }),
    ]);
    render(<HistoryView />);
    expect(screen.getByText(ptBR.start.loading)).toBeVisible();

    const list = await screen.findByRole("list", { name: ptBR.history.listLabel });
    const rows = within(list).getAllByRole("listitem");
    expect(rows).toHaveLength(3);
    expect(rows[0]).toHaveTextContent(ptBR.edits.action.cuts.accept_all);
    expect(rows[0]).toHaveTextContent(ptBR.history.undone);
    expect(rows[1]).toHaveTextContent(ptBR.edits.action.cuts.adjust);
    expect(rows[1]).not.toHaveTextContent(ptBR.history.undone);
    expect(rows[2]).toHaveTextContent(ptBR.edits.action.other);
    // The time of each edit is there, as a machine-readable date too.
    expect(within(rows[1] as HTMLElement).getByText(/\d{2}:\d{2}:\d{2}/)).toHaveAttribute(
      "datetime",
      new Date(1_765_000_000_000).toISOString(),
    );
  });

  it("says so when nothing was edited yet", async () => {
    vi.mocked(fetchHistory).mockResolvedValue([]);
    render(<HistoryView />);
    expect(await screen.findByText(ptBR.sections.history.empty)).toBeVisible();
    expect(screen.queryByRole("list")).not.toBeInTheDocument();
  });

  it("reads the history again after each edit, undo and redo", async () => {
    vi.mocked(fetchHistory).mockResolvedValue([entry({ id: 1 })]);
    render(<HistoryView />);
    await screen.findByRole("list");
    expect(fetchHistory).toHaveBeenCalledTimes(1);

    vi.mocked(fetchHistory).mockResolvedValue([
      entry({ id: 2, kind: "cuts.reject" }),
      entry({ id: 1 }),
    ]);
    useAppStore.getState().setEdits(edits(2));
    expect(await screen.findByText(ptBR.edits.action.cuts.reject, { exact: false })).toBeVisible();
    expect(fetchHistory).toHaveBeenCalledTimes(2);
  });

  it("shows a failure to read the history instead of an empty list", async () => {
    const quiet = vi.spyOn(console, "error").mockImplementation(() => {});
    vi.mocked(fetchHistory).mockRejectedValue({ code: "internal", detail: "disk" });
    render(<HistoryView />);
    expect(await screen.findByRole("alert")).toHaveTextContent(ptBR.history.failed);
    expect(screen.queryByText(ptBR.sections.history.empty)).not.toBeInTheDocument();
    quiet.mockRestore();
  });
});
