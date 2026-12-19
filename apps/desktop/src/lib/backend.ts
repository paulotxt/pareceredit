/**
 * Bridge to the Rust side: every command the interface uses goes through
 * here, so errors are reported in one place and the store stays in sync.
 */
import { Channel } from "@tauri-apps/api/core";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { open, save } from "@tauri-apps/plugin-dialog";

import {
  commands,
  type AssetBrandView,
  type BrandFileView,
  type BrandKitView_Serialize,
  type FolderKind,
  type FrameView_Serialize,
  type ProjectSettingsView,
  type RelinkOutcome,
  type TracksView,
  type UpdaterView,
  type SequenceFormatView,
  type SequenceTracksView,
  type TransitionKindView,
} from "@/bindings";
import { isInterchange, type ExportTarget } from "@/features/export/ExportDialog";
import { frameFrom, type Colour, type Lut } from "@/features/frame/types";
import {
  sequenceTracksFrom,
  tracksFrom,
  type MusicClip,
  type SequenceOverlayClip,
  type SequenceTracks,
  type Tracks,
} from "@/features/tracks/types";
import i18n from "@/i18n";
import { fileStem } from "@/lib/format";
import type {
  AppEvent,
  AssetView,
  AudioChainInput,
  AudioView,
  EffectsView,
  SoundView,
  ExportOptions,
  RecipeInput,
  RecipesView,
  BlockEditView,
  CaptionsView,
  CommandError,
  CutsRequest,
  EditView,
  FontView,
  HistoryEntryView,
  ModelsView,
  PreferencesView,
  UpdateView,
  OperationStateView,
  ProjectView,
  SequenceView,
  WaveformWindow,
} from "@/lib/types";
import { type InterfaceErrorCode, useAppStore } from "@/store/app";
import { useUiStore } from "@/store/ui";

const PROJECT_FILTER = { name: "ParecerEdit", extensions: ["autoedit"] };
const MEDIA_EXTENSIONS = ["mp4", "mov", "m4v", "mkv", "webm", "avi", "mts", "m2ts", "mxf"];

function isCommandError(error: unknown): error is CommandError {
  return typeof error === "object" && error !== null && "code" in error && "detail" in error;
}

/** Whether the interface runs inside the app, with the Rust side to talk to. */
function inApp(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

/**
 * Writes a failure of the interface to the app's log. Command errors are not
 * sent: the Rust side already wrote them.
 */
export function logInterfaceError(text: string): void {
  if (!inApp()) return;
  commands.logWebviewError(text).catch((error: unknown) => {
    console.error("the log did not take the error", error);
  });
}

function describe(error: unknown): string {
  if (error instanceof Error) return `${error.name}: ${error.message}`;
  return String(error);
}

/** Shows a failure that started in the interface and writes it to the log. */
export function reportFailure(code: InterfaceErrorCode, detail: string): void {
  console.error(code, detail);
  logInterfaceError(`${code}: ${detail}`);
  useAppStore.getState().notify({ kind: "error", code, detail });
}

/** Shows a failure to the user; one that started in the interface is also logged. */
export function reportError(error: unknown): void {
  if (isCommandError(error)) {
    console.error(error);
    useAppStore.getState().notify({ kind: "error", code: error.code, detail: error.detail });
  } else {
    reportFailure("unexpected", describe(error));
  }
}

/**
 * Starts playing `element`. A play interrupted by a pause or a new source is
 * not a failure; any other refusal is.
 */
export function playMedia(element: HTMLMediaElement): void {
  element.play().catch((error: unknown) => {
    if (error instanceof DOMException && error.name === "AbortError") return;
    reportFailure("playback", describe(error));
  });
}

/** Turns the error of a media element into a notice. */
export function reportMediaError(element: HTMLMediaElement): void {
  const error = element.error;
  reportFailure(
    "playback",
    error === null ? "unknown media error" : `media error ${error.code}: ${error.message}`,
  );
}

/** Runs an action that talks to the Rust side; a failure becomes a notice. */
async function guarded(action: () => Promise<void>): Promise<void> {
  try {
    await action();
  } catch (error) {
    reportError(error);
  }
}

export function applyEvent(event: AppEvent): void {
  const store = useAppStore.getState();
  if (event.type === "task") store.upsertTask(event.payload);
  else if (event.type === "asset") {
    const known = store.assets.some((asset) => asset.id === event.payload.id);
    store.upsertAsset(event.payload);
    // A video imported into a project with a sequence went to its end.
    if (!known && (store.sequence?.clips.length ?? 0) > 0) void loadSequence();
  } else if (event.type === "batchFile") store.addBatchFile(event.payload);
  // The treated voice is ready: the player gets it, and the preview of the
  // sequence when the video is in it.
  else if (event.type === "audioPreview") {
    voicesAsked.delete(event.payload);
    if (event.payload === store.selectedAssetId) void loadAudio(event.payload);
    if (store.sequence?.clips.some((clip) => clip.assetId === event.payload) === true)
      void loadSequencePreview();
  }
  // A transcription or a lined-up sound entered the project: what is shown
  // of it is read again.
  else if (event.payload === store.selectedAssetId) {
    void loadEdits(event.payload);
    void loadTranscript(event.payload);
    void loadAudio(event.payload);
  }
}

async function refreshRecents(): Promise<void> {
  useAppStore.getState().setRecents(await commands.recentProjects());
}

/**
 * Shows a project that was just created or opened. The work queued for its
 * media while it opened is asked for again: showing a project starts from an
 * empty task list, and a task still waiting in the queue sends no event.
 */
async function showProject(project: ProjectView): Promise<void> {
  const store = useAppStore.getState();
  store.setProject(project);
  store.setTasks(await commands.tasksSnapshot());
  await refreshRecents();
}

/**
 * Connects to the Rust side and loads the current state. Outside Tauri (the
 * web build used by the browser tests without a mocked IPC) every call fails
 * and the interface starts empty.
 */
export async function connect(): Promise<void> {
  const store = useAppStore.getState();
  try {
    const channel = new Channel<AppEvent>();
    channel.onmessage = applyEvent;
    await commands.subscribe(channel);
    store.setProject(await commands.currentProject());
    store.setTasks(await commands.tasksSnapshot());
    await refreshRecents();
    await getCurrentWebview().onDragDropEvent((event) => {
      if (event.payload.type === "drop")
        void dropFiles(event.payload.paths, event.payload.position);
    });
  } catch (error) {
    // In the app this is a real failure; in the web build there is simply no
    // backend, and the interface starts empty.
    if (inApp()) reportError(error);
    else console.warn("backend not available", error);
    if (useAppStore.getState().project === undefined) store.setProject(null);
  }
}

export function createProject(): Promise<void> {
  return guarded(async () => {
    const folder = await commands.defaultProjectDir();
    const path = await save({
      filters: [PROJECT_FILTER],
      defaultPath: folder === null ? undefined : `${folder}\\`,
    });
    if (path === null) return;
    await showProject(await commands.createProject(path, fileStem(path)));
  });
}

export function openProject(path?: string): Promise<void> {
  return guarded(async () => {
    const chosen = path ?? (await open({ filters: [PROJECT_FILTER], multiple: false }));
    if (chosen === null) return;
    await showProject(await commands.openProject(chosen));
  });
}

/** What the project settings show; `null` when it could not be read (reported). */
export async function fetchProjectSettings(): Promise<ProjectSettingsView | null> {
  try {
    return await commands.projectSettings();
  } catch (error) {
    reportError(error);
    return null;
  }
}

/** Renames the open project; `null` when refused (reported). */
export async function renameProject(name: string): Promise<ProjectSettingsView | null> {
  try {
    const view = await writing(() => commands.renameProject(name));
    useAppStore.getState().setProjectName(view.name);
    return view;
  } catch (error) {
    reportError(error);
    return null;
  }
}

export function closeProject(): Promise<void> {
  return guarded(async () => {
    await commands.closeProject();
    useAppStore.getState().setProject(null);
  });
}

/** The extensions of the sound files the music takes. */
export const MUSIC_EXTENSIONS = [
  "mp3",
  "wav",
  "flac",
  "ogg",
  "m4a",
  "aac",
  "aif",
  "aiff",
  "opus",
  "wma",
] as const;

function isMusicFile(path: string): boolean {
  const dot = path.lastIndexOf(".");
  const extension = dot < 0 ? "" : path.slice(dot + 1).toLowerCase();
  return (MUSIC_EXTENSIONS as readonly string[]).includes(extension);
}

/**
 * A place of the window that takes sound files dropped from Windows (ADR
 * 0029, item 7); points in CSS pixels of the window.
 */
export interface FileDropTarget {
  contains: (x: number, y: number) => boolean;
  drop: (paths: string[], x: number, y: number) => Promise<void>;
}

const fileDropTargets = new Set<FileDropTarget>();

/** Registers `target` until the function returned is called. */
export function addFileDropTarget(target: FileDropTarget): () => void {
  fileDropTargets.add(target);
  return () => {
    fileDropTargets.delete(target);
  };
}

/**
 * Files dropped from Windows at `position`, in physical pixels of the
 * window: the sound files that fall on a target go to it, everything else
 * to the import, as always.
 */
export async function dropFiles(
  paths: string[],
  position: { x: number; y: number },
): Promise<void> {
  const scale = window.devicePixelRatio || 1;
  const x = position.x / scale;
  const y = position.y / scale;
  const target = [...fileDropTargets].find((each) => each.contains(x, y));
  const sounds = target === undefined ? [] : paths.filter(isMusicFile);
  const rest = paths.filter((path) => !sounds.includes(path));
  if (target !== undefined && sounds.length > 0) await target.drop(sounds, x, y);
  if (rest.length > 0) await importPaths(rest);
}

export function importPaths(paths: string[]): Promise<void> {
  return guarded(async () => {
    const store = useAppStore.getState();
    if (paths.length === 0 || store.project === null || store.project === undefined) return;
    store.setImporting(true);
    try {
      const outcome = await commands.importPaths(paths);
      // Only worth a notice when something was left out or nothing was found.
      if (outcome.issues.length > 0 || outcome.found === 0)
        store.notify({ kind: "import", outcome });
    } finally {
      store.setImporting(false);
    }
  });
}

export function pickFilesToImport(): Promise<void> {
  return guarded(async () => {
    const paths = await open({
      multiple: true,
      filters: [{ name: i18n.t("dialogs.video"), extensions: MEDIA_EXTENSIONS }],
    });
    if (paths !== null) await importPaths(paths);
  });
}

export function pickFolderToImport(): Promise<void> {
  return guarded(async () => {
    const folder = await open({ directory: true, multiple: false });
    if (folder !== null) await importPaths([folder]);
  });
}

/** Asks where to export `asset` and starts the export with `options`. */
export function exportAsset(asset: AssetView, options: ExportOptions): Promise<void> {
  return guarded(async () => {
    const path = await save({
      filters: [{ name: "MP4", extensions: ["mp4"] }],
      defaultPath: i18n.t("dialogs.exportFile", { name: fileStem(asset.originalPath) }),
    });
    if (path !== null) await commands.exportAsset(asset.id, path, options);
  });
}

/** File extension and dialog filter of each target of the export. */
const TARGET_FILES: Record<ExportTarget, { name: string; extension: string }> = {
  video: { name: "MP4", extension: "mp4" },
  captions: { name: "ProRes 4444 (MOV)", extension: "mov" },
  fcpxml: { name: "FCPXML", extension: "fcpxml" },
  edl: { name: "EDL", extension: "edl" },
  premiere: { name: "Premiere XML", extension: "xml" },
};

/**
 * Asks where to write `target` of `asset` and writes it: the video and the
 * subtitles alone are tasks; a file for another editor is written at once,
 * and a notice says where.
 */
export function exportTarget(
  asset: AssetView,
  options: ExportOptions,
  target: ExportTarget,
): Promise<void> {
  if (target === "video") return exportAsset(asset, options);
  return guarded(async () => {
    const file = TARGET_FILES[target];
    const path = await save({
      filters: [{ name: file.name, extensions: [file.extension] }],
      defaultPath: i18n.t(`dialogs.exportTargets.${target}`, {
        name: fileStem(asset.originalPath),
      }),
    });
    if (path === null) return;
    if (target === "captions") {
      await commands.exportCaptionVideo(asset.id, path, options);
    } else if (isInterchange(target)) {
      const written = await commands.exportInterchange(asset.id, path, target);
      useAppStore.getState().notify({ kind: "written", path: written });
    }
  });
}

export function cancelTask(id: number): Promise<void> {
  return guarded(async () => {
    await commands.cancelTask(id);
  });
}

/** Chooses the audio track that carries the voice. */
export function setVoiceTrack(assetId: number, track: number): Promise<void> {
  return guarded(async () => {
    useAppStore.getState().upsertAsset(await writing(() => commands.setVoiceTrack(assetId, track)));
  });
}

/**
 * Asks the user for the moved file of a missing asset and points the asset at
 * it. The Rust side refuses a file with other content.
 */
export function relinkAsset(assetId: number): Promise<void> {
  return guarded(async () => {
    const path = await open({
      multiple: false,
      filters: [{ name: i18n.t("dialogs.video"), extensions: MEDIA_EXTENSIONS }],
    });
    if (path === null) return;
    useAppStore.getState().upsertAsset(await commands.relinkAsset(assetId, path));
  });
}

/**
 * Asks for a folder and looks there for every missing asset of the project.
 * `null` when the user gave up or the search failed (reported).
 */
export async function relinkFromFolder(): Promise<RelinkOutcome | null> {
  try {
    const folder = await open({ directory: true, multiple: false });
    if (folder === null) return null;
    return await commands.relinkFromFolder(folder);
  } catch (error) {
    reportError(error);
    return null;
  }
}

/**
 * Queues again what an asset still lacks: its proxy and its analyses. For
 * when an attempt failed or was cancelled.
 */
export function prepareAsset(assetId: number): Promise<void> {
  return guarded(async () => {
    await commands.prepareAsset(assetId);
  });
}

/** The edits made to the open project, newest first. Rejects when they cannot be read. */
export function fetchHistory(): Promise<HistoryEntryView[]> {
  return commands.editHistory();
}

/** Asks where to save the diagnostics report. Resolves to the path, or null if cancelled. */
export async function exportDiagnostics(): Promise<string | null> {
  try {
    const path = await save({
      filters: [{ name: i18n.t("dialogs.text"), extensions: ["txt"] }],
      defaultPath: i18n.t("dialogs.diagnosticsFile"),
    });
    if (path === null) return null;
    await commands.exportDiagnostics(path);
    return path;
  } catch (error) {
    reportError(error);
    return null;
  }
}

/**
 * Runs a command that writes to the project. Each command is saved by the
 * Rust side before it answers (or not applied at all), so the project is
 * saved again as soon as no write is waiting for its answer.
 */
async function writing<T>(call: () => Promise<T>): Promise<T> {
  useAppStore.getState().saveStarted();
  try {
    return await call();
  } finally {
    useAppStore.getState().saveEnded();
  }
}

/** Runs a command that changes the edits of an asset and shows them. */
function editing(call: () => Promise<EditView>): Promise<void> {
  return guarded(async () => {
    useAppStore.getState().setEdits(await writing(call));
  });
}

export function loadEdits(assetId: number): Promise<void> {
  return guarded(async () => {
    useAppStore.getState().setEdits(await commands.editView(assetId));
  });
}

export function suggestCuts(assetId: number, request: CutsRequest): Promise<void> {
  return editing(() => commands.suggestCuts(assetId, request));
}

export function setOperationState(
  assetId: number,
  operationId: number,
  state: OperationStateView,
): Promise<void> {
  return editing(() => commands.setOperationState(assetId, operationId, state));
}

export function acceptAllCuts(assetId: number): Promise<void> {
  return editing(() => commands.acceptAllCuts(assetId));
}

export function adjustOperation(
  assetId: number,
  operationId: number,
  startMs: number,
  endMs: number,
): Promise<void> {
  return editing(() => commands.adjustOperation(assetId, operationId, startMs, endMs));
}

/** Cuts the stretch from `start` to `end`, in seconds of the media, by hand. */
export function cutRange(assetId: number, start: number, end: number): Promise<void> {
  return editing(() =>
    commands.cutRange(assetId, Math.round(start * 1000), Math.round(end * 1000)),
  );
}

export function undoEdit(assetId: number): Promise<void> {
  return editing(() => commands.undo(assetId));
}

export function redoEdit(assetId: number): Promise<void> {
  return editing(() => commands.redo(assetId));
}

export function loadSequence(): Promise<void> {
  return guarded(async () => {
    useAppStore.getState().setSequence(await commands.sequenceView());
  });
}

/**
 * Runs a command that edits the sequence and shows it. The undo history is
 * the project's, so the edits of the selected video are read again for what
 * undo and redo would do next.
 */
function sequencing(call: () => Promise<SequenceView>): Promise<void> {
  return guarded(async () => {
    const store = useAppStore.getState();
    store.setSequence(await writing(call));
    const selected = useAppStore.getState().selectedAssetId;
    if (selected !== null) store.setEdits(await commands.editView(selected));
  });
}

/** "Montar sequência": every video, whole, in import order. */
export function assembleSequence(): Promise<void> {
  return sequencing(() => commands.assembleSequence());
}

/** The first video dragged onto the timeline: the one on screen and it, in this order. */
export function startSequence(assetIds: number[]): Promise<void> {
  return sequencing(() => commands.startSequence(assetIds));
}

/** "Desfazer a sequência". */
export function clearSequence(): Promise<void> {
  return sequencing(() => commands.clearSequence());
}

export function insertClip(
  assetId: number,
  startUs: number,
  endUs: number,
  index: number,
): Promise<void> {
  return sequencing(() => commands.insertClip(assetId, startUs, endUs, index));
}

export function moveClip(clipId: number, index: number): Promise<void> {
  return sequencing(() => commands.moveClip(clipId, index));
}

export function trimClip(clipId: number, startUs: number, endUs: number): Promise<void> {
  return sequencing(() => commands.trimClip(clipId, startUs, endUs));
}

export function splitClip(clipId: number, atUs: number): Promise<void> {
  return sequencing(() => commands.splitClip(clipId, atUs));
}

export function deleteClips(clipIds: number[]): Promise<void> {
  return sequencing(() => commands.deleteClips(clipIds));
}

/** Puts or changes the transition into a clip: one step of the history (ADR 0030, item 13). */
export function setTransition(
  clipId: number,
  kind: TransitionKindView,
  durationUs: number,
): Promise<void> {
  return sequencing(() => commands.setTransition(clipId, { kind, durationUs }));
}

export function clearTransition(clipId: number): Promise<void> {
  return sequencing(() => commands.clearTransition(clipId));
}

/** Asks where to write the sequence and starts its export (ADR 0025, item 14). */
export function exportSequence(
  options: ExportOptions,
  target: ExportTarget = "video",
): Promise<void> {
  return guarded(async () => {
    if (target === "video") {
      const path = await save({
        filters: [{ name: "MP4", extensions: ["mp4"] }],
        defaultPath: i18n.t("dialogs.exportSequence"),
      });
      if (path !== null) await commands.exportSequence(path, options);
      return;
    }
    // A file for another editor is written at once (ADR 0025, item 21).
    if (!isInterchange(target)) return;
    const file = TARGET_FILES[target];
    const path = await save({
      filters: [{ name: file.name, extensions: [file.extension] }],
      defaultPath: i18n.t(`dialogs.exportSequenceTargets.${target}`),
    });
    if (path === null) return;
    const written = await commands.exportSequenceInterchange(path, target);
    useAppStore.getState().notify({ kind: "written", path: written });
  });
}

/** The format of the sequence; `null` without clips or when it cannot be read (reported). */
export async function fetchSequenceFormat(): Promise<SequenceFormatView | null> {
  try {
    return await commands.sequenceFormat();
  } catch (error) {
    reportError(error);
    return null;
  }
}

/**
 * Chooses the format of the sequence, or (`null`) lets it follow the first
 * clip; the format afterwards, `undefined` when refused (reported).
 */
export async function chooseSequenceFormat(
  format: SequenceFormatView | null,
): Promise<SequenceFormatView | null | undefined> {
  try {
    return await commands.setSequenceFormat(format);
  } catch (error) {
    reportError(error);
    return undefined;
  }
}

/** Takes a stretch of sequence time, in microseconds, out of the sequence. */
export function cutSequence(startUs: number, endUs: number): Promise<void> {
  return sequencing(() => commands.cutSequence(startUs, endUs));
}

// Any other edit of the project (a cut accepted in a panel, Ctrl+Z, a
// suggestion of the engine) moves the revision: a sequence that shows an
// older one is read again. Only when the revision of the edits changes, so
// the answer of the sequence never starts another read.
useAppStore.subscribe((state, previous) => {
  const edits = state.edits;
  const sequence = state.sequence;
  if (edits === null || edits.revision === previous.edits?.revision) return;
  // Without clips too: the redo of "Montar sequência" brings them back.
  if (sequence !== null && sequence.revision !== edits.revision) {
    void loadSequence();
  }
});

/** Bumped by each read of the preview: an answer overtaken by a newer read is dropped. */
let previewRead = 0;

/**
 * The videos whose treated voice was asked for by the preview of the
 * sequence and is not ready yet: asked once each (ADR 0027, note of
 * item 6), since asking again would start the work over.
 */
const voicesAsked = new Set<number>();

/**
 * What the preview of the sequence plays for each clip, with the preset of
 * the export dialog (ADR 0027, item 1).
 */
export function loadSequencePreview(): Promise<void> {
  previewRead += 1;
  const read = previewRead;
  return guarded(async () => {
    const view = await commands.sequencePreview(framePreset());
    if (read !== previewRead) return;
    useAppStore.getState().setSequencePreview(view);
    // A video with a voice chain and no treated voice yet: its clips play
    // the sound of the proxy until it is rendered.
    for (const clip of view.clips) {
      if (!clip.voicePending || voicesAsked.has(clip.assetId)) continue;
      voicesAsked.add(clip.assetId);
      await commands.renderVoicePreview(clip.assetId);
    }
  });
}

// The preview of the sequence follows every edit: of the sequence, and of
// any of its videos (the revision of the edits moves with each one).
useAppStore.subscribe((state, previous) => {
  // The ids of the videos are those of one project.
  if (state.project !== previous.project) voicesAsked.clear();
  const clips = state.sequence?.clips.length ?? 0;
  const moved =
    state.sequence !== previous.sequence ||
    (state.edits !== null && state.edits.revision !== previous.edits?.revision);
  if (!moved) return;
  if (clips === 0) {
    previewRead += 1;
    if (state.sequencePreview !== null) state.setSequencePreview(null);
    return;
  }
  void loadSequencePreview();
});

// The preset changes the frame of each clip and the size of the sequence.
useUiStore.subscribe((state, previous) => {
  if (state.exportOptions.preset === previous.exportOptions.preset) return;
  if ((useAppStore.getState().sequence?.clips.length ?? 0) > 0) void loadSequencePreview();
});

export function loadTranscript(assetId: number): Promise<void> {
  return guarded(async () => {
    useAppStore.getState().setTranscript(await commands.transcriptView(assetId));
  });
}

/** Starts transcribing an asset with the chosen model. */
export function transcribeAsset(assetId: number): Promise<void> {
  return guarded(async () => {
    await commands.transcribeAsset(assetId);
  });
}

export function deleteWords(assetId: number, wordIds: number[]): Promise<void> {
  return editing(() => commands.deleteWords(assetId, wordIds));
}

export function restoreWords(assetId: number, wordIds: number[]): Promise<void> {
  return editing(() => commands.restoreWords(assetId, wordIds));
}

/** Corrects the text of a word; the same text confirms it. */
export function correctWord(assetId: number, wordId: number, text: string): Promise<void> {
  return editing(() => commands.correctWord(assetId, wordId, text));
}

/** Replaces a word everywhere in the text. Resolves to how many changed, or null on failure. */
export async function replaceText(
  assetId: number,
  find: string,
  replacement: string,
): Promise<number | null> {
  try {
    const outcome = await writing(() => commands.replaceText(assetId, find, replacement));
    useAppStore.getState().setEdits(outcome.edits);
    return outcome.replaced;
  } catch (error) {
    reportError(error);
    return null;
  }
}

/** The glossary of the open project, or null when it cannot be read. */
export async function loadGlossary(): Promise<string[] | null> {
  try {
    return await commands.projectGlossary();
  } catch (error) {
    reportError(error);
    return null;
  }
}

/** Stores the glossary of the open project. Resolves to whether it was stored. */
export async function saveGlossary(terms: string[]): Promise<boolean> {
  try {
    await writing(() => commands.setProjectGlossary(terms));
    return true;
  } catch (error) {
    reportError(error);
    return false;
  }
}

/** The transcription models. Rejects when they cannot be read. */
export function fetchModels(): Promise<ModelsView> {
  return commands.modelsView();
}

export function selectModel(id: string): Promise<void> {
  return guarded(async () => {
    await commands.selectModel(id);
  });
}

export function downloadModel(id: string): Promise<void> {
  return guarded(async () => {
    await commands.downloadModel(id);
  });
}

export function removeModel(id: string): Promise<void> {
  return guarded(async () => {
    await commands.removeModel(id);
  });
}

/** Asks for a model file and copies it into the models folder, checking it. */
export function pickModelToImport(): Promise<void> {
  return guarded(async () => {
    const path = await open({
      multiple: false,
      filters: [{ name: i18n.t("dialogs.model"), extensions: ["bin"] }],
    });
    if (path !== null) await commands.importModel(path);
  });
}

/** The waveform of a stretch, for `pixels` of width. Rejects when it cannot be read. */
export function fetchWaveform(
  assetId: number,
  startMs: number,
  endMs: number,
  pixels: number,
): Promise<WaveformWindow> {
  return commands.waveformWindow(
    assetId,
    Math.max(0, Math.floor(startMs)),
    Math.ceil(endMs),
    Math.round(pixels),
  );
}

/** Runs a command that answers with the subtitles of an asset and shows them. */
function captioning(assetId: number, call: () => Promise<CaptionsView>): Promise<void> {
  return guarded(async () => {
    useAppStore.getState().setCaptions(await writing(call));
    // The edit entered the history: undo and redo change.
    useAppStore.getState().setEdits(await commands.editView(assetId));
  });
}

export function loadCaptions(assetId: number): Promise<void> {
  return guarded(async () => {
    useAppStore.getState().setCaptions(await commands.captionsView(assetId));
  });
}

/** Turns the subtitles on with `template` (JSON), or changes the template. */
export function setCaptionTemplate(assetId: number, template: string): Promise<void> {
  return captioning(assetId, () => commands.setCaptionTemplate(assetId, template));
}

export function disableCaptions(assetId: number): Promise<void> {
  return captioning(assetId, () => commands.disableCaptions(assetId));
}

/** Pins the given blocks as the user arranged them: one undoable step. */
export function editCaptionBlocks(assetId: number, blocks: BlockEditView[]): Promise<void> {
  return captioning(assetId, () => commands.editCaptionBlocks(assetId, blocks));
}

export function unpinCaptionBlock(assetId: number, operationId: number): Promise<void> {
  return captioning(assetId, () => commands.unpinCaptionBlock(assetId, operationId));
}

/** The templates that ship with the app, as JSON. Rejects when they cannot be read. */
export function fetchCaptionTemplates(): Promise<string[]> {
  return commands.captionTemplates();
}

export function loadFonts(): Promise<void> {
  return guarded(async () => {
    useAppStore.getState().setFonts(await commands.captionFonts());
  });
}

/** Asks for a TTF or OTF file and imports it. Resolves to the font, or null. */
export async function importFont(): Promise<FontView | null> {
  try {
    const path = await open({
      multiple: false,
      filters: [{ name: i18n.t("dialogs.font"), extensions: ["ttf", "otf"] }],
    });
    if (path === null) return null;
    const font = await commands.importCaptionFont(path);
    useAppStore.getState().setFonts(await commands.captionFonts());
    return font;
  } catch (error) {
    reportError(error);
    return null;
  }
}

function audioChanging(assetId: number, call: () => Promise<AudioView>): Promise<void> {
  return guarded(async () => {
    const audio = await writing(call);
    useAppStore.getState().setAudio(audio);
    // The change entered the history: undo and redo change.
    useAppStore.getState().setEdits(await commands.editView(assetId));
    // The treated voice of the new chain, unless it is in the cache. The
    // preview of the sequence, read again after this change, does not ask
    // for it a second time.
    if (audio.chain !== null && audio.preview === null) {
      voicesAsked.add(assetId);
      await commands.renderVoicePreview(assetId);
    }
  });
}

export function loadAudio(assetId: number): Promise<void> {
  return guarded(async () => {
    useAppStore.getState().setAudio(await commands.audioView(assetId));
  });
}

/** Turns the voice chain on with `chain`, or changes it: one undoable step. */
export function setAudioChain(assetId: number, chain: AudioChainInput): Promise<void> {
  return audioChanging(assetId, () => commands.setAudioChain(assetId, chain));
}

export function disableAudioChain(assetId: number): Promise<void> {
  return audioChanging(assetId, () => commands.disableAudioChain(assetId));
}

/** Sound files offered to line up with the video; a video's sound works too. */
const EXTERNAL_EXTENSIONS = [
  "wav",
  "mp3",
  "flac",
  "m4a",
  "aac",
  "ogg",
  "opus",
  ...MEDIA_EXTENSIONS,
];

/**
 * Asks for the sound recorded apart and starts lining it up with `assetId`.
 * Returns the name of the file, which names the task, or `null`.
 */
export async function syncExternalAudio(assetId: number): Promise<string | null> {
  try {
    const path = await open({
      filters: [{ name: i18n.t("dialogs.externalAudio"), extensions: EXTERNAL_EXTENSIONS }],
      multiple: false,
    });
    if (path === null) return null;
    await commands.syncExternalAudio(assetId, path);
    return path.split(/[\\/]/).pop() ?? path;
  } catch (error) {
    reportError(error);
    return null;
  }
}

/** The camera's sound back in place of the one recorded apart: one undoable step. */
export function removeExternalAudio(assetId: number): Promise<void> {
  return audioChanging(assetId, () => commands.removeExternalAudio(assetId));
}

/** Renders the treated voice again, after a failed or cancelled attempt. */
export function renderVoicePreview(assetId: number): Promise<void> {
  return guarded(async () => {
    await commands.renderVoicePreview(assetId);
  });
}

/** The saved recipes; `null` when they could not be read (already reported). */
export async function loadRecipes(): Promise<RecipesView | null> {
  try {
    return await commands.recipes();
  } catch (error) {
    reportError(error);
    return null;
  }
}

/** Saves a recipe and returns the new list, or `null` when it failed (reported). */
export async function saveRecipe(
  recipe: RecipeInput,
  replace: boolean,
): Promise<RecipesView | null> {
  try {
    return await commands.saveRecipe(recipe, replace);
  } catch (error) {
    reportError(error);
    return null;
  }
}

export async function deleteRecipe(name: string): Promise<RecipesView | null> {
  try {
    return await commands.deleteRecipe(name);
  } catch (error) {
    reportError(error);
    return null;
  }
}

/** Media files or a folder for a batch; `null` when the user gave up. */
export async function pickBatchInputs(folder: boolean): Promise<string[] | null> {
  try {
    if (folder) {
      const picked = await open({ directory: true, multiple: false });
      return picked === null ? null : [picked];
    }
    return await open({
      multiple: true,
      filters: [{ name: i18n.t("dialogs.video"), extensions: MEDIA_EXTENSIONS }],
    });
  } catch (error) {
    reportError(error);
    return null;
  }
}

export async function pickFolder(): Promise<string | null> {
  try {
    return await open({ directory: true, multiple: false });
  } catch (error) {
    reportError(error);
    return null;
  }
}

export async function defaultBatchFolder(firstInput: string): Promise<string> {
  return commands.defaultBatchFolder(firstInput);
}

/** Starts a batch; returns its task id, or `null` when it could not start (reported). */
export async function startBatch(
  inputs: string[],
  recipe: string,
  outputFolder: string,
): Promise<number | null> {
  try {
    return await commands.startBatch(inputs, recipe, outputFolder);
  } catch (error) {
    reportError(error);
    return null;
  }
}

/** The settings screen; `null` when it could not be read (reported). */
export async function fetchPreferences(): Promise<PreferencesView | null> {
  try {
    return await commands.preferencesView();
  } catch (error) {
    reportError(error);
    return null;
  }
}

/** Runs a change of the settings; the new view, or `null` when refused (reported). */
async function changePreferences(
  change: () => Promise<PreferencesView>,
): Promise<PreferencesView | null> {
  try {
    return await change();
  } catch (error) {
    reportError(error);
    return null;
  }
}

export function setCacheLimit(gb: number): Promise<PreferencesView | null> {
  return changePreferences(() => commands.setCacheLimit(gb));
}

export function clearCache(): Promise<PreferencesView | null> {
  return changePreferences(() => commands.clearCache());
}

export function setFfmpegFolder(folder: string | null): Promise<PreferencesView | null> {
  return changePreferences(() => commands.setFfmpegFolder(folder));
}

export function setPreferredEncoder(name: string | null): Promise<PreferencesView | null> {
  return changePreferences(() => commands.setPreferredEncoder(name));
}

export function openAppFolder(kind: FolderKind): Promise<void> {
  return guarded(async () => {
    await commands.openAppFolder(kind);
  });
}

export type { UpdateView };

/** Whether this build updates itself; `null` when it could not be asked (reported). */
export async function fetchUpdater(): Promise<UpdaterView | null> {
  try {
    return await commands.updaterView();
  } catch (error) {
    reportError(error);
    return null;
  }
}

/** The newer version, `null` when this is the newest, `undefined` on failure (reported). */
export async function checkForUpdate(): Promise<UpdateView | null | undefined> {
  try {
    return await commands.checkForUpdate();
  } catch (error) {
    reportError(error);
    return undefined;
  }
}

/** Downloads and installs the newer version as a task; the app closes at the end. */
export function installUpdate(): Promise<void> {
  return guarded(async () => {
    await commands.installUpdate();
  });
}

function effectsChanging(assetId: number, call: () => Promise<EffectsView>): Promise<void> {
  return guarded(async () => {
    useAppStore.getState().setEffects(await writing(call));
    // The change entered the history: undo and redo change.
    useAppStore.getState().setEdits(await commands.editView(assetId));
  });
}

export function loadEffects(assetId: number): Promise<void> {
  return guarded(async () => {
    useAppStore.getState().setEffects(await commands.effectsView(assetId));
  });
}

/** The sounds of the library; `null` when they could not be read (reported). */
export async function fetchSoundLibrary(): Promise<SoundView[] | null> {
  try {
    return await commands.effectsLibrary();
  } catch (error) {
    reportError(error);
    return null;
  }
}

/** Asks for a sound file. Resolves to its path, or null when none was chosen. */
export async function pickSoundFile(): Promise<string | null> {
  try {
    const path = await open({
      multiple: false,
      filters: [
        {
          name: i18n.t("dialogs.sound"),
          extensions: ["wav", "mp3", "flac", "ogg", "m4a", "aac", "aif", "aiff", "opus"],
        },
      ],
    });
    return path;
  } catch (error) {
    reportError(error);
    return null;
  }
}

/** Imports the sound at `path` as an effect; resolves to it, or null (reported). */
export async function importSound(
  path: string,
  name: string,
  category: string,
  license: string,
): Promise<SoundView | null> {
  try {
    return await writing(() => commands.importEffect(path, name, category, license));
  } catch (error) {
    reportError(error);
    return null;
  }
}

/** Runs the engine with `mode` and `intensity`: one undoable step. */
export function suggestEffects(assetId: number, mode: string, intensity: string): Promise<void> {
  return effectsChanging(assetId, () => commands.suggestEffects(assetId, mode, intensity));
}

/** Places `sound` on a word, or at `atMs` of the source. */
export function addEffect(
  assetId: number,
  place: { wordId: number } | { atMs: number },
  sound: string,
): Promise<void> {
  const wordId = "wordId" in place ? place.wordId : null;
  const atMs = "atMs" in place ? Math.max(0, Math.round(place.atMs)) : null;
  return effectsChanging(assetId, () => commands.addEffect(assetId, wordId, atMs, sound));
}

export function setEffectState(
  assetId: number,
  effectId: number,
  state: "accepted" | "rejected" | "suggested",
): Promise<void> {
  return effectsChanging(assetId, () => commands.setEffectState(assetId, effectId, state));
}

export function setEffectEnabled(
  assetId: number,
  effectId: number,
  enabled: boolean,
): Promise<void> {
  return effectsChanging(assetId, () => commands.setEffectEnabled(assetId, effectId, enabled));
}

export function replaceEffectSound(
  assetId: number,
  effectId: number,
  sound: string,
): Promise<void> {
  return effectsChanging(assetId, () => commands.replaceEffectSound(assetId, effectId, sound));
}

export function setEffectVolume(
  assetId: number,
  effectId: number,
  volumeDb: number,
): Promise<void> {
  return effectsChanging(assetId, () => commands.setEffectVolume(assetId, effectId, volumeDb));
}

export function deleteEffect(assetId: number, effectId: number): Promise<void> {
  return effectsChanging(assetId, () => commands.deleteEffect(assetId, effectId));
}

/** Marks a word as a highlight or an impact, or clears its mark (`null`). */
export function markWord(
  assetId: number,
  wordId: number,
  level: "highlight" | "impact" | null,
): Promise<void> {
  return effectsChanging(assetId, () => commands.markWord(assetId, wordId, level));
}

function tracksChanging(assetId: number, call: () => Promise<TracksView>): Promise<void> {
  return guarded(async () => {
    // The panel says when a file just added is in a OneDrive folder.
    useAppStore.getState().setTracks(tracksFrom(await writing(call)));
    // The change entered the history: undo and redo change.
    useAppStore.getState().setEdits(await commands.editView(assetId));
  });
}

/**
 * Runs a command that changes the music of the sequence; its tracks
 * afterwards, or null when refused (reported).
 */
async function sequenceTracking(
  call: () => Promise<SequenceTracksView>,
): Promise<SequenceTracks | null> {
  try {
    const tracks = sequenceTracksFrom(await writing(call));
    tracksRead += 1;
    useAppStore.getState().setSequenceTracks(tracks);
    // The change entered the history: undo and redo change.
    useAppStore.getState().setSequence(await commands.sequenceView());
    return tracks;
  } catch (error) {
    reportError(error);
    return null;
  }
}

// Reads of the music of the sequence: an answer older than the last read
// or change is dropped.
let tracksRead = 0;

/**
 * The music of the sequence and its ducking, into the store too; null when
 * it cannot be read (reported).
 */
export async function loadSequenceTracks(): Promise<SequenceTracks | null> {
  tracksRead += 1;
  const read = tracksRead;
  try {
    const tracks = sequenceTracksFrom(await commands.sequenceTracksView());
    if (read === tracksRead) useAppStore.getState().setSequenceTracks(tracks);
    return tracks;
  } catch (error) {
    reportError(error);
    return null;
  }
}

// The music of the sequence follows the sequence, undo and redo included,
// and its regions follow the preview, which follows every edit of the
// videos too (ADR 0029, item 2).
useAppStore.subscribe((state, previous) => {
  // Opening another project empties it (the store does); without clips
  // there is no sequence on screen to read it for.
  if (state.sequence === null || state.sequence.clips.length === 0) return;
  const moved =
    state.sequence.revision !== previous.sequence?.revision ||
    (state.sequencePreview !== null && state.sequencePreview !== previous.sequencePreview);
  if (moved) void loadSequenceTracks();
});

/** Puts the whole of a sound file on the music of the sequence at `atMs` of it. */
export function addSequenceMusic(path: string, atMs: number): Promise<SequenceTracks | null> {
  return sequenceTracking(() => commands.addSequenceMusic(path, Math.max(0, Math.round(atMs))));
}

/**
 * Puts sound files on the music of the sequence one after the other, the
 * first at `atMs`; one refused stops the rest (reported).
 */
export async function addSequenceMusicFiles(paths: string[], atMs: number): Promise<void> {
  let at = atMs;
  for (const path of paths) {
    const before = new Set(
      (useAppStore.getState().sequenceTracks?.music ?? []).map((clip) => clip.id),
    );
    const tracks = await addSequenceMusic(path, at);
    if (tracks === null) return;
    const added = tracks.music.find((clip) => !before.has(clip.id));
    if (added !== undefined) at = added.endMs;
  }
}

/** Moves or trims a piece of the music of the sequence (ADR 0029, item 3). */
export function setSequenceMusicSpan(
  musicId: number,
  span: { startMs: number; endMs: number; trimMs: number },
): Promise<SequenceTracks | null> {
  return sequenceTracking(() =>
    commands.setSequenceMusicSpan(
      musicId,
      Math.max(0, Math.round(span.startMs)),
      Math.round(span.endMs),
      Math.max(0, Math.round(span.trimMs)),
    ),
  );
}

/**
 * Adjusts one region of the ducking of the music of the sequence: its own
 * depth, off, or back to the setting (ADR 0029, item 10).
 */
export function adjustSequenceDuckRegion(
  assetId: number,
  sourceAtUs: number,
  choice: "depth" | "off" | "default",
  depthDb: number | null = null,
): Promise<SequenceTracks | null> {
  return sequenceTracking(() =>
    commands.adjustSequenceDuckRegion(assetId, sourceAtUs, choice, depthDb),
  );
}

/** Moves a piece of the music of the sequence so it starts at `startMs`. */
export function moveSequenceMusic(
  clip: MusicClip,
  startMs: number,
): Promise<SequenceTracks | null> {
  const start = Math.max(0, Math.round(startMs));
  return sequenceTracking(() =>
    commands.setSequenceMusicSpan(clip.id, start, start + clip.endMs - clip.startMs, clip.trimMs),
  );
}

export function setSequenceMusicVolume(
  musicId: number,
  volumeDb: number,
): Promise<SequenceTracks | null> {
  return sequenceTracking(() => commands.setSequenceMusicVolume(musicId, volumeDb));
}

export function setSequenceMusicFades(
  musicId: number,
  fadeInMs: number,
  fadeOutMs: number,
): Promise<SequenceTracks | null> {
  return sequenceTracking(() => commands.setSequenceMusicFades(musicId, fadeInMs, fadeOutMs));
}

export function setSequenceMusicDucked(
  musicId: number,
  ducked: boolean,
): Promise<SequenceTracks | null> {
  return sequenceTracking(() => commands.setSequenceMusicDucked(musicId, ducked));
}

export function deleteSequenceMusic(musicId: number): Promise<SequenceTracks | null> {
  return sequenceTracking(() => commands.deleteSequenceMusic(musicId));
}

export function setSequenceDucking(ducking: Tracks["ducking"]): Promise<SequenceTracks | null> {
  return sequenceTracking(() =>
    commands.setSequenceDucking(
      ducking.enabled,
      ducking.depthDb,
      ducking.attackMs,
      ducking.releaseMs,
    ),
  );
}

/** Lays a picture over the sequence from `atMs` (ADR 0031, item 7). */
export function addSequenceImage(path: string, atMs: number): Promise<SequenceTracks | null> {
  return sequenceTracking(() => commands.addSequenceImage(path, Math.max(0, Math.round(atMs))));
}

/** Lays a text over the sequence from `atMs` (ADR 0031, item 7). */
export function addSequenceText(content: string, atMs: number): Promise<SequenceTracks | null> {
  return sequenceTracking(() => commands.addSequenceText(content, Math.max(0, Math.round(atMs))));
}

/** Moves or trims an overlay of the sequence (ADR 0031, item 16). */
export function setSequenceOverlaySpan(
  overlayId: number,
  span: { startMs: number; endMs: number },
): Promise<SequenceTracks | null> {
  return sequenceTracking(() =>
    commands.setSequenceOverlaySpan(
      overlayId,
      Math.max(0, Math.round(span.startMs)),
      Math.round(span.endMs),
    ),
  );
}

/** Places an overlay of the sequence on its frame and on a layer. */
export function setSequenceOverlayPlacement(
  overlay: SequenceOverlayClip,
  placement: Partial<Pick<SequenceOverlayClip, "x" | "y" | "width" | "opacity" | "layer">>,
): Promise<SequenceTracks | null> {
  const next = { ...overlay, ...placement };
  return sequenceTracking(() =>
    commands.setSequenceOverlayPlacement(
      overlay.id,
      next.x,
      next.y,
      next.width,
      next.opacity,
      next.layer,
    ),
  );
}

export function setSequenceOverlayFades(
  overlayId: number,
  fadeInMs: number,
  fadeOutMs: number,
): Promise<SequenceTracks | null> {
  return sequenceTracking(() =>
    commands.setSequenceOverlayFades(
      overlayId,
      Math.max(0, Math.round(fadeInMs)),
      Math.max(0, Math.round(fadeOutMs)),
    ),
  );
}

/** Changes the text of an overlay of the sequence, its template and its size. */
export function setSequenceOverlayText(
  overlayId: number,
  text: { content: string; template: string; size: number },
): Promise<SequenceTracks | null> {
  return sequenceTracking(() =>
    commands.setSequenceOverlayText(overlayId, text.content, text.template, text.size),
  );
}

export function deleteSequenceOverlay(overlayId: number): Promise<SequenceTracks | null> {
  return sequenceTracking(() => commands.deleteSequenceOverlay(overlayId));
}

/** Asks for a picture to lay over the sequence (ADR 0031, item 3). */
export async function pickSequencePicture(): Promise<string | null> {
  try {
    return await open({
      multiple: false,
      filters: [
        {
          name: i18n.t("dialogs.picture"),
          extensions: ["png", "jpg", "jpeg", "webp", "bmp", "tif", "tiff"],
        },
      ],
    });
  } catch (error) {
    reportError(error);
    return null;
  }
}

/** The music, ducking and overlays of `assetId`. */
export function loadTracks(assetId: number): Promise<void> {
  return guarded(async () => {
    useAppStore.getState().setTracks(tracksFrom(await commands.tracksView(assetId)));
  });
}

/** Asks for a music file. Resolves to its path, or null when none was chosen. */
export async function pickMusicFile(): Promise<string | null> {
  try {
    return await open({
      multiple: false,
      filters: [
        {
          name: i18n.t("dialogs.music"),
          extensions: [...MUSIC_EXTENSIONS],
        },
      ],
    });
  } catch (error) {
    reportError(error);
    return null;
  }
}

/** Asks for a video or a picture to lay over the video. */
export async function pickOverlayFile(): Promise<string | null> {
  try {
    return await open({
      multiple: false,
      filters: [
        {
          name: i18n.t("dialogs.overlay"),
          extensions: [...MEDIA_EXTENSIONS, "png", "jpg", "jpeg", "webp", "bmp", "tif", "tiff"],
        },
      ],
    });
  } catch (error) {
    reportError(error);
    return null;
  }
}

export function addMusic(assetId: number, path: string, atMs: number): Promise<void> {
  return tracksChanging(assetId, () =>
    commands.addMusic(assetId, path, Math.max(0, Math.round(atMs))),
  );
}

export function setMusicSpan(
  assetId: number,
  musicId: number,
  span: { startMs: number; endMs: number; trimMs: number },
): Promise<void> {
  return tracksChanging(assetId, () =>
    commands.setMusicSpan(assetId, musicId, span.startMs, span.endMs, span.trimMs),
  );
}

export function setMusicVolume(assetId: number, musicId: number, volumeDb: number): Promise<void> {
  return tracksChanging(assetId, () => commands.setMusicVolume(assetId, musicId, volumeDb));
}

export function setMusicFades(
  assetId: number,
  musicId: number,
  fadeInMs: number,
  fadeOutMs: number,
): Promise<void> {
  return tracksChanging(assetId, () =>
    commands.setMusicFades(assetId, musicId, fadeInMs, fadeOutMs),
  );
}

export function setMusicDucked(assetId: number, musicId: number, ducked: boolean): Promise<void> {
  return tracksChanging(assetId, () => commands.setMusicDucked(assetId, musicId, ducked));
}

export function deleteMusic(assetId: number, musicId: number): Promise<void> {
  return tracksChanging(assetId, () => commands.deleteMusic(assetId, musicId));
}

export function setDucking(
  assetId: number,
  ducking: { enabled: boolean; depthDb: number; attackMs: number; releaseMs: number },
): Promise<void> {
  return tracksChanging(assetId, () =>
    commands.setDucking(
      assetId,
      ducking.enabled,
      ducking.depthDb,
      ducking.attackMs,
      ducking.releaseMs,
    ),
  );
}

/** Adjusts one ducking region: its own depth, off, or back to the general setting. */
export function adjustDuckRegion(
  assetId: number,
  sourceAtUs: number,
  choice: "depth" | "off" | "default",
  depthDb: number | null = null,
): Promise<void> {
  return tracksChanging(assetId, () =>
    commands.adjustDuckRegion(assetId, sourceAtUs, choice, depthDb),
  );
}

export function addOverlay(assetId: number, path: string, atMs: number): Promise<void> {
  return tracksChanging(assetId, () =>
    commands.addOverlay(assetId, path, Math.max(0, Math.round(atMs))),
  );
}

export function setOverlaySpan(
  assetId: number,
  overlayId: number,
  span: { startMs: number; endMs: number; trimMs: number },
): Promise<void> {
  return tracksChanging(assetId, () =>
    commands.setOverlaySpan(assetId, overlayId, span.startMs, span.endMs, span.trimMs),
  );
}

export function setOverlayPlacement(
  assetId: number,
  overlayId: number,
  placement: { x: number; y: number; width: number; opacity: number; layer: number },
): Promise<void> {
  return tracksChanging(assetId, () =>
    commands.setOverlayPlacement(
      assetId,
      overlayId,
      placement.x,
      placement.y,
      placement.width,
      placement.opacity,
      placement.layer,
    ),
  );
}

export function deleteOverlay(assetId: number, overlayId: number): Promise<void> {
  return tracksChanging(assetId, () => commands.deleteOverlay(assetId, overlayId));
}

/** Moves an effect from its anchor and trims its sound (the timeline). */
export function setEffectTiming(
  assetId: number,
  effectId: number,
  offsetMs: number,
  trimStartMs: number,
  lengthMs: number | null,
): Promise<void> {
  return effectsChanging(assetId, () =>
    commands.setEffectTiming(
      assetId,
      effectId,
      Math.round(offsetMs),
      Math.max(0, Math.round(trimStartMs)),
      lengthMs === null ? null : Math.max(1, Math.round(lengthMs)),
    ),
  );
}

export type { Tracks };

/**
 * The export preset the picture is shown for: the one the export dialog
 * keeps, since the Vertical preset changes the frame (ADR 0020, item 10).
 */
function framePreset(): string {
  return useUiStore.getState().exportOptions.preset;
}

function frameChanging(
  assetId: number,
  call: (preset: string) => Promise<FrameView_Serialize>,
): Promise<void> {
  return guarded(async () => {
    const preset = framePreset();
    useAppStore.getState().setFrame(frameFrom(assetId, preset, await writing(() => call(preset))));
    // The change entered the history: undo and redo change.
    useAppStore.getState().setEdits(await commands.editView(assetId));
  });
}

/** Format, fixed framings, zooms and colour of `assetId`. */
export function loadFrame(assetId: number): Promise<void> {
  return guarded(async () => {
    const preset = framePreset();
    const view = await commands.frameView(assetId, preset);
    useAppStore.getState().setFrame(frameFrom(assetId, preset, view));
  });
}

/**
 * The warnings of the resolution available if `assetId` were exported with
 * `preset`, for the summary of the export. Null when the view cannot be
 * read; the error is reported.
 */
export async function exportUpscale(
  assetId: number,
  preset: string,
): Promise<{ format: number | null; zooms: number[] } | null> {
  try {
    const frame = frameFrom(assetId, preset, await commands.frameView(assetId, preset));
    return {
      format: frame.formatUpscale,
      zooms: frame.zooms.flatMap((zoom) =>
        zoom.upscale === null || zoom.cut ? [] : [zoom.upscale],
      ),
    };
  } catch (error) {
    reportError(error);
    return null;
  }
}

/** Sets the format ("9:16", "1:1", "4:5"), or keeps the source's with null. */
export function setFrameFormat(assetId: number, aspect: string | null): Promise<void> {
  return frameChanging(assetId, (preset) =>
    commands.setFrameFormat(assetId, preset, aspect === null ? null : { aspect, mode: "center" }),
  );
}

/** Keeps the window on `x`, `y` (fractions of the frame) over a stretch of the source. */
export function addFrameHold(
  assetId: number,
  startMs: number,
  endMs: number,
  x: number,
  y: number,
): Promise<void> {
  return frameChanging(assetId, (preset) =>
    commands.addFrameHold(assetId, preset, Math.round(startMs), Math.round(endMs), x, y),
  );
}

export function setFrameHold(
  assetId: number,
  holdId: number,
  startMs: number,
  endMs: number,
  x: number,
  y: number,
): Promise<void> {
  return frameChanging(assetId, (preset) =>
    commands.setFrameHold(assetId, preset, holdId, Math.round(startMs), Math.round(endMs), x, y),
  );
}

export function deleteFrameHold(assetId: number, holdId: number): Promise<void> {
  return frameChanging(assetId, (preset) => commands.deleteFrameHold(assetId, preset, holdId));
}

export interface ZoomChoice {
  scale: number;
  style: "smooth" | "punch";
  point: [number, number] | null;
}

export function addWordZoom(assetId: number, wordId: number, zoom: ZoomChoice): Promise<void> {
  return frameChanging(assetId, (preset) => commands.addWordZoom(assetId, preset, wordId, zoom));
}

export function setWordZoom(assetId: number, zoomId: number, zoom: ZoomChoice): Promise<void> {
  return frameChanging(assetId, (preset) => commands.setWordZoom(assetId, preset, zoomId, zoom));
}

export function deleteWordZoom(assetId: number, zoomId: number): Promise<void> {
  return frameChanging(assetId, (preset) => commands.deleteWordZoom(assetId, preset, zoomId));
}

/** "Zoom nas palavras marcadas": a zoom on each accepted emphasis mark. */
export function zoomMarkedWords(assetId: number): Promise<void> {
  return frameChanging(assetId, (preset) => commands.zoomMarkedWords(assetId, preset));
}

/** Sets the colour, or takes it away with null. */
export function setColour(assetId: number, colour: Colour | null): Promise<void> {
  return frameChanging(assetId, (preset) => commands.setColour(assetId, preset, colour));
}

/** Asks for a `.cube` file and imports it. Resolves to the LUT, or null. */
export async function importLutFile(): Promise<Lut | null> {
  try {
    const path = await open({
      multiple: false,
      filters: [{ name: i18n.t("dialogs.lut"), extensions: ["cube"] }],
    });
    if (path === null) return null;
    return await commands.importLut(path);
  } catch (error) {
    reportError(error);
    return null;
  }
}

export type BrandKit = BrandKitView_Serialize;

/** Runs a brand kit command; `null` when it failed (already reported). */
async function brandCall<T>(call: () => Promise<T>): Promise<T | null> {
  try {
    return await call();
  } catch (error) {
    reportError(error);
    return null;
  }
}

export function loadBrandKits(): Promise<BrandKit[] | null> {
  return brandCall(() => commands.brandKits());
}

export function createBrandKit(name: string): Promise<BrandKit | null> {
  return brandCall(() => commands.createBrandKit(name));
}

export function saveBrandKit(kit: BrandKit): Promise<BrandKit | null> {
  return brandCall(() => commands.saveBrandKit(kit));
}

export async function deleteBrandKit(id: string): Promise<boolean> {
  return (await brandCall(() => commands.deleteBrandKit(id))) !== null;
}

/** Asks for a logo, opener or closer and copies it into the kit `id`. */
export async function importBrandFile(id: string, what: BrandFileView): Promise<BrandKit | null> {
  return brandCall(async () => {
    const path = await open({
      filters:
        what === "logo"
          ? [{ name: i18n.t("dialogs.logo"), extensions: ["png", "jpg", "jpeg", "webp"] }]
          : [{ name: i18n.t("dialogs.video"), extensions: MEDIA_EXTENSIONS }],
      multiple: false,
    });
    if (path === null) return null;
    return commands.importBrandFile(id, what, path);
  });
}

export function removeBrandFile(id: string, what: BrandFileView): Promise<BrandKit | null> {
  return brandCall(() => commands.removeBrandFile(id, what));
}

/** The kit applied to `assetId`: `undefined` when it could not be read. */
export async function loadAssetBrand(assetId: number): Promise<AssetBrandView | null | undefined> {
  try {
    return await commands.assetBrand(assetId);
  } catch (error) {
    reportError(error);
    return undefined;
  }
}

/** Applies or takes off a kit: the edits and their history are read again. */
async function brandChanging(
  assetId: number,
  call: () => Promise<AssetBrandView | null>,
): Promise<AssetBrandView | null | undefined> {
  try {
    const brand = await writing(call);
    useAppStore.getState().setEdits(await commands.editView(assetId));
    return brand;
  } catch (error) {
    reportError(error);
    return undefined;
  }
}

export function applyBrandKit(
  assetId: number,
  id: string,
): Promise<AssetBrandView | null | undefined> {
  return brandChanging(assetId, () => commands.applyBrandKit(assetId, id));
}

export function removeBrandKit(assetId: number): Promise<AssetBrandView | null | undefined> {
  return brandChanging(assetId, () => commands.removeBrandKit(assetId));
}

/** Undoes the last edit of the project while the sequence is shown. */
export function undoSequence(): Promise<void> {
  return sequencing(() => commands.undoSequence());
}

/** Redoes the last edit undone while the sequence is shown. */
export function redoSequence(): Promise<void> {
  return sequencing(() => commands.redoSequence());
}
