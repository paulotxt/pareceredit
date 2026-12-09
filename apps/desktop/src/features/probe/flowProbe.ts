import { commands, type FlowProbeConfig, type FlowStep } from "@/bindings";
import { useAppStore } from "@/store/app";

const PROXY_TIMEOUT_MS = 180_000;
const EXPORT_TIMEOUT_MS = 180_000;
const ANALYSIS_TIMEOUT_MS = 180_000;
const PLAYBACK_TIMEOUT_MS = 20_000;
/// Playback must really advance, not just show the first frame.
const PLAYED_SECONDS = 0.5;

/** Polls until `read` gives a value, or fails after `timeoutMs`. */
async function until<T>(what: string, timeoutMs: number, read: () => T | null): Promise<T> {
  const deadline = performance.now() + timeoutMs;
  for (;;) {
    const value = read();
    if (value !== null) return value;
    if (performance.now() > deadline) throw new Error(`timed out waiting for ${what}`);
    await new Promise((resolve) => setTimeout(resolve, 100));
  }
}

function describe(error: unknown): string {
  if (error instanceof Error) return error.message;
  return typeof error === "object" ? JSON.stringify(error) : String(error);
}

const store = () => useAppStore.getState();

/**
 * Takes one media file through the whole Sprint 1 flow in the real app, with
 * the commands and the event channel the interface uses, and reports each
 * step to the Rust side. Started by `cargo xtask accept`; see `probe.rs`.
 */
export async function runFlowProbe(config: FlowProbeConfig): Promise<void> {
  const steps: FlowStep[] = [];
  const step = async (name: string, action: () => Promise<string>): Promise<boolean> => {
    try {
      steps.push({ name, ok: true, detail: await action() });
      return true;
    } catch (error) {
      steps.push({ name, ok: false, detail: describe(error) });
      return false;
    }
  };

  const flow: [string, () => Promise<string>][] = [
    [
      "create project",
      async () => {
        store().setProject(await commands.createProject(config.projectPath, "Sonda"));
        return config.projectPath;
      },
    ],
    [
      "import",
      async () => {
        const outcome = await commands.importPaths([config.mediaPath]);
        if (outcome.imported !== 1 || outcome.issues.length > 0) {
          throw new Error(JSON.stringify(outcome));
        }
        // The asset itself arrives through the event channel.
        const asset = await until("the imported asset", 5000, () => store().assets[0] ?? null);
        return `${asset.fileName}, ${asset.width}x${asset.height}, ${asset.durationMs} ms`;
      },
    ],
    [
      "proxy and thumbnails",
      async () => {
        const asset = await until("the proxy", PROXY_TIMEOUT_MS, () => {
          const current = store().assets[0];
          return current?.proxyUrl != null && current.sprite !== null ? current : null;
        });
        return `${asset.proxyUrl ?? ""}; sprite of ${asset.sprite?.count ?? 0} tiles`;
      },
    ],
    [
      "play through stream://",
      async () => {
        const video = await until("the player", 5000, () => document.querySelector("video"));
        await video.play();
        await until("playback to advance", PLAYBACK_TIMEOUT_MS, () =>
          video.currentTime >= PLAYED_SECONDS && video.videoWidth > 0 ? true : null,
        );
        video.pause();
        return `${video.videoWidth}x${video.videoHeight}, reached ${video.currentTime.toFixed(2)} s`;
      },
    ],
    [
      "refuse to export over the source",
      async () => {
        const asset = store().assets[0];
        if (asset === undefined) throw new Error("no asset");
        try {
          await commands.exportAsset(asset.id, config.mediaPath);
        } catch (error) {
          if (describe(error).includes("wouldOverwriteSource")) return "refused";
          throw error;
        }
        throw new Error("the export over the source was accepted");
      },
    ],
    [
      "export",
      async () => {
        const asset = store().assets[0];
        if (asset === undefined) throw new Error("no asset");
        const id = await commands.exportAsset(asset.id, config.exportPath);
        const task = await until("the export", EXPORT_TIMEOUT_MS, () => {
          const current = store().tasks[id];
          const done = current !== undefined && !["queued", "running"].includes(current.status);
          return done ? current : null;
        });
        if (task.status !== "succeeded") throw new Error(`${task.status}: ${task.error ?? ""}`);
        return `${task.elapsedMs} ms`;
      },
    ],
    [
      "export diagnostics",
      async () => {
        await commands.exportDiagnostics(config.diagnosticsPath);
        return config.diagnosticsPath;
      },
    ],
    [
      "close and reopen",
      async () => {
        const before = store().assets[0];
        await commands.closeProject();
        store().setProject(null);
        const project = await commands.openProject(config.projectPath);
        store().setProject(project);
        const after = project.assets[0];
        if (project.assets.length !== 1 || after === undefined || before === undefined) {
          throw new Error(`${project.assets.length} assets after reopening`);
        }
        if (after.originalPath !== before.originalPath || after.durationMs !== before.durationMs) {
          throw new Error("the asset changed after reopening");
        }
        // The proxy comes from the cache: nothing is generated again.
        if (after.proxyUrl === null) throw new Error("the proxy was not found in the cache");
        const recents = await commands.recentProjects();
        if (!recents.some((recent) => recent.path === config.projectPath)) {
          throw new Error("the project is not among the recent ones");
        }
        return `${project.name}, 1 asset, proxy from the cache, listed as recent`;
      },
    ],
    [
      "second project reuses the cache",
      async () => {
        store().setProject(await commands.createProject(config.secondProjectPath, "Sonda 2"));
        const outcome = await commands.importPaths([config.mediaPath]);
        if (outcome.imported !== 1) throw new Error(JSON.stringify(outcome));
        const asset = await until("the imported asset", 5000, () => store().assets[0] ?? null);
        if (asset.proxyUrl === null) throw new Error("the proxy was not found in the cache");
        // A task would be queued right after the asset is announced: give it
        // time to show up, then ask the Rust side, which knows every task.
        await new Promise((resolve) => setTimeout(resolve, 1000));
        const tasks = (await commands.tasksSnapshot()).filter((task) => task.kind === "proxy");
        if (tasks.length > 0) throw new Error("a proxy was generated again");
        return "proxy from the cache, no proxy task after 1 s";
      },
    ],
    // From here on, the Sprint 2 flow, on the second project.
    [
      "analysis",
      async () => {
        const asset = await until("the analyses", ANALYSIS_TIMEOUT_MS, () => {
          const current = store().assets[0];
          return current?.analysed === true ? current : null;
        });
        const window = await commands.waveformWindow(asset.id, 0, asset.durationMs, 800);
        const loudest = window.peaks.reduce((most, peak) => Math.max(most, Math.abs(peak)), 0);
        if (window.peaks.length < 400 || loudest < 1000) {
          throw new Error(`waveform: ${window.peaks.length} values, loudest ${loudest}`);
        }
        return `waveform of ${window.peaks.length / 2} pairs, loudest peak ${loudest}`;
      },
    ],
    [
      "suggest cuts",
      async () => {
        const asset = store().assets[0];
        if (asset === undefined) throw new Error("no asset");
        const edits = await commands.suggestCuts(asset.id, {
          mode: "preset",
          intensity: "dynamic",
        });
        store().setEdits(edits);
        const cuts = edits.operations.filter((operation) => operation.kind === "cut");
        if (cuts.length < 5 || cuts.some((operation) => operation.state !== "suggested")) {
          throw new Error(`${cuts.length} cuts suggested`);
        }
        // Nothing is removed until a suggestion is accepted.
        if (edits.outputDurationMs !== edits.sourceDurationMs) {
          throw new Error("suggestions already changed the result");
        }
        return `${cuts.length} cuts and ${edits.operations.length - cuts.length} gains suggested`;
      },
    ],
    [
      "accept, undo and redo",
      async () => {
        const asset = store().assets[0];
        if (asset === undefined) throw new Error("no asset");
        const accepted = await commands.acceptAllCuts(asset.id);
        if (accepted.operations.some((operation) => operation.state !== "accepted")) {
          throw new Error("not everything was accepted");
        }
        if (accepted.outputDurationMs >= accepted.sourceDurationMs) {
          throw new Error("accepting the cuts did not shorten the result");
        }
        const undone = await commands.undo(asset.id);
        if (undone.operations.some((operation) => operation.state !== "suggested")) {
          throw new Error("undo did not bring the suggestions back");
        }
        const redone = await commands.redo(asset.id);
        if (JSON.stringify(redone.operations) !== JSON.stringify(accepted.operations)) {
          throw new Error("redo did not restore the accepted cuts");
        }
        store().setEdits(redone);
        return `${redone.sourceDurationMs} ms cut down to ${redone.outputDurationMs} ms`;
      },
    ],
    [
      "export with cuts",
      async () => {
        const asset = store().assets[0];
        if (asset === undefined) throw new Error("no asset");
        const id = await commands.exportAsset(asset.id, config.cutsExportPath);
        const task = await until("the export", EXPORT_TIMEOUT_MS, () => {
          const current = store().tasks[id];
          const done = current !== undefined && !["queued", "running"].includes(current.status);
          return done ? current : null;
        });
        if (task.status !== "succeeded") throw new Error(`${task.status}: ${task.error ?? ""}`);
        return `${task.elapsedMs} ms`;
      },
    ],
    [
      "edits survive reopening",
      async () => {
        const asset = store().assets[0];
        if (asset === undefined) throw new Error("no asset");
        const before = await commands.editView(asset.id);
        await commands.closeProject();
        store().setProject(null);
        const project = await commands.openProject(config.secondProjectPath);
        store().setProject(project);
        const reopened = project.assets[0];
        if (reopened === undefined || !reopened.analysed) {
          throw new Error("the analyses were not found after reopening");
        }
        const after = await commands.editView(reopened.id);
        if (JSON.stringify(after.operations) !== JSON.stringify(before.operations)) {
          throw new Error("the operations changed after reopening");
        }
        if (after.undo !== before.undo) throw new Error("the undo stack changed after reopening");
        // Nothing is analysed again: no analysis task shows up.
        await new Promise((resolve) => setTimeout(resolve, 1000));
        const tasks = (await commands.tasksSnapshot()).filter((task) => task.kind === "analysis");
        if (tasks.length > 0) throw new Error("the media was analysed again");
        return `${after.operations.length} operations, undo is ${after.undo ?? "empty"}`;
      },
    ],
  ];

  for (const [name, action] of flow) {
    if (!(await step(name, action))) break;
  }
  await commands.flowProbeReport(steps);
}
