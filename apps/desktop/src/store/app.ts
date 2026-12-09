import { create } from "zustand";

import type {
  AssetView,
  ErrorCode,
  ImportOutcome,
  ProjectView,
  RecentProject,
  TaskView,
} from "@/lib/types";

/** A message for the user. `key` and `params` go through i18n when shown. */
export type Notice =
  | { id: number; kind: "error"; code: ErrorCode | "unexpected"; detail: string }
  | { id: number; kind: "import"; outcome: ImportOutcome };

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

  setProject: (project: ProjectView | null) => void;
  upsertAsset: (asset: AssetView) => void;
  selectAsset: (id: number | null) => void;
  upsertTask: (task: TaskView) => void;
  setTasks: (tasks: TaskView[]) => void;
  dismissTask: (id: number) => void;
  setRecents: (recents: RecentProject[]) => void;
  setImporting: (importing: boolean) => void;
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

  setProject: (project) =>
    set(() => {
      if (project === null) {
        return { project: null, assets: [], selectedAssetId: null, tasks: {} };
      }
      const { assets, ...rest } = project;
      return { project: rest, assets, selectedAssetId: assets[0]?.id ?? null, tasks: {} };
    }),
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
  selectAsset: (id) => set({ selectedAssetId: id }),
  upsertTask: (task) => set((state) => ({ tasks: { ...state.tasks, [task.id]: task } })),
  setTasks: (tasks) => set({ tasks: Object.fromEntries(tasks.map((task) => [task.id, task])) }),
  dismissTask: (id) =>
    set((state) => ({
      tasks: Object.fromEntries(Object.entries(state.tasks).filter(([key]) => Number(key) !== id)),
    })),
  setRecents: (recents) => set({ recents }),
  setImporting: (importing) => set({ importing }),
  notify: (notice) =>
    set((state) => {
      const next = { ...notice, id: nextNoticeId++ } as Notice;
      return { notices: [...state.notices, next] };
    }),
  dismissNotice: (id) =>
    set((state) => ({ notices: state.notices.filter((notice) => notice.id !== id) })),
}));

/** The task generating the proxy of `asset`, if one is queued or running. */
export function proxyTaskOf(tasks: Record<number, TaskView>, fileName: string): TaskView | null {
  const active = Object.values(tasks).filter(
    (task) =>
      task.kind === "proxy" &&
      task.subject === fileName &&
      (task.status === "queued" || task.status === "running"),
  );
  return active[0] ?? null;
}
