import { writeFileSync } from "node:fs";

import { expect, test } from "@playwright/test";

/** Length of the simulated project: two hours. */
const DURATION_MS = 2 * 60 * 60 * 1000;
/** One cut every 2.4 s: 3000 cuts. */
const CUTS = 3000;
const SECONDS = 5;

/**
 * Criterion S2-A7: the timeline runs at 60 frames per second on a project
 * of two hours. The Rust side is simulated: an analysed asset of two hours,
 * 3000 cuts and a waveform computed on demand for the stretch asked for.
 * The test zooms and scrolls on every frame and measures the time between
 * animation frames.
 */
test("the timeline of a two hour project runs at 60 fps", async ({ page }) => {
  await page.addInitScript(
    ({ durationMs, cuts }) => {
      const asset = {
        id: 1,
        fileName: "aula de duas horas.mp4",
        originalPath: "C:\\vídeos\\aula de duas horas.mp4",
        missing: false,
        sizeKib: 4_194_304,
        durationMs,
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
        analysed: true,
      };
      const operations = Array.from({ length: cuts }, (_, index) => ({
        id: index + 1,
        kind: "cut",
        startMs: index * 2400 + 1500,
        endMs: index * 2400 + 2300,
        state: index % 3 === 0 ? "suggested" : "accepted",
        manual: false,
        confidence: 90,
        gainCdb: null,
      }));
      const probe = { waveformRequests: 0 };
      let nextCallback = 1;
      const answers: Record<string, (args: Record<string, number>) => unknown> = {
        app_info: () => ({ name: "ParecerEdit", version: "0.0.0" }),
        probe_request: () => ({ kind: "none" }),
        subscribe: () => null,
        current_project: () => ({
          id: "p1",
          name: "Duas horas",
          path: "C:\\p\\duas-horas.autoedit",
          assets: [asset],
        }),
        tasks_snapshot: () => [],
        recent_projects: () => [],
        "plugin:event|listen": () => 0,
        edit_view: () => ({
          assetId: 1,
          revision: 1,
          operations,
          sourceDurationMs: durationMs,
          outputDurationMs: durationMs - 2000 * 800,
          undo: "cuts.accept_all",
          redo: null,
        }),
        // About one pair per pixel for the stretch asked for, like the real command.
        waveform_window: ({ startMs = 0, endMs = 0, pixels = 1 }) => {
          probe.waveformRequests += 1;
          const pairs = Math.max(1, Math.min(8192, pixels));
          const peaks = new Array<number>(pairs * 2);
          const span = Math.max(1, endMs - startMs);
          for (let index = 0; index < pairs; index += 1) {
            const ms = startMs + (index / pairs) * span;
            // Bursts of "speech" between the cuts.
            const loud = ms % 2400 < 1500 ? 1 : 0.05;
            const level = Math.round(20_000 * loud * (0.6 + 0.4 * Math.sin(ms / 37)));
            peaks[index * 2] = -level;
            peaks[index * 2 + 1] = level;
          }
          return { peaksPerKilosecond: Math.round((pairs / span) * 1e6), startMs, peaks };
        },
      };
      Object.assign(window, {
        __timelineProbe: probe,
        __TAURI_INTERNALS__: {
          metadata: {
            currentWindow: { label: "main" },
            currentWebview: { label: "main", windowLabel: "main" },
          },
          transformCallback: () => nextCallback++,
          unregisterCallback: () => undefined,
          invoke: (command: string, args: Record<string, number> = {}) => {
            const answer = answers[command];
            return answer === undefined
              ? Promise.reject(new Error(`command not simulated: ${command}`))
              : Promise.resolve(answer(args));
          },
        },
      });
    },
    { durationMs: DURATION_MS, cuts: CUTS },
  );

  await page.goto("/");
  const canvas = page.getByRole("img", { name: /Linha do tempo de aula de duas horas\.mp4/ });
  await expect(canvas).toBeVisible();
  await expect(canvas).toHaveAccessibleName(/2000 cortes aceitos, 1000 sugestões/);
  // No error notice: every command the page needed was answered.
  await expect(page.getByRole("alert")).toHaveCount(0);

  const result = await page.evaluate(async (seconds) => {
    const element = document.querySelector("canvas");
    if (element === null) throw new Error("there is no canvas");
    const box = element.getBoundingClientRect();
    /** Number of pixels of the canvas that are not the plain background. */
    const drawn = (): number => {
      const context = element.getContext("2d");
      if (context === null) return 0;
      const { data } = context.getImageData(0, 0, element.width, element.height);
      const background = [data[0], data[1], data[2]];
      let count = 0;
      for (let index = 0; index < data.length; index += 4) {
        if (
          data[index] !== background[0] ||
          data[index + 1] !== background[1] ||
          data[index + 2] !== background[2]
        ) {
          count += 1;
        }
      }
      return count;
    };
    const signature = (): string => {
      const context = element.getContext("2d");
      if (context === null) return "";
      const { data } = context.getImageData(0, Math.floor(element.height / 2), element.width, 1);
      return Array.from(data.filter((_, index) => index % 16 === 0)).join(",");
    };
    const wheel = (deltaY: number, x: number, shiftKey: boolean): void => {
      element.dispatchEvent(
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

    await new Promise((resolve) => setTimeout(resolve, 500));
    const whole = { drawn: drawn(), signature: signature() };

    // On every frame: zoom in around a moving point for the first half,
    // then scroll back and forth and zoom out.
    const frames: number[] = [];
    // The picture half-way through, zoomed in: must differ from the whole.
    let midway = "";
    const started = performance.now();
    let previous = await nextFrame();
    let index = 0;
    while (performance.now() - started < seconds * 1000) {
      const phase = (performance.now() - started) / (seconds * 1000);
      if (phase < 0.4) wheel(-100, box.width * (0.2 + 0.6 * phase), false);
      else if (phase < 0.8) wheel(index % 120 < 60 ? 180 : -180, box.width / 2, true);
      else wheel(100, box.width / 2, false);
      const now = await nextFrame();
      if (midway === "" && phase >= 0.5) midway = signature();
      frames.push(now - previous);
      previous = now;
      index += 1;
    }
    await new Promise((resolve) => setTimeout(resolve, 400));
    const probe = (window as unknown as { __timelineProbe: { waveformRequests: number } })
      .__timelineProbe;
    const sorted = [...frames].sort((a, b) => a - b);
    return {
      frames: frames.length,
      seconds: (performance.now() - started) / 1000,
      fps: (frames.length * 1000) / frames.reduce((sum, value) => sum + value, 0),
      medianMs: sorted[Math.floor(sorted.length / 2)] ?? 0,
      p95Ms: sorted[Math.floor(sorted.length * 0.95)] ?? 0,
      worstMs: sorted[sorted.length - 1] ?? 0,
      slowFrames: frames.filter((value) => value > 25).length,
      drawnAtStart: whole.drawn,
      pictureChanged: midway !== "" && midway !== whole.signature,
      waveformRequests: probe.waveformRequests,
      canvasWidth: element.width,
    };
  }, SECONDS);

  // A picture of the result, for the sprint report, when asked for.
  const picture = process.env.PARECEREDIT_TIMELINE_PICTURE;
  if (picture !== undefined) {
    await page.mouse.move(400, 300);
    await page.screenshot({ path: picture });
  }

  const report = process.env.PARECEREDIT_TIMELINE_REPORT;
  if (report !== undefined) writeFileSync(report, JSON.stringify(result));

  // The timeline did draw (ruler, waveform, cuts) and reacted to the input.
  expect(result.drawnAtStart).toBeGreaterThan(result.canvasWidth * 4);
  expect(result.pictureChanged).toBe(true);
  expect(result.waveformRequests).toBeGreaterThan(1);
  // 60 fps: the display refresh sets the ceiling, so 55 allows for jitter.
  expect(result.fps).toBeGreaterThanOrEqual(55);
  // Fewer than 5 frames in 100 took more than one and a half refreshes.
  expect(result.slowFrames).toBeLessThanOrEqual(Math.ceil(result.frames * 0.05));
});
