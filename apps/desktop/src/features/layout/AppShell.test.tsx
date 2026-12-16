import { act, fireEvent, render, screen, within } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import i18n from "@/i18n";
import ptBR from "@/i18n/locales/pt-BR.json";
import {
  closeProject,
  exportTarget,
  exportUpscale,
  loadEdits,
  openProject,
  redoEdit,
  setVoiceTrack,
  undoEdit,
} from "@/lib/backend";
import { resetSplits, setSplits, splitsOf } from "@/features/timeline/splits";
import { useAppStore } from "@/store/app";
import { DEFAULT_EXPORT_OPTIONS, useUiStore } from "@/store/ui";
import { makeAsset, makeProject, makeTask } from "@/test/fixtures";

import { AppShell } from "./AppShell";

vi.mock("@/lib/backend");

const app = () => useAppStore.getState();

describe("AppShell", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    // The export dialog asks for the resolution warnings of its preset.
    vi.mocked(exportUpscale).mockResolvedValue(null);
    useUiStore.setState({ section: "home", exportOptions: DEFAULT_EXPORT_OPTIONS });
    useAppStore.setState(useAppStore.getInitialState(), true);
  });

  it("renders the base layout with texts from i18n", () => {
    render(<AppShell />);
    expect(screen.getByRole("navigation", { name: ptBR.nav.label })).toBeInTheDocument();
    expect(screen.getByRole("banner", { name: ptBR.topbar.label })).toBeInTheDocument();
    expect(screen.getByRole("heading", { level: 1, name: ptBR.sections.home.title })).toBeVisible();
    expect(screen.getByRole("complementary", { name: ptBR.panel.label })).toBeInTheDocument();
    expect(screen.getByText(ptBR.timeline.empty)).toBeInTheDocument();
  });

  it("switches the section when a sidebar item is clicked", () => {
    render(<AppShell />);
    fireEvent.click(screen.getByRole("button", { name: ptBR.nav.projects }));
    expect(
      screen.getByRole("heading", { level: 1, name: ptBR.sections.projects.title }),
    ).toBeVisible();
    expect(screen.getByRole("button", { name: ptBR.nav.projects })).toHaveAttribute(
      "aria-current",
      "page",
    );
  });

  it("waits for the backend before offering anything", () => {
    render(<AppShell />);
    expect(screen.getByText(ptBR.start.loading)).toBeVisible();
    expect(screen.queryByRole("button", { name: ptBR.start.new })).not.toBeInTheDocument();
  });

  it("offers to create or open a project, with the recent ones, when none is open", () => {
    app().setProject(null);
    app().setRecents([{ path: "C:\\p\\antigo.autoedit", name: "Antigo", openedAt: 1_700_000_000 }]);
    render(<AppShell />);

    expect(screen.getByText(ptBR.topbar.noProject)).toBeVisible();
    expect(screen.getByRole("button", { name: ptBR.start.new })).toBeVisible();
    expect(screen.queryByRole("button", { name: ptBR.topbar.export })).not.toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: /Antigo/ }));
    expect(openProject).toHaveBeenCalledExactlyOnceWith("C:\\p\\antigo.autoedit");
  });

  it("asks for media in an empty project and cannot export yet", () => {
    app().setProject(makeProject());
    render(<AppShell />);

    expect(screen.getByText("Meu projeto")).toBeVisible();
    expect(screen.getByRole("heading", { level: 2, name: ptBR.import.title })).toBeVisible();
    expect(screen.getByRole("button", { name: ptBR.import.files })).toBeEnabled();
    expect(screen.getByRole("button", { name: ptBR.topbar.export })).toBeDisabled();
    expect(screen.getByText(ptBR.tasks.empty)).toBeVisible();

    fireEvent.click(screen.getByRole("button", { name: ptBR.topbar.close }));
    expect(closeProject).toHaveBeenCalledOnce();
  });

  it("shows the selected asset and exports it by the button and by Ctrl+E", () => {
    const asset = makeAsset();
    app().setProject(makeProject([asset]));
    app().upsertTask(makeTask({ kind: "proxy" }));
    render(<AppShell />);

    expect(screen.getByText(ptBR.player.waitingProxy)).toBeVisible();
    const info = screen.getByRole("region", { name: ptBR.info.title });
    expect(within(info).getByText("entrevista.mp4")).toBeVisible();
    expect(within(info).getByText("C:\\vídeos\\ação e vídeos")).toBeVisible();
    expect(within(info).getByText("1280 × 720")).toBeVisible();
    expect(within(info).queryByText(ptBR.info.warnings)).not.toBeInTheDocument();

    // The button and Ctrl+E ask how to export; the choice is kept.
    fireEvent.click(screen.getByRole("button", { name: ptBR.topbar.export }));
    const dialog = screen.getByRole("dialog", { name: ptBR.export.title });
    fireEvent.change(within(dialog).getByLabelText(ptBR.export.preset), {
      target: { value: "vertical" },
    });
    fireEvent.click(within(dialog).getByRole("button", { name: ptBR.export.confirm }));
    const chosen = { preset: "vertical", frameRate: null, quality: null, bitrateKbps: null };
    expect(exportTarget).toHaveBeenCalledExactlyOnceWith(asset, chosen, "video");
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    fireEvent.keyDown(window, { key: "e", ctrlKey: true });
    fireEvent.click(screen.getByRole("button", { name: ptBR.export.confirm }));
    expect(exportTarget).toHaveBeenLastCalledWith(asset, chosen, "video");
    expect(useUiStore.getState().exportOptions).toEqual(chosen);

    // A file for another editor keeps only the cuts: no format or quality.
    fireEvent.keyDown(window, { key: "e", ctrlKey: true });
    const again = screen.getByRole("dialog", { name: ptBR.export.title });
    fireEvent.change(within(again).getByLabelText(ptBR.export.target), {
      target: { value: "edl" },
    });
    expect(within(again).queryByLabelText(ptBR.export.preset)).not.toBeInTheDocument();
    expect(within(again).queryByLabelText(ptBR.export.quality)).not.toBeInTheDocument();
    expect(within(again).getByText(ptBR.export.targetHints.edl)).toBeVisible();
    fireEvent.click(within(again).getByRole("button", { name: ptBR.export.confirm }));
    expect(exportTarget).toHaveBeenLastCalledWith(asset, chosen, "edl");
  });

  it("warns about what is unusual in the selected asset", () => {
    app().setProject(
      makeProject([
        makeAsset({
          vfr: true,
          hdr: "hlg",
          rotation: 90,
          inOnedrive: true,
          voiceTrack: 1,
          audio: [
            { codec: "aac", sampleRate: 48_000, channels: 2, language: null },
            { codec: "aac", sampleRate: 44_100, channels: 1, language: null },
          ],
          mixedSampleRates: true,
        }),
      ]),
    );
    render(<AppShell />);

    const info = screen.getByRole("region", { name: ptBR.info.title });
    for (const warning of [
      ptBR.info.warning.vfr,
      ptBR.info.warning.hdr,
      i18n.t("info.warning.rotated", { degrees: 90 }),
      ptBR.info.warning.mixedRates,
      ptBR.info.warning.onedrive,
    ]) {
      expect(within(info).getByText(warning)).toBeVisible();
    }
    // Two tracks: which one is the voice, and how it was chosen.
    expect(within(info).getByRole("combobox", { name: ptBR.info.voiceTrack })).toHaveValue("1");
    expect(within(info).getByText(ptBR.info.voiceChoice.detected)).toBeVisible();
  });

  it("changes the voice track", () => {
    app().setProject(
      makeProject([
        makeAsset({
          audio: [
            { codec: "aac", sampleRate: 48_000, channels: 2, language: null },
            { codec: "aac", sampleRate: 48_000, channels: 1, language: null },
          ],
        }),
      ]),
    );
    render(<AppShell />);
    const select = screen.getByRole("combobox", { name: ptBR.info.voiceTrack });
    fireEvent.change(select, { target: { value: "1" } });
    expect(setVoiceTrack).toHaveBeenCalledExactlyOnceWith(1, 1);
  });

  it("waits while the voice track is looked for", () => {
    app().setProject(
      makeProject([
        makeAsset({
          voiceChoice: "pending",
          audio: [
            { codec: "aac", sampleRate: 48_000, channels: 2, language: null },
            { codec: "aac", sampleRate: 48_000, channels: 1, language: null },
          ],
        }),
      ]),
    );
    render(<AppShell />);
    expect(screen.getByRole("combobox", { name: ptBR.info.voiceTrack })).toBeDisabled();
    expect(screen.getByText(ptBR.info.voiceChoice.pending)).toBeVisible();
  });

  it("lists the media and opens the one that is clicked", () => {
    app().setProject(
      makeProject([makeAsset({ id: 1 }), makeAsset({ id: 2, fileName: "b-roll.mov", hdr: "pq" })]),
    );
    useUiStore.setState({ section: "media" });
    render(<AppShell />);

    const list = screen.getByRole("list", { name: ptBR.media.listLabel });
    expect(within(list).getByText(ptBR.media.badge.hdr)).toBeVisible();
    fireEvent.click(within(list).getByRole("button", { name: /b-roll\.mov/ }));
    expect(app().selectedAssetId).toBe(2);
    expect(useUiStore.getState().section).toBe("home");
  });

  it("shows errors and import summaries until they are closed", () => {
    app().setProject(null);
    app().notify({ kind: "error", code: "wouldOverwriteSource", detail: "same file" });
    app().notify({
      kind: "import",
      outcome: {
        found: 2,
        imported: 1,
        issues: [{ path: "C:\\v\\repetido.mp4", kind: "alreadyImported", detail: "" }],
      },
    });
    render(<AppShell />);

    const alert = screen.getByRole("alert");
    expect(within(alert).getByText(ptBR.errors.wouldOverwriteSource)).toBeVisible();
    expect(within(alert).getByText(i18n.t("errors.detail", { detail: "same file" }))).toBeVisible();
    const notices = screen.getByRole("region", { name: ptBR.notices.label });
    expect(
      within(notices).getByText(i18n.t("import.summary", { count: 1, found: 2 })),
    ).toBeVisible();
    expect(
      within(notices).getByText(`repetido.mp4: ${ptBR.import.issue.alreadyImported}`),
    ).toBeVisible();

    fireEvent.click(within(alert).getByRole("button", { name: ptBR.notices.dismiss }));
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
    expect(app().notices).toHaveLength(1);
  });

  it("loads the edits of the selection and offers undo and redo", () => {
    const asset = makeAsset({ analysed: true });
    app().setProject(makeProject([asset]));
    app().setEdits({
      assetId: asset.id,
      revision: 4,
      operations: [
        {
          id: 1,
          kind: "cut",
          startMs: 3100,
          endMs: 4440,
          state: "accepted",
          manual: false,
          confidence: 100,
          gainCdb: null,
          reason: "silence",
          text: null,
        },
      ],
      sourceDurationMs: 15_000,
      outputDurationMs: 13_660,
      undo: "cuts.accept",
      redo: null,
    });
    render(<AppShell />);
    expect(loadEdits).toHaveBeenCalledWith(asset.id);

    const undo = screen.getByRole("button", { name: ptBR.topbar.undo });
    expect(undo).toBeEnabled();
    expect(undo).toHaveAttribute(
      "title",
      i18n.t("topbar.undoHint", { action: ptBR.edits.action.cuts.accept }),
    );
    expect(screen.getByRole("button", { name: ptBR.topbar.redo })).toBeDisabled();
    fireEvent.click(undo);
    expect(undoEdit).toHaveBeenCalledExactlyOnceWith(asset.id);
    fireEvent.keyDown(window, { key: "z", ctrlKey: true });
    expect(undoEdit).toHaveBeenCalledTimes(2);
    fireEvent.keyDown(window, { key: "Z", ctrlKey: true, shiftKey: true });
    fireEvent.keyDown(window, { key: "y", ctrlKey: true });
    expect(redoEdit).toHaveBeenCalledTimes(2);
    // In a text field, Ctrl+Z is the field's own undo.
    const field = document.createElement("input");
    document.body.append(field);
    fireEvent.keyDown(field, { key: "z", ctrlKey: true });
    expect(undoEdit).toHaveBeenCalledTimes(2);
    field.remove();

    // The timeline describes what it draws, and the cuts panel is there.
    expect(
      screen.getByRole("img", {
        name: i18n.t("timeline.canvasEdited", {
          file: asset.fileName,
          cuts: 1,
          suggested: 0,
          clips: 2,
        }),
      }),
    ).toBeInTheDocument();
    expect(screen.getByRole("heading", { level: 2, name: ptBR.cuts.title })).toBeVisible();
    expect(screen.getByRole("button", { name: ptBR.timeline.fit })).toBeVisible();

    // A split of the timeline, the last thing done: undo takes it first,
    // without the project, and redo puts it back (ADR 0024, item 4).
    act(() => setSplits(asset.id, [8000]));
    expect(undo).toHaveAttribute(
      "title",
      i18n.t("topbar.undoHint", { action: ptBR.edits.action.timeline.split }),
    );
    fireEvent.keyDown(window, { key: "z", ctrlKey: true });
    expect(splitsOf(asset.id)).toEqual([]);
    expect(undoEdit).toHaveBeenCalledTimes(2);
    fireEvent.keyDown(window, { key: "y", ctrlKey: true });
    expect(splitsOf(asset.id)).toEqual([8000]);
    expect(redoEdit).toHaveBeenCalledTimes(2);
    // Once the project changed, undo is the project's again.
    const edits = app().edits;
    if (edits === null) throw new Error("the edits are gone");
    act(() => app().setEdits({ ...edits, revision: 5 }));
    fireEvent.keyDown(window, { key: "z", ctrlKey: true });
    expect(undoEdit).toHaveBeenCalledTimes(3);
    expect(splitsOf(asset.id)).toEqual([8000]);
    act(() => resetSplits());
  });

  it("shows the state of the cuts, subtitles and audio on their tabs", () => {
    const asset = makeAsset({ analysed: true });
    app().setProject(makeProject([asset]));
    app().setEdits({
      assetId: asset.id,
      revision: 2,
      operations: [
        {
          id: 1,
          kind: "cut",
          startMs: 1000,
          endMs: 2000,
          state: "suggested",
          manual: false,
          confidence: 80,
          gainCdb: null,
          reason: "silence",
          text: null,
        },
      ],
      sourceDurationMs: 15_000,
      outputDurationMs: 15_000,
      undo: null,
      redo: null,
    });
    render(<AppShell />);
    const tab = (name: string) => screen.getByRole("tab", { name: new RegExp(`^${name}`) });
    expect(tab(ptBR.tools.cuts)).toHaveTextContent(ptBR.tools.state.suggestions);
    expect(tab(ptBR.tools.captions)).toHaveTextContent(ptBR.tools.state.notAnalysed);
    expect(tab(ptBR.tools.audio)).toHaveTextContent(ptBR.tools.state.off);
    expect(tab(ptBR.tools.text)).toHaveTextContent(new RegExp(`^${ptBR.tools.text}$`));
    act(() =>
      app().upsertTask(
        makeTask({ id: 9, kind: "voicePreview", subject: asset.fileName, status: "running" }),
      ),
    );
    expect(tab(ptBR.tools.audio)).toHaveTextContent(ptBR.tools.state.analysing);
  });

  it("says when an edit is being saved", () => {
    app().setProject(makeProject([makeAsset()]));
    render(<AppShell />);
    expect(screen.getByText(ptBR.topbar.saved)).toBeVisible();
    act(() => app().saveStarted());
    expect(screen.getByText(ptBR.topbar.saving)).toBeVisible();
    act(() => app().saveEnded());
    expect(screen.getByText(ptBR.topbar.saved)).toBeVisible();
  });

  it("opens the command palette with Ctrl+K and runs what is chosen", () => {
    const asset = makeAsset();
    app().setProject(makeProject([asset]));
    render(<AppShell />);
    fireEvent.keyDown(window, { key: "k", ctrlKey: true });
    const search = screen.getByRole("combobox", { name: ptBR.palette.search });
    expect(search).toHaveFocus();
    // Nothing to undo yet: not offered.
    expect(screen.queryByRole("option", { name: ptBR.palette.undo })).toBeNull();
    fireEvent.change(search, { target: { value: "biblioteca" } });
    expect(screen.getAllByRole("option")).toHaveLength(1);
    fireEvent.keyDown(search, { key: "Enter" });
    expect(screen.queryByRole("dialog", { name: ptBR.palette.title })).toBeNull();
    expect(useUiStore.getState().section).toBe("media");

    fireEvent.keyDown(window, { key: "k", ctrlKey: true });
    fireEvent.change(screen.getByRole("combobox"), { target: { value: "exportar" } });
    fireEvent.keyDown(screen.getByRole("combobox"), { key: "Enter" });
    expect(screen.getByRole("dialog", { name: ptBR.export.title })).toBeVisible();
  });

  it("names an unknown command generically", () => {
    const asset = makeAsset();
    app().setProject(makeProject([asset]));
    app().setEdits({
      assetId: asset.id,
      revision: 1,
      operations: [],
      sourceDurationMs: 15_000,
      outputDurationMs: 15_000,
      undo: "captions.split",
      redo: "cuts.accept_all",
    });
    render(<AppShell />);
    expect(screen.getByRole("button", { name: ptBR.topbar.undo })).toHaveAttribute(
      "title",
      i18n.t("topbar.undoHint", { action: ptBR.edits.action.other }),
    );
    expect(screen.getByRole("button", { name: ptBR.topbar.redo })).toHaveAttribute(
      "title",
      i18n.t("topbar.redoHint", { action: ptBR.edits.action.cuts.accept_all }),
    );
  });
});
