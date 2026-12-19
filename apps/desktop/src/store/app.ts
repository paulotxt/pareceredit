import { create } from "zustand";

import type { Frame } from "@/features/frame/types";
import type { SequenceTracks, Tracks } from "@/features/tracks/types";
import type {
  AssetView,
  AudioView,
  BatchFileView,
  CaptionsView,
  EditView,
  EffectsView,
  SequencePreviewView,
  SequenceView,
  ErrorCode,
  FontView,
  ImportOutcome,
  ProjectView,
  RecentProject,
  TaskView,
  TranscriptView,
} from "@/lib/types";

/** Failures that start in the interface, not in a command. */
export type InterfaceErrorCode =
  | "unexpected"
  | "captionEngine"
  /** The text of an overlay of the sequence could not be drawn in the preview. */
  | "sequenceText"
  | "playback"
  /** A panel asked for an instant of a video that has no clip in the sequence. */
  | "notInSequence";

/** A message for the user. `key` and `params` go through i18n when shown. */
export type Notice =
  | { id: number; kind: "error"; code: ErrorCode | InterfaceErrorCode; detail: string }
  | { id: number; kind: "import"; outcome: ImportOutcome }
  /** A file written at once, without a task: where it went. */
  | { id: number; kind: "written"; path: string };

type NewNotice = Notice extends infer N ? (N extends Notice ? Omit<N, "id"> : never) : never;

interface AppState {
  /** `undefined` until the backend has answered; `null` when no project is open. */
  project: Omit<ProjectView, "assets"> | null | undefined;
  assets: AssetView[];
  selectedAssetId: number | null;
  /** Queued, running and recently finished tasks, by id. */
  tasks: Record<number, TaskView>;
  recents: RecentProject[];
  notices: Notice[];
  importing: boolean;
  /** Commands that write to the project and have not answered yet. */
  saving: number;
  /** Cuts and gains of the selected asset; `null` until they are loaded. */
  edits: EditView | null;
  /**
   * The sequence of several videos of the project, whatever video is
   * selected; `null` until it is loaded. No clips: the project has none.
   */
  sequence: SequenceView | null;
  /**
   * What the preview of the sequence plays for each clip (ADR 0027,
   * item 1); `null` until it is loaded.
   */
  sequencePreview: SequencePreviewView | null;
  /**
   * The music of the sequence and its ducking, read by its lane on the
   * timeline and by its section of the panel (ADR 0029, item 2); `null`
   * until it is loaded.
   */
  sequenceTracks: SequenceTracks | null;
  /**
   * The overlay of the sequence chosen on its lane or in the panel (ADR
   * 0031, item 16): the panel shows its form.
   */
  sequenceOverlaySelected: number | null;
  /** Words of the selected asset; `null` until they are loaded. */
  transcript: TranscriptView | null;
  /** The subtitles of the selection. */
  captions: CaptionsView | null;
  /** Fonts the user imported for the subtitles. */
  fonts: FontView[];
  /** The voice chain of the selection. */
  audio: AudioView | null;
  /** The sound effects and marked words of the selection. */
  effects: EffectsView | null;
  /** The music, ducking and overlays of the selection. */
  tracks: Tracks | null;
  /** Format, framings, zooms and colour of the selection. */
  frame: Frame | null;
  /** Files of the batches run since the app started, as they end. */
  batchFiles: BatchFileView[];

  setProject: (project: ProjectView | null) => void;
  setProjectName: (name: string) => void;
  upsertAsset: (asset: AssetView) => void;
  selectAsset: (id: number | null) => void;
  upsertTask: (task: TaskView) => void;
  setTasks: (tasks: TaskView[]) => void;
  dismissTask: (id: number) => void;
  setRecents: (recents: RecentProject[]) => void;
  setImporting: (importing: boolean) => void;
  saveStarted: () => void;
  saveEnded: () => void;
  setEdits: (edits: EditView | null) => void;
  setSequence: (sequence: SequenceView | null) => void;
  setSequencePreview: (preview: SequencePreviewView | null) => void;
  setSequenceTracks: (tracks: SequenceTracks | null) => void;
  selectSequenceOverlay: (id: number | null) => void;
  setTranscript: (transcript: TranscriptView | null) => void;
  setCaptions: (captions: CaptionsView | null) => void;
  setFonts: (fonts: FontView[]) => void;
  setAudio: (audio: AudioView | null) => void;
  setEffects: (effects: EffectsView | null) => void;
  setTracks: (tracks: Tracks | null) => void;
  setFrame: (frame: Frame | null) => void;
  addBatchFile: (file: BatchFileView) => void;
  notify: (notice: NewNotice) => void;
  dismissNotice: (id: number) => void;
}

let nextNoticeId = 1;

/** Data mirrored from the Rust side plus the selection. The Rust side owns the truth. */
export const useAppStore = create<AppState>((set) => ({
  project: undefined,
  assets: [],
  selectedAssetId: null,
  tasks: {},
  recents: [],
  notices: [],
  importing: false,
  saving: 0,
  edits: null,
  sequence: null,
  sequencePreview: null,
  sequenceTracks: null,
  sequenceOverlaySelected: null,
  transcript: null,
  captions: null,
  fonts: [],
  audio: null,
  effects: null,
  tracks: null,
  frame: null,
  batchFiles: [],

  setProject: (project) =>
    set(() => {
      if (project === null) {
        return {
          project: null,
          assets: [],
          selectedAssetId: null,
          tasks: {},
          edits: null,
          sequence: null,
          sequencePreview: null,
          sequenceTracks: null,
          sequenceOverlaySelected: null,
          transcript: null,
          captions: null,
          audio: null,
          effects: null,
          tracks: null,
          frame: null,
        };
      }
      const { assets, ...rest } = project;
      return {
        project: rest,
        assets,
        selectedAssetId: assets[0]?.id ?? null,
        tasks: {},
        edits: null,
        sequence: null,
        sequencePreview: null,
        sequenceTracks: null,
        sequenceOverlaySelected: null,
        transcript: null,
        captions: null,
        audio: null,
        effects: null,
        tracks: null,
        frame: null,
      };
    }),
  setProjectName: (name) =>
    set((state) => (state.project ? { project: { ...state.project, name } } : {})),
  upsertAsset: (asset) =>
    set((state) => {
      const known = state.assets.some((other) => other.id === asset.id);
      return {
        assets: known
          ? state.assets.map((other) => (other.id === asset.id ? asset : other))
          : [...state.assets, asset],
        // The first imported asset is shown right away.
        selectedAssetId: state.selectedAssetId ?? asset.id,
      };
    }),
  // The edits shown belong to the selection: they go when it changes.
  selectAsset: (id) =>
    set((state) =>
      state.selectedAssetId === id
        ? {}
        : {
            selectedAssetId: id,
            edits: null,
            transcript: null,
            captions: null,
            audio: null,
            effects: null,
            tracks: null,
            frame: null,
          },
    ),
  upsertTask: (task) => set((state) => ({ tasks: { ...state.tasks, [task.id]: task } })),
  setTasks: (tasks) => set({ tasks: Object.fromEntries(tasks.map((task) => [task.id, task])) }),
  dismissTask: (id) =>
    set((state) => ({
      tasks: Object.fromEntries(Object.entries(state.tasks).filter(([key]) => Number(key) !== id)),
    })),
  setRecents: (recents) => set({ recents }),
  setImporting: (importing) => set({ importing }),
  saveStarted: () => set((state) => ({ saving: state.saving + 1 })),
  saveEnded: () => set((state) => ({ saving: Math.max(0, state.saving - 1) })),
  // An answer for an asset that is no longer selected is dropped.
  setEdits: (edits) =>
    set((state) => (edits === null || edits.assetId === state.selectedAssetId ? { edits } : {})),
  setSequence: (sequence) => set({ sequence }),
  setSequencePreview: (sequencePreview) => set({ sequencePreview }),
  setSequenceTracks: (sequenceTracks) =>
    set((state) => ({
      sequenceTracks,
      // An overlay that is gone is no longer chosen.
      sequenceOverlaySelected: sequenceTracks?.overlays.some(
        (overlay) => overlay.id === state.sequenceOverlaySelected,
      )
        ? state.sequenceOverlaySelected
        : null,
    })),
  selectSequenceOverlay: (sequenceOverlaySelected) => set({ sequenceOverlaySelected }),
  setTranscript: (transcript) =>
    set((state) =>
      transcript === null || transcript.assetId === state.selectedAssetId ? { transcript } : {},
    ),
  setCaptions: (captions) =>
    set((state) =>
      captions === null || captions.assetId === state.selectedAssetId ? { captions } : {},
    ),
  setFonts: (fonts) => set({ fonts }),
  setAudio: (audio) =>
    set((state) => (audio === null || audio.assetId === state.selectedAssetId ? { audio } : {})),
  setEffects: (effects) =>
    set((state) =>
      effects === null || effects.assetId === state.selectedAssetId ? { effects } : {},
    ),
  setTracks: (tracks) =>
    set((state) => (tracks === null || tracks.assetId === state.selectedAssetId ? { tracks } : {})),
  setFrame: (frame) =>
    set((state) => (frame === null || frame.assetId === state.selectedAssetId ? { frame } : {})),
  addBatchFile: (file) => set((state) => ({ batchFiles: [...state.batchFiles, file] })),
  notify: (notice) =>
    set((state) => {
      const next = { ...notice, id: nextNoticeId++ } as Notice;
      return { notices: [...state.notices, next] };
    }),
  dismissNotice: (id) =>
    set((state) => ({ notices: state.notices.filter((notice) => notice.id !== id) })),
}));

/** The task of `kind` about the file `fileName`, if one is queued or running. */
export function activeTaskOf(
  tasks: Record<number, TaskView>,
  kind: TaskView["kind"],
  fileName: string,
): TaskView | null {
  const active = Object.values(tasks).filter(
    (task) =>
      task.kind === kind &&
      task.subject === fileName &&
      (task.status === "queued" || task.status === "running"),
  );
  return active[0] ?? null;
}

/** The latest task of `kind` about the file `fileName`, whatever became of it. */
export function lastTaskOf(
  tasks: Record<number, TaskView>,
  kind: TaskView["kind"],
  fileName: string,
): TaskView | null {
  let latest: TaskView | null = null;
  for (const task of Object.values(tasks)) {
    if (task.kind === kind && task.subject === fileName && (latest === null || task.id > latest.id))
      latest = task;
  }
  return latest;
}

/** The task generating the proxy of the file `fileName`, if one is queued or running. */
export function proxyTaskOf(tasks: Record<number, TaskView>, fileName: string): TaskView | null {
  return activeTaskOf(tasks, "proxy", fileName);
}

/**
 * Whether the sequence of several videos is on screen: its player then takes
 * the place of the player of one video, and shows only the picture and the
 * sound of the proxies (ADR 0025, item 12).
 */
export const useSequenceOnScreen = (): boolean =>
  useAppStore((state) => (state.sequence?.clips.length ?? 0) > 0);
