import { commands, type StressProbeConfig } from "@/bindings";
import type { EditView } from "@/lib/types";
import { useAppStore } from "@/store/app";

const ANALYSIS_TIMEOUT_MS = 180_000;
/// Shortest cut the probe shortens further, in milliseconds.
const SHORTEST_ADJUSTED_MS = 300;

const store = () => useAppStore.getState();

function describe(error: unknown): string {
  if (error instanceof Error) return error.message;
  return typeof error === "object" ? JSON.stringify(error) : String(error);
}

/** Small seeded generator (mulberry32): the same seed gives the same commands. */
function generator(seed: number): () => number {
  let state = seed >>> 0;
  return () => {
    state = (state + 0x6d2b79f5) >>> 0;
    let value = state;
    value = Math.imul(value ^ (value >>> 15), value | 1);
    value ^= value + Math.imul(value ^ (value >>> 7), value | 61);
    return ((value ^ (value >>> 14)) >>> 0) / 4294967296;
  };
}

/** What a reopened project must match: the operations, with their times and states. */
function fingerprint(view: EditView): string {
  return view.operations
    .map(
      (operation) => `${operation.id}:${operation.state}:${operation.startMs}-${operation.endMs}`,
    )
    .join(",");
}

/** One line of the journal: written, and on the disk, after the command it names returned. */
async function journal(entry: Record<string, unknown>, view: EditView): Promise<void> {
  await commands.stressProbeJournal(
    JSON.stringify({
      ...entry,
      revision: view.revision,
      fingerprint: fingerprint(view),
      undo: view.undo,
      redo: view.redo,
    }),
  );
}

/** The project of the probe, created and analysed on the first launch, opened on the next ones. */
async function openOrCreate(config: StressProbeConfig): Promise<number> {
  if (config.launch > 0) {
    const project = await commands.openProject(config.projectPath);
    store().setProject(project);
    const asset = project.assets[0];
    if (asset === undefined) throw new Error("the reopened project has no asset");
    return asset.id;
  }
  store().setProject(await commands.createProject(config.projectPath, "Sonda de queda"));
  const outcome = await commands.importPaths([config.mediaPath]);
  if (outcome.imported !== 1 || outcome.issues.length > 0) throw new Error(JSON.stringify(outcome));
  const deadline = performance.now() + ANALYSIS_TIMEOUT_MS;
  for (;;) {
    const asset = store().assets[0];
    if (asset !== undefined) {
      try {
        const view = await commands.suggestCuts(asset.id, { mode: "preset", intensity: "dynamic" });
        await journal({ kind: "suggest", launch: 0 }, view);
        return asset.id;
      } catch (error) {
        // The analyses are not done yet: suggest again.
        if (performance.now() > deadline) throw error;
      }
    }
    await new Promise((resolve) => setTimeout(resolve, 500));
  }
}

/**
 * The crash probe (ADR 0016, items 7 to 9). The project is opened as
 * `cargo xtask` left it after killing the app. The first line of the launch
 * holds the state the app found, for `xtask` to compare with the last line
 * of the launch before. An undo and a redo then check the history, and the
 * edits go on without pause until the app is killed. Each command is
 * journaled after it returned.
 */
export async function runStressProbe(config: StressProbeConfig): Promise<void> {
  try {
    const assetId = await openOrCreate(config);
    const opened = await commands.editView(assetId);
    await journal({ kind: "open", launch: config.launch }, opened);
    if (opened.undo !== null) {
      const undone = await commands.undo(assetId);
      await journal({ kind: "undo", launch: config.launch, check: true }, undone);
      const redone = await commands.redo(assetId);
      await journal({ kind: "redo", launch: config.launch, check: true }, redone);
      if (fingerprint(redone) !== fingerprint(opened)) {
        throw new Error("undo and redo after reopening did not give the same operations");
      }
    }
    const random = generator(config.seed);
    let view = opened;
    for (let step = 0; ; step += 1) {
      const cuts = view.operations.filter((operation) => operation.kind === "cut");
      const pick = random();
      const cut = cuts[Math.floor(random() * cuts.length)];
      let kind: string;
      if (pick < 0.15 && view.undo !== null) {
        kind = "undo";
        view = await commands.undo(assetId);
      } else if (pick < 0.3 && view.redo !== null) {
        kind = "redo";
        view = await commands.redo(assetId);
      } else if (
        pick < 0.45 &&
        cut !== undefined &&
        cut.endMs - cut.startMs > SHORTEST_ADJUSTED_MS
      ) {
        // Shortened from the end: it cannot overlap another cut.
        kind = "adjust";
        view = await commands.adjustOperation(assetId, cut.id, cut.startMs, cut.endMs - 10);
      } else if (cut !== undefined) {
        kind = "state";
        const state = cut.state === "accepted" ? "rejected" : "accepted";
        view = await commands.setOperationState(assetId, cut.id, state);
      } else {
        throw new Error("the project has no cut to edit");
      }
      await journal({ kind, launch: config.launch, step }, view);
    }
  } catch (error) {
    await commands
      .stressProbeJournal(
        JSON.stringify({ kind: "error", launch: config.launch, error: describe(error) }),
      )
      .catch(() => undefined);
  }
}
