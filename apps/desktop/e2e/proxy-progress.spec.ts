import { writeFileSync } from "node:fs";

import { expect, test } from "@playwright/test";

/**
 * Progress events asked for per second. Timers run late, so about 20 are
 * really sent: still far more than FFmpeg reports (about 2).
 */
const EVENTS_PER_SECOND = 30;
const SECONDS = 6;

/**
 * Criterion S1-A5: the main thread has no task longer than 50 ms while the
 * interface follows a proxy being generated. The Rust side is simulated: the
 * page gets a project with one asset and then a stream of task events through
 * the same channel the app uses.
 */
test("following a proxy being generated causes no long task", async ({ page }) => {
  await page.addInitScript(() => {
    const asset = {
      id: 1,
      fileName: "entrevista.mp4",
      originalPath: "C:\\vídeos\\entrevista.mp4",
      missing: false,
      sizeKib: 204_800,
      durationMs: 600_000,
      container: "mp4",
      videoCodec: "h264",
      width: 1920,
      height: 1080,
      frameRate: [30, 1],
      audio: [{ codec: "aac", sampleRate: 48_000, channels: 2, language: null }],
      voiceTrack: 0,
      vfr: false,
      hdr: null,
      rotation: 0,
      mixedSampleRates: false,
      inOnedrive: false,
      proxyUrl: null,
      proxyFrameRate: null,
      sprite: null,
      analysed: false,
    };
    const project = { id: "p1", name: "Aceite", path: "C:\\p\\aceite.autoedit", assets: [asset] };
    const probe = {
      send: null as ((event: unknown) => void) | null,
      longTasks: [] as { start: number; duration: number }[],
    };
    new PerformanceObserver((list) => {
      for (const entry of list.getEntries()) {
        probe.longTasks.push({ start: entry.startTime, duration: entry.duration });
      }
    }).observe({ type: "longtask", buffered: true });

    let nextCallback = 1;
    const answers: Record<string, (args: Record<string, unknown>) => unknown> = {
      app_info: () => ({ name: "ParecerEdit", version: "0.0.0" }),
      probe_request: () => ({ kind: "none" }),
      subscribe: (args) => {
        const channel = args.channel as { onmessage: (event: unknown) => void };
        probe.send = (event) => channel.onmessage(event);
        return null;
      },
      current_project: () => project,
      // As in the app: the proxy of an asset is queued when its project opens.
      // No sequence of several videos.
      sequence_view: () => ({
        revision: 1,
        clips: [],
        durationUs: 0,
        videos: [],
        undo: null,
        redo: null,
      }),
      tasks_snapshot: () => [
        {
          id: 1,
          kind: "proxy",
          subject: "entrevista.mp4",
          status: "queued",
          error: null,
          progress: null,
          stage: "",
          elapsedMs: 0,
          etaMs: null,
        },
      ],
      recent_projects: () => [],
      // The words of the media: none, it was never transcribed.
      transcript_view: () => ({ assetId: 1, model: null, words: [] }),
      // Subtitles off, no imported fonts.
      captions_view: () => ({
        assetId: 1,
        revision: 1,
        template: null,
        blocks: [],
        scene: null,
        width: 1920,
        height: 1080,
        frameRate: [30, 1],
        keptFrames: [],
      }),
      caption_fonts: () => [],
      // Drag and drop listener of the webview: returns the listener id.
      "plugin:event|listen": () => 0,
      // The voice chain: off.
      audio_view: () => ({
        assetId: 1,
        hasAudio: true,
        chain: null,
        targetLufs: null,
        preview: null,
      }),
      // No format, no zoom and no colour.
      frame_view: () => ({
        sourceWidth: 1920,
        sourceHeight: 1080,
        format: null,
        facesAvailable: false,
        effectiveAspect: null,
        outputWidth: 1920,
        outputHeight: 1080,
        formatUpscale: null,
        holds: [],
        zooms: [],
        windows: [],
        colour: null,
        colourTableUrl: null,
        colourTableSize: 65,
        missingLut: null,
      }),
      // No music and no overlays; the default ducking.
      tracks_view: () => ({
        assetId: 1,
        revision: 1,
        music: [],
        overlays: [],
        ducking: { enabled: true, depthDb: 15, attackMs: 250, releaseMs: 500 },
        regions: [],
        waitingForAnalysis: false,
        inOnedrive: false,
      }),
      // No sound effects.
      effects_view: () => ({
        assetId: 1,
        revision: 1,
        effects: [],
        marks: [],
        mode: "suggestions",
        intensity: "medium",
      }),
      edit_view: () => ({
        assetId: 1,
        revision: 0,
        operations: [],
        sourceDurationMs: 600_000,
        outputDurationMs: 600_000,
        undo: null,
        redo: null,
      }),
    };
    Object.assign(window, {
      __proxyProbe: probe,
      __TAURI_INTERNALS__: {
        metadata: {
          currentWindow: { label: "main" },
          currentWebview: { label: "main", windowLabel: "main" },
        },
        transformCallback: () => nextCallback++,
        unregisterCallback: () => undefined,
        invoke: (command: string, args: Record<string, unknown> = {}) => {
          const answer = answers[command];
          return answer === undefined
            ? Promise.reject(new Error(`command not simulated: ${command}`))
            : Promise.resolve(answer(args));
        },
      },
    });
  });

  await page.goto("/");
  await expect(page.getByText("Aceite", { exact: true })).toBeVisible();
  await expect(page.getByText("O vídeo aparece aqui quando o proxy ficar pronto.")).toBeVisible();

  const result = await page.evaluate(
    async ({ perSecond, seconds }) => {
      const probe = (
        window as unknown as {
          __proxyProbe: {
            send: ((event: unknown) => void) | null;
            longTasks: { start: number; duration: number }[];
          };
        }
      ).__proxyProbe;
      const send = probe.send;
      if (send === null) throw new Error("the page never subscribed to the events");
      const task = {
        id: 1,
        kind: "proxy",
        subject: "entrevista.mp4",
        error: null,
        stage: "encoding",
      };
      const started = performance.now();
      const total = perSecond * seconds;
      send({
        type: "task",
        payload: { ...task, status: "queued", progress: null, elapsedMs: 0, etaMs: null },
      });
      for (let index = 1; index <= total; index += 1) {
        await new Promise((resolve) => setTimeout(resolve, 1000 / perSecond));
        const elapsedMs = Math.round(performance.now() - started);
        const progress = index / total;
        send({
          type: "task",
          payload: {
            ...task,
            status: "running",
            progress,
            elapsedMs,
            etaMs: Math.round((elapsedMs / progress) * (1 - progress)),
          },
        });
      }
      // The last event is on screen only after React has rendered it.
      await new Promise((resolve) => setTimeout(resolve, 200));
      const shown = document.querySelector('[role="progressbar"]')?.getAttribute("aria-valuenow");
      send({
        type: "task",
        payload: { ...task, status: "succeeded", progress: 1, elapsedMs: 0, etaMs: null },
      });
      // Let the last render and the observer callbacks run.
      await new Promise((resolve) => setTimeout(resolve, 500));
      return {
        events: total + 2,
        seconds: (performance.now() - started) / 1000,
        lastProgress: shown,
        longTasks: probe.longTasks
          .filter((entry) => entry.start >= started)
          .map((entry) => entry.duration),
      };
    },
    { perSecond: EVENTS_PER_SECOND, seconds: SECONDS },
  );

  // Control: the same observer must report a task that does block the thread,
  // or "no long task" above would mean nothing.
  const controlMs = await page.evaluate(async () => {
    const probe = (
      window as unknown as { __proxyProbe: { longTasks: { start: number; duration: number }[] } }
    ).__proxyProbe;
    await new Promise((resolve) => setTimeout(resolve, 100));
    const started = performance.now();
    while (performance.now() - started < 120) {
      // Busy on purpose.
    }
    await new Promise((resolve) => setTimeout(resolve, 500));
    const seen = probe.longTasks.filter((entry) => entry.start >= started - 1);
    return Math.max(0, ...seen.map((entry) => entry.duration));
  });

  const report = process.env.PARECEREDIT_LONGTASK_REPORT;
  if (report !== undefined) writeFileSync(report, JSON.stringify({ ...result, controlMs }));

  // The events did reach the screen.
  expect(result.lastProgress).toBe("100");
  await expect(page.getByText("Concluída")).toBeVisible();
  expect(controlMs).toBeGreaterThanOrEqual(100);
  expect(result.longTasks).toEqual([]);
});
