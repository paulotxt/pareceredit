import { Download, Redo2, Settings2, Undo2, X } from "lucide-react";
import { useCallback, useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { useTranslation } from "react-i18next";

import { commands } from "@/bindings";
import { Button } from "@/components/ui/button";
import { AudioPanel } from "@/features/audio/AudioPanel";
import { BrandPanel } from "@/features/brand/BrandPanel";
import { RecipesView } from "@/features/batch/RecipesView";
import { CaptionLayer, type CaptionLayerHandle } from "@/features/captions/CaptionLayer";
import { CaptionsPanel } from "@/features/captions/CaptionsPanel";
import { TemplatesView } from "@/features/captions/TemplatesView";
import { SafeAreas } from "@/features/captions/SafeAreas";
import { CutsPanel } from "@/features/cuts/CutsPanel";
import { EffectsPanel } from "@/features/effects/EffectsPanel";
import { ImagePanel } from "@/features/frame/ImagePanel";
import type { Frame } from "@/features/frame/types";
import { WindowOutline, type WindowOutlineHandle } from "@/features/frame/WindowOutline";
import { audibleEffects, EffectsPreview } from "@/features/effects/preview";
import { ExportDialog } from "@/features/export/ExportDialog";
import { HistoryView, useActionName } from "@/features/history/HistoryView";
import { ReviewQueue } from "@/features/review/ReviewQueue";
import { TranscriptPanel } from "@/features/transcript/TranscriptPanel";
import { ImportPrompt } from "@/features/media/ImportButtons";
import { InfoPanel } from "@/features/media/InfoPanel";
import { MediaList } from "@/features/media/MediaList";
import { Player, type PlayerFrame, type PlayerHandle } from "@/features/player/Player";
import { SequencePlayer, type SequencePlayerHandle } from "@/features/player/SequencePlayer";
import { ProxyWaiting } from "@/features/player/ProxyWaiting";
import { ProjectSettings } from "@/features/project/ProjectSettings";
import { ProjectStart } from "@/features/project/ProjectStart";
import { SettingsView } from "@/features/settings/SettingsView";
import { TaskList } from "@/features/tasks/TaskList";
import { SequenceTimeline } from "@/features/timeline/SequenceTimeline";
import { clipIndexAt, landingOf, sequenceOf } from "@/features/timeline/sequence";
import { Timeline, type TimelineEdit } from "@/features/timeline/Timeline";
import { addDropTarget } from "@/features/timeline/videoDrag";
import { redoSplit, undoSplit, useSplitHistory } from "@/features/timeline/splits";
import { MusicPreview } from "@/features/tracks/musicPreview";
import { OverlayLayer, type OverlayLayerHandle } from "@/features/tracks/OverlayLayer";
import { removedStretches } from "@/features/tracks/timemap";
import { TracksPanel } from "@/features/tracks/TracksPanel";
import {
  adjustOperation,
  reportFailure,
  assembleSequence,
  loadSequence,
  startSequence,
  closeProject,
  createProject,
  cutRange,
  exportSequence,
  exportTarget,
  loadAudio,
  loadCaptions,
  loadEdits,
  loadEffects,
  adjustDuckRegion,
  deleteEffect,
  deleteMusic,
  deleteOverlay,
  editCaptionBlocks,
  loadFonts,
  loadFrame,
  loadTracks,
  loadTranscript,
  setEffectTiming,
  setMusicSpan,
  setOverlaySpan,
  openProject,
  pickFilesToImport,
  pickFolderToImport,
  redoEdit,
  redoSequence,
  undoEdit,
  undoSequence,
  exportUpscale,
} from "@/lib/backend";
import { cn } from "@/lib/cn";
import { isTyping } from "@/lib/keys";
import { useAppStore } from "@/store/app";
import { playhead, sequencePlayhead } from "@/store/playhead";
import type { AssetView, CaptionBlockView, CaptionsView, WordView } from "@/lib/types";
import { SECTIONS, TOOLS, type Tool, useUiStore } from "@/store/ui";

import { CommandPalette, type PaletteCommand } from "./CommandPalette";
import { type StatefulTool, useModuleStates } from "./moduleState";
import { Notices } from "./Notices";
import { ShortcutsDialog } from "./ShortcutsDialog";
import { Sidebar } from "./Sidebar";

const NO_WORDS: WordView[] = [];
const NO_BLOCKS: CaptionBlockView[] = [];

/** Height over width of the exported picture: where the overlays are placed. */
function pictureAspect(
  asset: AssetView,
  captions: CaptionsView | null,
  frame: Frame | null,
): number {
  // The output of the export: reframed, its proportions are the format's.
  if (frame !== null && frame.outputWidth > 0) return frame.outputHeight / frame.outputWidth;
  if (captions !== null && captions.width > 0) return captions.height / captions.width;
  // The size as displayed, rotation applied.
  return asset.width > 0 && asset.height > 0 ? asset.height / asset.width : 9 / 16;
}

/** Version reported by the Rust side; `null` outside Tauri (web build, tests). */
function useAppVersion(): string | null {
  const [version, setVersion] = useState<string | null>(null);
  useEffect(() => {
    let cancelled = false;
    commands
      .appInfo()
      .then((info) => {
        if (!cancelled) setVersion(info.version);
      })
      .catch(() => {
        // No Tauri IPC available: the version is simply not shown.
      });
    return () => {
      cancelled = true;
    };
  }, []);
  return version;
}

/** The tools of the panel; cuts, subtitles and audio say their state. */
function ToolTabs({
  asset,
  tool,
  onTool,
}: {
  asset: AssetView;
  tool: Tool;
  onTool: (tool: Tool) => void;
}) {
  const { t } = useTranslation();
  const states = useModuleStates(asset);
  return (
    <div role="tablist" aria-label={t("tools.label")} className="flex gap-1">
      {TOOLS.map((name) => {
        const state = name in states ? states[name as StatefulTool] : null;
        return (
          <button
            key={name}
            type="button"
            role="tab"
            aria-selected={tool === name}
            onClick={() => onTool(name)}
            className={cn(
              "flex flex-1 flex-col items-center rounded-md border px-1 py-1 text-xs transition-colors duration-150",
              tool === name
                ? "border-accent text-foreground"
                : "border-border text-muted hover:text-foreground",
            )}
          >
            <span>{t(`tools.${name}`)}</span>
            {state !== null && (
              <span
                data-state={state}
                className={cn(
                  "text-[10px] leading-tight",
                  state === "suggestions" ? "text-accent" : "text-muted",
                )}
              >
                {t(`tools.state.${state}`)}
              </span>
            )}
          </button>
        );
      })}
    </div>
  );
}

/**
 * Undo: the split of the timeline first, when it is the last thing done.
 * In a sequence the splits are clips of the project, so the session's
 * splits of one video, left from before it, are not undone unseen.
 */
function undo(assetId: number, inSequence: boolean): void {
  if (inSequence) void undoSequence();
  else if (!undoSplit(assetId)) void undoEdit(assetId);
}

/** Redo: the split of the timeline first, when it is the last thing undone. */
function redo(assetId: number, inSequence: boolean): void {
  if (inSequence) void redoSequence();
  else if (!redoSplit(assetId)) void redoEdit(assetId);
}

export function AppShell() {
  const { t } = useTranslation();
  const actionName = useActionName();
  const section = useUiStore((state) => state.section);
  const setSection = useUiStore((state) => state.setSection);
  const tool = useUiStore((state) => state.tool);
  const setTool = useUiStore((state) => state.setTool);
  const project = useAppStore((state) => state.project);
  const assets = useAppStore((state) => state.assets);
  const selectedId = useAppStore((state) => state.selectedAssetId);
  const selected = assets.find((asset) => asset.id === selectedId) ?? null;
  const selectAsset = useAppStore((state) => state.selectAsset);
  const projectId = project?.id ?? null;
  const sequence = useAppStore((state) => state.sequence);
  const inSequence = (sequence?.clips.length ?? 0) > 0;
  const videoCount = useMemo(
    () => assets.filter((asset) => asset.videoCodec !== null).length,
    [assets],
  );
  const version = useAppVersion();
  const player = useRef<PlayerHandle>(null);
  const allEdits = useAppStore((state) => state.edits);
  const edits = allEdits !== null && allEdits.assetId === selectedId ? allEdits : null;
  const selectedAssetId = selected?.id ?? null;
  const analysed = selected?.analysed ?? false;
  const allCaptions = useAppStore((state) => state.captions);
  const captions = allCaptions !== null && allCaptions.assetId === selectedId ? allCaptions : null;
  const fonts = useAppStore((state) => state.fonts);
  const fontUrls = useMemo(() => fonts.map((font) => font.url), [fonts]);
  const safeArea = useUiStore((state) => state.safeArea);
  const captionLayer = useRef<CaptionLayerHandle>(null);
  const allEffects = useAppStore((state) => state.effects);
  const effects = allEffects !== null && allEffects.assetId === selectedId ? allEffects : null;
  // The effects heard while playing: what the export plays, scheduled from
  // the positions Rust gave.
  const effectsPreview = useMemo(() => new EffectsPreview(), []);
  useEffect(() => () => effectsPreview.dispose(), [effectsPreview]);
  useEffect(() => effectsPreview.setEffects(audibleEffects(effects)), [effectsPreview, effects]);
  const allFrame = useAppStore((state) => state.frame);
  const frame = allFrame !== null && allFrame.assetId === selectedId ? allFrame : null;
  const wholeFrame = useUiStore((state) => state.wholeFrame);
  // The whole source with the window drawn over it: only when it moves.
  const outlined = wholeFrame && frame !== null && frame.windows.length > 0;
  const playerFrame = useMemo<PlayerFrame | null>(
    () =>
      frame === null ||
      (frame.windows.length === 0 && frame.colourTableUrl === null) ||
      frame.outputHeight === 0
        ? null
        : {
            aspect: outlined
              ? frame.sourceWidth / frame.sourceHeight
              : frame.outputWidth / frame.outputHeight,
            windows: outlined ? [] : frame.windows,
            colour:
              frame.colourTableUrl === null
                ? null
                : { url: frame.colourTableUrl, size: frame.colourTableSize },
          },
    [frame, outlined],
  );
  const allTracks = useAppStore((state) => state.tracks);
  const tracks = allTracks !== null && allTracks.assetId === selectedId ? allTracks : null;
  const transcript = useAppStore((state) => state.transcript);
  const words =
    transcript !== null && transcript.assetId === selectedId ? transcript.words : NO_WORDS;
  const removed = useMemo(() => removedStretches(edits?.operations ?? []), [edits]);
  // The music heard while playing, with the gains of the export.
  const musicPreview = useMemo(() => new MusicPreview(), []);
  useEffect(() => () => musicPreview.dispose(), [musicPreview]);
  useEffect(
    () => musicPreview.setMusic(tracks?.music ?? [], tracks?.regions ?? [], removed),
    [musicPreview, tracks, removed],
  );
  const overlayLayer = useRef<OverlayLayerHandle>(null);
  const windowOutline = useRef<WindowOutlineHandle>(null);
  const playing = useRef(false);
  const upscaleFor = useCallback(
    (preset: string) =>
      selectedAssetId === null ? Promise.resolve(null) : exportUpscale(selectedAssetId, preset),
    [selectedAssetId],
  );
  const onPlayingChange = useCallback(
    (now: boolean) => {
      playing.current = now;
      effectsPreview.setPlaying(now);
      musicPreview.setPlaying(now);
    },
    [effectsPreview, musicPreview],
  );
  const onFrame = useCallback(
    (mediaTime: number, rate: number) => {
      captionLayer.current?.show(mediaTime);
      overlayLayer.current?.show(mediaTime, playing.current, rate);
      windowOutline.current?.show(mediaTime);
      effectsPreview.frame(mediaTime);
      musicPreview.frame(mediaTime, rate);
    },
    [effectsPreview, musicPreview],
  );
  /** A gesture on the timeline: one command. */
  const onTimelineEdit = useCallback(
    (edit: TimelineEdit) => {
      if (selectedAssetId === null) return;
      const id = selectedAssetId;
      switch (edit.kind) {
        case "musicSpan":
          void setMusicSpan(id, edit.id, edit.span);
          break;
        case "overlaySpan":
          void setOverlaySpan(id, edit.id, edit.span);
          break;
        case "effectTiming":
          void setEffectTiming(id, edit.id, edit.offsetMs, edit.trimStartMs, edit.lengthMs);
          break;
        case "captionBlocks":
          void editCaptionBlocks(id, edit.blocks);
          break;
        case "duckRegion":
          void adjustDuckRegion(id, edit.sourceAtUs, edit.choice, edit.depthDb);
          break;
        case "deleteMusic":
          void deleteMusic(id, edit.id);
          break;
        case "deleteOverlay":
          void deleteOverlay(id, edit.id);
          break;
        case "deleteEffect":
          void deleteEffect(id, edit.id);
          break;
        case "cut":
          void cutRange(id, edit.startMs / 1000, edit.endMs / 1000);
          break;
      }
    },
    [selectedAssetId],
  );
  const onCutRange = useCallback(
    (start: number, end: number) => {
      if (selectedAssetId !== null) void cutRange(selectedAssetId, start, end);
    },
    [selectedAssetId],
  );
  const saving = useAppStore((state) => state.saving);
  const allAudio = useAppStore((state) => state.audio);
  const audio = allAudio !== null && allAudio.assetId === selectedId ? allAudio : null;
  const bypass = useUiStore((state) => state.audioBypass);
  const exportOptions = useUiStore((state) => state.exportOptions);
  const setExportOptions = useUiStore((state) => state.setExportOptions);
  const [exporting, setExporting] = useState(false);
  const [palette, setPalette] = useState(false);
  const [shortcuts, setShortcuts] = useState(false);
  const [projectSettings, setProjectSettings] = useState(false);
  const voiceUrl = audio?.chain !== null ? (audio?.preview?.url ?? null) : null;
  const voice = useMemo(
    () => (voiceUrl === null ? null : { url: voiceUrl, bypass }),
    [voiceUrl, bypass],
  );

  // The edits of the selection, asked again when its analyses finish.
  useEffect(() => {
    if (selectedAssetId !== null) void loadEdits(selectedAssetId);
  }, [selectedAssetId, analysed]);
  // Its words, asked again after every edit, undo and redo: they show what
  // the cuts removed.
  const revision = edits?.revision ?? null;
  useEffect(() => {
    if (selectedAssetId !== null && revision !== null) void loadTranscript(selectedAssetId);
  }, [selectedAssetId, revision]);
  // Its subtitles too: a cut or a corrected word changes them.
  useEffect(() => {
    if (selectedAssetId !== null && revision !== null) void loadCaptions(selectedAssetId);
  }, [selectedAssetId, revision]);
  // Its voice chain: undo and redo change it too.
  useEffect(() => {
    if (selectedAssetId !== null && revision !== null) void loadAudio(selectedAssetId);
  }, [selectedAssetId, revision]);
  // Its sound effects: a cut moves them, undo and redo change them.
  useEffect(() => {
    if (selectedAssetId !== null && revision !== null) void loadEffects(selectedAssetId);
  }, [selectedAssetId, revision]);
  // Its music and overlays: a cut moves the ducking, undo and redo change them.
  useEffect(() => {
    if (selectedAssetId !== null && revision !== null) void loadTracks(selectedAssetId);
  }, [selectedAssetId, revision]);
  // Its picture: the export preset changes the frame, undo and redo change it.
  const framePreset = useUiStore((state) => state.exportOptions.preset);
  useEffect(() => {
    if (selectedAssetId !== null && revision !== null) void loadFrame(selectedAssetId);
  }, [selectedAssetId, revision, framePreset]);
  // The imported fonts, once per project.
  useEffect(() => {
    if (project !== null && project !== undefined) void loadFonts();
  }, [project]);

  // Playback jumps over the accepted cuts.
  const skips = useMemo(
    () =>
      (edits?.operations ?? [])
        .filter((operation) => operation.kind === "cut" && operation.state === "accepted")
        .map((operation) => ({ start: operation.startMs / 1000, end: operation.endMs / 1000 })),
    [edits],
  );
  // Undo and redo take the splits of the timeline first, while one is the
  // last thing done (ADR 0024, item 4); then the project.
  const splitHistory = useSplitHistory(selected?.id ?? null);
  // What undo and redo would do: in a sequence, the last edit of the project
  // as the sequence reports it.
  const undoLabel = inSequence
    ? (sequence?.undo ?? null)
    : (splitHistory.undo ?? edits?.undo ?? null);
  const redoLabel = inSequence
    ? (sequence?.redo ?? null)
    : (splitHistory.redo ?? edits?.redo ?? null);
  const sequencePlayer = useRef<SequencePlayerHandle>(null);
  const mirror = useMemo(() => (sequence === null ? null : sequenceOf(sequence)), [sequence]);
  // The playhead of the sequence moved: the player of the sequence shows it,
  // or starts there when it is not on screen yet.
  const seekSequence = useCallback(
    (us: number): void => {
      sequencePlayhead.us = us;
      setSection("home");
      sequencePlayer.current?.seek(us);
    },
    [setSection],
  );
  // A panel asks for an instant of its video: in a sequence, where a clip
  // shows it, the clip on screen first.
  const seek = (seconds: number): void => {
    playhead.seconds = seconds;
    if (inSequence && mirror !== null && selectedAssetId !== null) {
      const current = clipIndexAt(mirror, sequencePlayhead.us);
      const at = landingOf(mirror, selectedAssetId, seconds * 1_000_000, current);
      if (at !== null) seekSequence(at);
      else reportFailure("notInSequence", selected?.fileName ?? "");
      return;
    }
    setSection("home");
    player.current?.seek(seconds);
  };
  // What the panels of the chosen video follow while the sequence plays.
  const onSequenceFrame = useCallback((assetId: number, mediaTime: number): void => {
    if (assetId === useAppStore.getState().selectedAssetId) playhead.seconds = mediaTime;
  }, []);
  const chooseAsset = useCallback(
    (assetId: number): void => {
      if (assetId !== useAppStore.getState().selectedAssetId) selectAsset(assetId);
    },
    [selectAsset],
  );

  // The sequence of the project, asked when it opens.
  useEffect(() => {
    if (projectId !== null) void loadSequence();
  }, [projectId]);
  // A video dropped on the timeline of one video starts the sequence with
  // the video on screen: before it when dropped on its first half.
  const timelineSection = useRef<HTMLElement>(null);
  const [dropHover, setDropHover] = useState(false);
  useEffect(() => {
    const element = timelineSection.current;
    if (element === null || inSequence || selectedAssetId === null) return;
    return addDropTarget({
      element,
      hover: (point) => setDropHover(point !== null),
      drop: (assetId, point) => {
        setDropHover(false);
        const box = element.getBoundingClientRect();
        const before = point.x < box.left + box.width / 2;
        void startSequence(before ? [assetId, selectedAssetId] : [selectedAssetId, assetId]);
      },
    });
  }, [inSequence, selectedAssetId]);

  // Ctrl+K opens the command palette; Ctrl+E exports the selected asset, or
  // the sequence while it is on screen;
  // Ctrl+Z and Ctrl+Shift+Z (or Ctrl+Y) undo and redo, from anywhere in the
  // app but a text field.
  useEffect(() => {
    const onKey = (event: KeyboardEvent): void => {
      if (!event.ctrlKey || event.altKey) return;
      const key = event.key.toLowerCase();
      if (key === "k" && !event.shiftKey) setPalette(true);
      else if (key === "e" && !event.shiftKey && (selected !== null || inSequence))
        setExporting(true);
      else if (selected === null) return;
      // In a text field, undo and redo are the field's own.
      else if (isTyping(event.target)) return;
      else if (key === "z" && !event.shiftKey) undo(selected.id, inSequence);
      else if ((key === "z" && event.shiftKey) || key === "y") redo(selected.id, inSequence);
      else return;
      event.preventDefault();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [selected, inSequence]);

  const hasProject = project !== null && project !== undefined;

  // What Ctrl+K offers: only what can be done now.
  const paletteCommands = useMemo((): PaletteCommand[] => {
    const list: PaletteCommand[] = [];
    const add = (id: string, label: string, run: () => void, shortcut?: string): void => {
      list.push(shortcut === undefined ? { id, label, run } : { id, label, run, shortcut });
    };
    if (selected !== null) {
      add("export", t("palette.export"), () => setExporting(true), "Ctrl+E");
      if (undoLabel !== null)
        add("undo", t("palette.undo"), () => undo(selected.id, inSequence), "Ctrl+Z");
      if (redoLabel !== null)
        add("redo", t("palette.redo"), () => redo(selected.id, inSequence), "Ctrl+Shift+Z");
      for (const name of TOOLS) {
        add(`tool-${name}`, t("palette.tool", { tool: t(`tools.${name}`) }), () => {
          setSection("home");
          setTool(name);
        });
      }
    }
    if (hasProject) {
      add("project-settings", t("palette.projectSettings"), () => setProjectSettings(true));
      add("import-files", t("palette.importFiles"), () => void pickFilesToImport());
      add("import-folder", t("palette.importFolder"), () => void pickFolderToImport());
      add("close", t("palette.close"), () => void closeProject());
    }
    add("shortcuts", t("palette.shortcuts"), () => setShortcuts(true));
    add("new", t("palette.newProject"), () => void createProject());
    add("open", t("palette.openProject"), () => void openProject());
    for (const name of SECTIONS) {
      add(`section-${name}`, t("palette.section", { section: t(`sections.${name}.title`) }), () =>
        setSection(name),
      );
    }
    return list;
  }, [t, selected, undoLabel, redoLabel, inSequence, hasProject, setSection, setTool]);

  let content: ReactNode;
  if (section === "settings") {
    content = <SettingsView />;
  } else if (project === undefined) {
    content = <p className="text-sm text-muted">{t("start.loading")}</p>;
  } else if (section === "home" || section === "projects") {
    if (!hasProject || section === "projects") content = <ProjectStart />;
    else if (assets.length === 0) content = <ImportPrompt />;
    else if (selected === null)
      content = <p className="text-sm text-muted">{t("player.noSelection")}</p>;
    else if (inSequence && mirror !== null)
      content = (
        <SequencePlayer
          ref={sequencePlayer}
          sequence={mirror}
          assets={assets}
          onFrame={onSequenceFrame}
        />
      );
    else if (selected.proxyUrl === null) content = <ProxyWaiting asset={selected} />;
    else
      content = (
        <Player
          // A new player per media: the I/O marks of another one do not carry over.
          key={selected.id}
          ref={player}
          asset={selected}
          skips={skips}
          onFrame={onFrame}
          voice={voice}
          onCutRange={onCutRange}
          onPlayingChange={onPlayingChange}
          frame={playerFrame}
          overlay={
            outlined ? (
              <WindowOutline ref={windowOutline} windows={frame.windows} />
            ) : (
              <>
                <OverlayLayer
                  ref={overlayLayer}
                  overlays={tracks?.overlays ?? []}
                  removed={removed}
                  pictureAspect={pictureAspect(selected, captions, frame)}
                />
                <CaptionLayer ref={captionLayer} captions={captions} fontUrls={fontUrls} />
                {safeArea !== null && <SafeAreas platform={safeArea} />}
              </>
            )
          }
        />
      );
  } else if (section === "media") {
    content = hasProject ? (
      <MediaList onOpen={() => setSection("home")} />
    ) : (
      <p className="text-sm text-muted">{t("sections.media.needsProject")}</p>
    );
  } else if (section === "templates") {
    content = hasProject ? (
      <TemplatesView asset={selected} />
    ) : (
      <p className="text-sm text-muted">{t("sections.templates.empty")}</p>
    );
  } else if (section === "recipes") {
    content = <RecipesView />;
  } else if (section === "history") {
    content = hasProject ? (
      <HistoryView />
    ) : (
      <p className="text-sm text-muted">{t("sections.history.needsProject")}</p>
    );
  } else {
    // Every section is handled above.
    content = null;
  }

  return (
    <div className="flex h-full">
      <Sidebar />
      <div className="flex min-w-0 flex-1 flex-col">
        <header
          aria-label={t("topbar.label")}
          className="flex h-12 shrink-0 items-center justify-between gap-4 border-b border-border px-4"
        >
          <div className="flex min-w-0 items-baseline gap-3">
            <span className="truncate text-sm">
              {hasProject ? (
                project.name
              ) : (
                <span className="text-muted">{t("topbar.noProject")}</span>
              )}
            </span>
            {hasProject && (
              <span role="status" className="shrink-0 text-xs text-muted">
                {saving > 0 ? t("topbar.saving") : t("topbar.saved")}
              </span>
            )}
          </div>
          <div className="flex shrink-0 items-center gap-2">
            {version !== null && (
              <span className="font-mono text-xs text-muted">{t("app.version", { version })}</span>
            )}
            {selected !== null && (
              <>
                <Button
                  variant="ghost"
                  size="icon"
                  className="size-8"
                  disabled={undoLabel === null}
                  aria-label={t("topbar.undo")}
                  title={
                    undoLabel !== null
                      ? t("topbar.undoHint", { action: actionName(undoLabel) })
                      : t("topbar.nothingToUndo")
                  }
                  onClick={() => undo(selected.id, inSequence)}
                >
                  <Undo2 aria-hidden />
                </Button>
                <Button
                  variant="ghost"
                  size="icon"
                  className="size-8"
                  disabled={redoLabel === null}
                  aria-label={t("topbar.redo")}
                  title={
                    redoLabel !== null
                      ? t("topbar.redoHint", { action: actionName(redoLabel) })
                      : t("topbar.nothingToRedo")
                  }
                  onClick={() => redo(selected.id, inSequence)}
                >
                  <Redo2 aria-hidden />
                </Button>
              </>
            )}
            {hasProject && (
              <>
                <Button
                  variant="ghost"
                  size="icon"
                  className="size-8"
                  aria-label={t("topbar.projectSettings")}
                  title={t("topbar.projectSettings")}
                  onClick={() => setProjectSettings(true)}
                >
                  <Settings2 aria-hidden />
                </Button>
                <Button
                  variant="primary"
                  size="sm"
                  disabled={selected === null && !inSequence}
                  title={inSequence ? t("topbar.exportSequenceHint") : t("topbar.exportHint")}
                  onClick={() => {
                    if (selected !== null || inSequence) setExporting(true);
                  }}
                >
                  <Download aria-hidden />
                  {t("topbar.export")}
                </Button>
                <Button variant="ghost" size="sm" onClick={() => void closeProject()}>
                  <X aria-hidden />
                  {t("topbar.close")}
                </Button>
              </>
            )}
          </div>
        </header>
        <div className="flex min-h-0 flex-1">
          <main className="flex min-w-0 flex-1 flex-col">
            <section className="flex min-h-0 flex-1 flex-col items-center gap-4 overflow-y-auto p-6">
              <h1 className="self-start text-lg font-semibold">{t(`sections.${section}.title`)}</h1>
              <div className="flex min-h-0 w-full flex-1 flex-col items-center justify-center">
                {content}
              </div>
            </section>
            <section
              ref={timelineSection}
              aria-label={t("timeline.label")}
              className={cn(
                "relative flex h-56 shrink-0 items-center border-t border-border bg-surface px-4 py-2",
                dropHover && "outline outline-2 -outline-offset-2 outline-accent",
              )}
            >
              {dropHover && (
                <p className="pointer-events-none absolute inset-x-0 top-1 z-10 text-center text-xs text-accent">
                  {t("timeline.dropHere")}
                </p>
              )}
              {!inSequence && selected !== null && videoCount >= 2 && sequence !== null && (
                <Button
                  variant="secondary"
                  size="sm"
                  className="absolute bottom-1 left-4 z-10 h-6 px-2 text-xs"
                  title={t("timeline.assembleHint")}
                  onClick={() => void assembleSequence()}
                >
                  {t("timeline.assemble")}
                </Button>
              )}
              {inSequence && sequence !== null ? (
                <SequenceTimeline
                  sequence={sequence}
                  assets={assets}
                  selectedAssetId={selectedAssetId}
                  onSeek={seekSequence}
                  onSelectAsset={chooseAsset}
                />
              ) : selected !== null ? (
                <Timeline
                  asset={selected}
                  operations={edits?.operations ?? []}
                  effects={effects?.effects ?? []}
                  tracks={tracks}
                  captions={captions?.blocks ?? NO_BLOCKS}
                  words={words}
                  onEdit={onTimelineEdit}
                  onSeek={seek}
                  onAdjust={(operationId, startMs, endMs) =>
                    void adjustOperation(selected.id, operationId, startMs, endMs)
                  }
                />
              ) : (
                <p className="w-full text-center text-sm text-muted">{t("timeline.empty")}</p>
              )}
            </section>
          </main>
          <aside
            aria-label={t("panel.label")}
            className="flex w-96 shrink-0 flex-col gap-6 overflow-y-auto border-l border-border bg-surface p-4"
          >
            {selected !== null ? (
              <>
                <ToolTabs asset={selected} tool={tool} onTool={setTool} />
                {tool === "cuts" && <CutsPanel asset={selected} onSeek={seek} />}
                {tool === "text" && <TranscriptPanel asset={selected} onSeek={seek} />}
                {tool === "captions" && <CaptionsPanel asset={selected} onSeek={seek} />}
                {tool === "audio" && <AudioPanel asset={selected} />}
                {tool === "effects" && <EffectsPanel asset={selected} onSeek={seek} />}
                {tool === "tracks" && <TracksPanel asset={selected} />}
                {tool === "image" && <ImagePanel asset={selected} />}
                {tool === "brand" && <BrandPanel asset={selected} />}
                {tool === "review" && <ReviewQueue asset={selected} onSeek={seek} />}
                <InfoPanel asset={selected} />
              </>
            ) : (
              <section className="flex flex-col gap-2">
                <h2 className="text-sm font-semibold">{t("panel.title")}</h2>
                <p className="text-sm text-muted">{t("panel.empty")}</p>
              </section>
            )}
            {hasProject && <TaskList />}
          </aside>
        </div>
      </div>
      <Notices />
      {projectSettings && hasProject && (
        <ProjectSettings onClose={() => setProjectSettings(false)} />
      )}
      {palette && <CommandPalette commands={paletteCommands} onClose={() => setPalette(false)} />}
      {shortcuts && <ShortcutsDialog onClose={() => setShortcuts(false)} />}
      {exporting && inSequence && (
        <ExportDialog
          options={exportOptions}
          sequence
          withTargets
          onClose={() => setExporting(false)}
          onExport={(options, target) => {
            setExporting(false);
            setExportOptions(options);
            void exportSequence(options, target ?? "video");
          }}
        />
      )}
      {exporting && !inSequence && selected !== null && (
        <ExportDialog
          options={exportOptions}
          upscaleFor={upscaleFor}
          onClose={() => setExporting(false)}
          withTargets
          onExport={(options, target) => {
            setExporting(false);
            setExportOptions(options);
            void exportTarget(selected, options, target ?? "video");
          }}
        />
      )}
    </div>
  );
}
