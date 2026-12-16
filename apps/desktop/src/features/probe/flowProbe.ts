import { commands, type FlowProbeConfig, type FlowStep } from "@/bindings";
import { captionLayerStats } from "@/features/captions/CaptionLayer";
import type { AssetView, TaskView } from "@/lib/types";
import { DEFAULT_EXPORT_OPTIONS } from "@/store/ui";
import { useAppStore } from "@/store/app";

const PROXY_TIMEOUT_MS = 180_000;
const EXPORT_TIMEOUT_MS = 180_000;
const ANALYSIS_TIMEOUT_MS = 180_000;
const PLAYBACK_TIMEOUT_MS = 20_000;
const MODEL_TIMEOUT_MS = 60_000;
const TRANSCRIPTION_TIMEOUT_MS = 240_000;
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
          await commands.exportAsset(asset.id, config.mediaPath, DEFAULT_EXPORT_OPTIONS);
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
        const id = await commands.exportAsset(asset.id, config.exportPath, DEFAULT_EXPORT_OPTIONS);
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
      "adjust, reject and suggest again",
      async () => {
        const asset = store().assets[0];
        if (asset === undefined) throw new Error("no asset");
        const start = await commands.editView(asset.id);
        const [first, second] = start.operations.filter((operation) => operation.kind === "cut");
        if (first === undefined || second === undefined) throw new Error("fewer than two cuts");
        // The end of one cut is dragged 100 ms earlier and another is rejected.
        await commands.adjustOperation(asset.id, first.id, first.startMs, first.endMs - 100);
        let edits = await commands.setOperationState(asset.id, second.id, "rejected");
        const find = (id: number) => edits.operations.find((operation) => operation.id === id);
        const adjusted = JSON.stringify(find(first.id));
        const rejected = JSON.stringify(find(second.id));
        const manual = find(first.id);
        if (
          manual === undefined ||
          !manual.manual ||
          manual.state !== "accepted" ||
          manual.endMs !== first.endMs - 100
        ) {
          throw new Error(`the adjusted cut is ${adjusted}`);
        }
        if (find(second.id)?.state !== "rejected") throw new Error(`rejected is ${rejected}`);

        // The engine runs again in every intensity: both must stay exactly
        // as the user left them, and nothing new may be suggested over them.
        const overlaps = (a: { startMs: number; endMs: number }, id: number): boolean => {
          const b = find(id);
          return b !== undefined && a.startMs < b.endMs && b.startMs < a.endMs;
        };
        for (const intensity of ["soft", "balanced", "dynamic"] as const) {
          edits = await commands.suggestCuts(asset.id, { mode: "preset", intensity });
          if (JSON.stringify(find(first.id)) !== adjusted) {
            throw new Error(`${intensity} changed the adjusted cut`);
          }
          if (JSON.stringify(find(second.id)) !== rejected) {
            throw new Error(`${intensity} changed the rejected cut`);
          }
          const intruders = edits.operations.filter(
            (operation) =>
              operation.kind === "cut" &&
              operation.id !== first.id &&
              operation.id !== second.id &&
              (overlaps(operation, first.id) || overlaps(operation, second.id)),
          );
          if (intruders.length > 0) {
            throw new Error(`${intensity} suggested ${intruders.length} cuts over the user's`);
          }
        }
        edits = await commands.acceptAllCuts(asset.id);
        store().setEdits(edits);
        const accepted = edits.operations.filter(
          (operation) => operation.kind === "cut" && operation.state === "accepted",
        );
        return `after three more runs: ${accepted.length} cuts accepted, the adjusted one and the rejected one untouched`;
      },
    ],
    [
      "preview skips the cuts",
      async () => {
        const asset = store().assets[0];
        const video = document.querySelector("video");
        if (asset === undefined || video === null) throw new Error("no player");
        const [num, den] = asset.proxyFrameRate ?? [30, 1];
        const frame = den / num;
        // A cut away from the start, so there is something to play before it.
        const cut = (store().edits?.operations ?? []).find(
          (operation) =>
            operation.kind === "cut" && operation.state === "accepted" && operation.startMs > 2000,
        );
        if (cut === undefined) throw new Error("no accepted cut to play across");
        const [cutStart, cutEnd] = [cut.startMs / 1000, cut.endMs / 1000];

        video.pause();
        const seeked = new Promise((resolve) =>
          video.addEventListener("seeked", resolve, { once: true }),
        );
        video.currentTime = cutStart - 0.5;
        await seeked;
        // Every frame the element presents while it plays across the cut.
        const seen: { media: number; at: number }[] = [];
        let handle: number;
        const onFrame = (now: number, metadata: VideoFrameCallbackMetadata): void => {
          seen.push({ media: metadata.mediaTime, at: now });
          handle = video.requestVideoFrameCallback(onFrame);
        };
        handle = video.requestVideoFrameCallback(onFrame);
        await video.play();
        await until("playback to pass the cut", PLAYBACK_TIMEOUT_MS, () =>
          video.currentTime > cutEnd + 0.3 ? true : null,
        );
        video.pause();
        video.cancelVideoFrameCallback(handle);

        // The frames the cut removes, counted like the player and the
        // export count them.
        const firstCut = Math.round(cutStart / frame);
        const firstKept = Math.round(cutEnd / frame);
        const index = (shown: { media: number }): number => Math.round(shown.media / frame);
        const fromTheCut = seen.filter(
          (shown) => index(shown) >= firstCut && index(shown) < firstKept,
        );
        const before = seen.filter((shown) => index(shown) < firstCut).pop();
        const after = seen.find((shown) => index(shown) >= firstKept);
        if (before === undefined || after === undefined) {
          throw new Error(`playback did not cross the cut (${seen.length} frames seen)`);
        }
        // The jump is made as the last frame before the cut is shown; one
        // frame of the cut may already be on its way to the screen by then.
        if (fromTheCut.length > 1) {
          throw new Error(`${fromTheCut.length} frames of the cut were shown`);
        }
        const gapMs = Math.round(after.at - before.at);
        return `cut of ${firstKept - firstCut} frames: ${fromTheCut.length} of them shown; last frame before it was frame ${index(before)}, first after it frame ${index(after)}, ${gapMs} ms apart`;
      },
    ],
    [
      "timeline stays fluid",
      async () => {
        const canvas = document.querySelector("canvas");
        if (canvas === null) throw new Error("no timeline");
        const box = canvas.getBoundingClientRect();
        const wheel = (deltaY: number, x: number, shiftKey: boolean): void => {
          canvas.dispatchEvent(
            new WheelEvent("wheel", {
              deltaY,
              clientX: box.left + x,
              clientY: box.top + box.height / 2,
              shiftKey,
              bubbles: true,
              cancelable: true,
            }),
          );
        };
        const nextFrame = (): Promise<number> =>
          new Promise((resolve) => requestAnimationFrame(resolve));
        const rate = (intervals: number[]): number =>
          (intervals.length * 1000) /
          Math.max(
            1,
            intervals.reduce((sum, value) => sum + value, 0),
          );
        // First, two seconds with nothing happening: what this window, on
        // this display, gives when the timeline does no work.
        const idle: number[] = [];
        let previous = await nextFrame();
        for (const idleStart = performance.now(); performance.now() - idleStart < 2000;) {
          const now = await nextFrame();
          idle.push(now - previous);
          previous = now;
        }
        // Then three seconds of zooming and scrolling on every frame, with
        // the real waveform and thumbnails.
        const frames: number[] = [];
        const started = performance.now();
        for (let index = 0; performance.now() - started < 3000; index += 1) {
          const phase = (performance.now() - started) / 3000;
          if (phase < 0.4) wheel(-100, box.width * (0.2 + 0.6 * phase), false);
          else if (phase < 0.8) wheel(index % 60 < 30 ? 120 : -120, box.width / 2, true);
          else wheel(100, box.width / 2, false);
          const now = await nextFrame();
          frames.push(now - previous);
          previous = now;
        }
        // Back to the whole media.
        for (let notch = 0; notch < 40; notch += 1) wheel(100, box.width / 2, false);
        const perSecond = rate(frames);
        const sorted = [...frames].sort((a, b) => a - b);
        const slowest = sorted[Math.floor(sorted.length * 0.95)] ?? 0;
        // Half the rate of a common display: under that something is wrong
        // (or the window is hidden, which stops the frames altogether).
        if (perSecond < 30) {
          throw new Error(`${perSecond.toFixed(1)} frames per second; is the window visible?`);
        }
        return `${perSecond.toFixed(1)} frames per second while zooming and scrolling (${rate(idle).toFixed(1)} with the window idle), 95% of the frames within ${slowest.toFixed(1)} ms, at display scale ${window.devicePixelRatio}`;
      },
    ],
    [
      "export with cuts",
      async () => {
        const asset = store().assets[0];
        if (asset === undefined) throw new Error("no asset");
        const id = await commands.exportAsset(
          asset.id,
          config.cutsExportPath,
          DEFAULT_EXPORT_OPTIONS,
        );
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
    [
      "brand kit",
      async () => {
        const asset = store().assets[0];
        if (asset === undefined) throw new Error("no asset");
        // The kit lives in %APPDATA%\ParecerEdit\brands: the data invariant
        // of Sprint 10 checks that nothing lands anywhere else.
        const kit = await commands.createBrandKit("Sonda ação");
        await commands.saveBrandKit({ ...kit, glossary: ["ParecerEdit", "ação"] });
        const applied = await commands.applyBrandKit(asset.id, kit.id);
        if (applied?.kitId !== kit.id || applied.missing) {
          throw new Error(`the kit was not applied: ${JSON.stringify(applied)}`);
        }
        const edits = await commands.editView(asset.id);
        if (edits.undo === null) throw new Error("applying the kit is not undoable");
        if ((await commands.removeBrandKit(asset.id)) !== null) {
          throw new Error("the kit is still applied");
        }
        await commands.deleteBrandKit(kit.id);
        if ((await commands.brandKits()).some((listed) => listed.id === kit.id)) {
          throw new Error("the kit was not deleted");
        }
        return `kit ${kit.id} applied (${edits.undo}), taken off and deleted`;
      },
    ],
    [
      "interchange export",
      async () => {
        const asset = store().assets[0];
        if (asset === undefined) throw new Error("no asset");
        const written = await commands.exportInterchange(asset.id, config.interchangePath, "edl");
        if (!written.endsWith(".edl")) throw new Error(`written to ${written}`);
        return written;
      },
    ],
  ];

  // From here on, the Sprint 3 flow, on the second project; only when a
  // model file was given, since the earlier sprints measure without one.
  const modelPath = config.modelPath;
  if (typeof modelPath === "string") {
    const asset = (): AssetView => {
      const found = store().assets[0];
      if (found === undefined) throw new Error("no asset");
      return found;
    };
    const finished = (id: number, what: string, timeoutMs: number): Promise<TaskView> =>
      until(what, timeoutMs, () => {
        const current = store().tasks[id];
        return current !== undefined && !["queued", "running"].includes(current.status)
          ? current
          : null;
      });
    let deleted: number[] = [];
    flow.push(
      [
        "import a model",
        async () => {
          const id = await commands.importModel(modelPath);
          const task = await finished(id, "the model import", MODEL_TIMEOUT_MS);
          if (task.status !== "succeeded") throw new Error(`${task.status}: ${task.error ?? ""}`);
          await commands.selectModel(task.subject);
          const models = await commands.modelsView();
          const chosen = models.models.find((model) => model.selected);
          if (chosen?.id !== task.subject || !chosen.installed) {
            throw new Error(`the model in use is ${JSON.stringify(chosen)}`);
          }
          return `${task.subject} copied and checked in ${task.elapsedMs} ms, in use`;
        },
      ],
      [
        "transcribe",
        async () => {
          const id = await commands.transcribeAsset(asset().id);
          const task = await finished(id, "the transcription", TRANSCRIPTION_TIMEOUT_MS);
          if (task.status !== "succeeded") throw new Error(`${task.status}: ${task.error ?? ""}`);
          const transcript = await commands.transcriptView(asset().id);
          store().setTranscript(transcript);
          if (transcript.words.length < 50 || transcript.model === null) {
            throw new Error(`${transcript.words.length} words`);
          }
          const edits = await commands.editView(asset().id);
          if (edits.undo !== "transcript.set") throw new Error(`undo is ${edits.undo ?? "empty"}`);
          return `${transcript.words.length} words in ${task.elapsedMs} ms with ${transcript.model}, as one undoable step`;
        },
      ],
      [
        "delete words",
        async () => {
          const id = asset().id;
          const before = await commands.transcriptView(id);
          const operations = (await commands.editView(id)).operations;
          const plain = (text: string): string =>
            text.toLowerCase().replace(/[^\p{L}\p{N}-]/gu, "");
          const at = (text: string, from = 0): number =>
            before.words.findIndex((word, index) => index >= from && plain(word.text) === text);
          // A whole phrase, and one word in the middle of another.
          const first = at("primeira") - 1;
          const last = at("silencioso", first);
          const single = at("pessoal");
          if (first < 0 || last < first || single < 0) {
            throw new Error("the words to delete were not found in the transcript");
          }
          const phrase = before.words.slice(first, last + 1);
          const lone = before.words[single];
          if (lone === undefined) throw new Error("no word to delete");
          deleted = [...phrase, lone].map((word) => word.id);
          const edits = await commands.deleteWords(id, deleted);
          const after = await commands.transcriptView(id);
          // Two new cuts, the user's own, and nothing else changed.
          const added = edits.operations.filter(
            (operation) => !operations.some((old) => old.id === operation.id),
          );
          if (added.length !== 2 || added.some((cut) => !cut.manual || cut.state !== "accepted")) {
            throw new Error(`added ${JSON.stringify(added)}`);
          }
          const changed = after.words.filter(
            (word, index) => word.removed !== before.words[index]?.removed,
          );
          const wanted = new Set(deleted);
          if (
            changed.length !== deleted.length ||
            changed.some((word) => !wanted.has(word.id) || !word.removed)
          ) {
            throw new Error(`${changed.length} words changed, ${deleted.length} deleted`);
          }
          // Each cut starts at its first word and keeps the next word whole.
          for (const words of [phrase, [lone]]) {
            const start = words[0]?.startMs ?? -1;
            const cut = added.find((operation) => operation.startMs === start);
            const next =
              after.words[after.words.findIndex((word) => word.id === words.at(-1)?.id) + 1];
            if (cut === undefined || (next !== undefined && cut.endMs > next.startMs)) {
              throw new Error(`no cut from ${start} ms up to the next word`);
            }
          }
          // One step to undo, one to redo.
          await commands.undo(id);
          const undone = await commands.transcriptView(id);
          if (undone.words.some((word) => wanted.has(word.id) && word.removed)) {
            throw new Error("undo did not bring the words back");
          }
          store().setEdits(await commands.redo(id));
          const redone = await commands.transcriptView(id);
          store().setTranscript(redone);
          if (
            redone.words.filter((word) => word.removed).length !==
            after.words.filter((word) => word.removed).length
          ) {
            throw new Error("redo did not delete the words again");
          }
          return `${deleted.length} words deleted in 2 cuts (${phrase.length} of a phrase and 1 alone), exactly them removed, undone and redone`;
        },
      ],
      [
        "export without the words",
        async () => {
          const id = await commands.exportAsset(
            asset().id,
            config.textExportPath,
            DEFAULT_EXPORT_OPTIONS,
          );
          const task = await finished(id, "the export", EXPORT_TIMEOUT_MS);
          if (task.status !== "succeeded") throw new Error(`${task.status}: ${task.error ?? ""}`);
          return `${task.elapsedMs} ms`;
        },
      ],
      [
        "correct and replace",
        async () => {
          const id = asset().id;
          const cuts = JSON.stringify((await commands.editView(id)).operations);
          const before = await commands.transcriptView(id);
          const target = before.words.find((word) => !word.removed && word.text.length > 3);
          if (target === undefined) throw new Error("no word to correct");
          await commands.correctWord(id, target.id, "ParecerEdit");
          const corrected = await commands.transcriptView(id);
          const now = corrected.words.find((word) => word.id === target.id);
          if (
            now?.text !== "ParecerEdit" ||
            now.confidence !== 100 ||
            now.startMs !== target.startMs
          ) {
            throw new Error(`the corrected word is ${JSON.stringify(now)}`);
          }
          const outcome = await commands.replaceText(id, "vídeo", "filme");
          if (outcome.replaced < 2) throw new Error(`${outcome.replaced} words replaced`);
          // Text only: no cut moved.
          if (JSON.stringify(outcome.edits.operations) !== cuts) {
            throw new Error("changing the text changed the cuts");
          }
          // The whole replacement goes back in one step, then the correction.
          await commands.undo(id);
          await commands.undo(id);
          const restored = await commands.transcriptView(id);
          if (JSON.stringify(restored.words) !== JSON.stringify(before.words)) {
            throw new Error("undo did not restore the text");
          }
          store().setTranscript(restored);
          store().setEdits(await commands.editView(id));
          return `1 word corrected, ${outcome.replaced} replaced, the cuts untouched; both undone`;
        },
      ],
      [
        "fillers and takes",
        async () => {
          const id = asset().id;
          const edits = await commands.editView(id);
          const takes = edits.operations.filter(
            (operation) => operation.reason === "take" && operation.state === "suggested",
          );
          const fillers = edits.operations.filter(
            (operation) =>
              ["filler", "hesitation", "repeated", "unheard"].includes(operation.reason ?? "") &&
              operation.state === "suggested",
          );
          const take = takes[0];
          if (take === undefined) throw new Error("no repeated take was suggested");
          // One click accepts it: the abandoned words leave the result.
          await commands.setOperationState(id, take.id, "accepted");
          const after = await commands.transcriptView(id);
          const gone = after.words.filter(
            (word) => word.removed && word.startMs >= take.startMs && word.endMs <= take.endMs,
          );
          if (gone.length < 2) throw new Error(`accepting the take removed ${gone.length} words`);
          store().setEdits(await commands.undo(id));
          store().setTranscript(await commands.transcriptView(id));
          return `${fillers.length} fillers and ${takes.length} take suggested; accepting the take removed its ${gone.length} words; undone`;
        },
      ],
      [
        "captions on",
        async () => {
          const id = asset().id;
          const templates = await commands.captionTemplates();
          const first = templates[0];
          // The 6 templates of the v1 and the 3 of Sprint 10.
          if (templates.length !== 9 || first === undefined) {
            throw new Error(`${templates.length} templates`);
          }
          const view = await commands.setCaptionTemplate(id, first);
          store().setCaptions(view);
          const edits = await commands.editView(id);
          store().setEdits(edits);
          if (view.blocks.length < 5 || view.scene === null || view.keptFrames.length === 0) {
            throw new Error(
              `${view.blocks.length} blocks, scene ${view.scene === null ? "absent" : "present"}`,
            );
          }
          if (edits.undo !== "captions.template")
            throw new Error(`undo is ${edits.undo ?? "empty"}`);
          return `${view.blocks.length} blocks at ${view.width}x${view.height}, ${view.keptFrames.length} kept spans, one undoable step`;
        },
      ],
      [
        "caption template and block",
        async () => {
          const id = asset().id;
          const templates = await commands.captionTemplates();
          const highlight = templates.find(
            (json) => (JSON.parse(json) as { id: string }).id === "highlight",
          );
          if (highlight === undefined) throw new Error("no highlight template");
          const styled = await commands.setCaptionTemplate(id, highlight);
          const block = styled.blocks.find((candidate) => candidate.lines.flat().length >= 2);
          const second = block?.lines.flat()[1];
          if (block === undefined || second === undefined) throw new Error("no block to split");
          const ids = block.lines.flat().map((word) => word.id);
          const at = ids.indexOf(second.id);
          const edited = await commands.editCaptionBlocks(id, [
            { lines: [ids.slice(0, at)], style: null },
            { lines: [ids.slice(at)], style: null },
          ]);
          const pinned = edited.blocks.filter((candidate) => candidate.pinned !== null);
          if (pinned.length !== 2)
            throw new Error(`${pinned.length} pinned blocks after the split`);
          const undone = await commands.undo(id);
          if (
            (await commands.captionsView(id)).blocks.some((candidate) => candidate.pinned !== null)
          ) {
            throw new Error("undo kept a pinned block");
          }
          store().setEdits(await commands.redo(id));
          const redone = await commands.captionsView(id);
          store().setCaptions(redone);
          if (redone.blocks.filter((candidate) => candidate.pinned !== null).length !== 2) {
            throw new Error("redo did not pin the blocks again");
          }
          return `highlight in use; block of ${ids.length} words split in two pinned blocks; undo (${undone.undo ?? "nothing left"}) and redo`;
        },
      ],
      [
        "caption preview draws",
        async () => {
          const view = store().captions;
          const block = view?.blocks[0];
          if (view === null || block === undefined) throw new Error("no subtitles to show");
          // A source time inside the first block: its output time, back
          // through the kept frames, at the rate of the export.
          const fps = view.frameRate[0] / view.frameRate[1];
          let outputFrame = Math.ceil(((block.startMs + 100) / 1000) * fps);
          let sourceFrame: number | null = null;
          for (const span of view.keptFrames) {
            if (outputFrame < span.end - span.start) {
              sourceFrame = span.start + outputFrame;
              break;
            }
            outputFrame -= span.end - span.start;
          }
          if (sourceFrame === null) throw new Error("the first block is past the kept frames");
          const video = await until("the player", PLAYBACK_TIMEOUT_MS, () =>
            document.querySelector("video"),
          );
          await until("the subtitle engine", PLAYBACK_TIMEOUT_MS, () =>
            captionLayerStats.ready ? true : null,
          );
          const before = captionLayerStats.visible;
          video.currentTime = (sourceFrame + 0.5) / fps;
          await until("a drawn subtitle", PLAYBACK_TIMEOUT_MS, () =>
            captionLayerStats.visible > before ? true : null,
          );
          return `the WebAssembly engine drew the block at source frame ${sourceFrame} in the worker`;
        },
      ],
      [
        "export with captions",
        async () => {
          const id = await commands.exportAsset(
            asset().id,
            config.captionsExportPath,
            DEFAULT_EXPORT_OPTIONS,
          );
          const task = await finished(id, "the export", EXPORT_TIMEOUT_MS);
          if (task.status !== "succeeded") throw new Error(`${task.status}: ${task.error ?? ""}`);
          return `${task.elapsedMs} ms`;
        },
      ],
    );
  }

  for (const [name, action] of flow) {
    if (!(await step(name, action))) break;
  }
  await commands.flowProbeReport(steps);
}
