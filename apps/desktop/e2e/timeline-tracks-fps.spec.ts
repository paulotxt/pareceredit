import { writeFileSync } from "node:fs";

import { expect, test } from "@playwright/test";

/** Length of the simulated project: two hours. */
const DURATION_MS = 2 * 60 * 60 * 1000;
/** One cut every 2.4 s: 3000 cuts. */
const CUTS = 3000;
const SECONDS = 5;

// A large window on a display scaled to 150%: more pixels to draw per frame
// than the default size of the app.
test.use({ viewport: { width: 1920, height: 1080 }, deviceScaleFactor: 1.5 });

/**
 * Criterion S8-A3: the timeline with its six tracks runs at 60 frames per
 * second on a project of two hours (docs/adr/0019-decisoes-da-sprint-8.md,
 * item 21: the rule of S2-A7). Besides the 3000 cuts and the waveform of
 * S2-A7, the simulated project has a ducking region every 8 s (900), 2400
 * subtitle blocks, 480 effects, 120 overlays on two layers and 30 pieces
 * of music. The test zooms and scrolls on every frame and measures the
 * time between animation frames.
 */
test("the six tracks of a two hour project run at 60 fps", async ({ page }) => {
  await page.addInitScript(
    ({ durationMs, cuts }) => {
      // A sprite of 240 thumbnails, one per 30 s, painted here.
      const sheet = document.createElement("canvas");
      sheet.width = 12 * 160;
      sheet.height = 20 * 90;
      const paint = sheet.getContext("2d");
      for (let tile = 0; tile < 240 && paint !== null; tile += 1) {
        paint.fillStyle = `hsl(${(tile * 37) % 360} 45% ${30 + (tile % 5) * 6}%)`;
        paint.fillRect((tile % 12) * 160, Math.floor(tile / 12) * 90, 160, 90);
      }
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
        sprite: {
          url: sheet.toDataURL("image/png"),
          columns: 12,
          rows: 20,
          tileWidth: 160,
          tileHeight: 90,
          intervalMs: 30_000,
          count: 240,
        },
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
        // No sequence of several videos.
        sequence_view: () => ({
          revision: 1,
          clips: [],
          durationUs: 0,
          videos: [],
          undo: null,
          redo: null,
        }),
        tasks_snapshot: () => [],
        // The words of the media: none, it was never transcribed.
        transcript_view: () => ({ assetId: 1, model: null, words: [] }),
        // 2400 subtitle blocks, one every 3 s; the scene is not drawn here.
        captions_view: () => ({
          assetId: 1,
          revision: 1,
          template: null,
          blocks: Array.from({ length: 2400 }, (_, index) => ({
            key: index + 1,
            pinned: index % 10 === 0 ? 50_000 + index : null,
            startMs: index * 2000,
            endMs: index * 2000 + 1800,
            lines: [
              [
                { id: index * 3 + 1, text: "uma" },
                { id: index * 3 + 2, text: "frase" },
                { id: index * 3 + 3, text: "dita" },
              ],
            ],
            style: null,
            hidden: index % 50 === 0,
          })),
          scene: null,
          width: 1920,
          height: 1080,
          frameRate: [30, 1],
          keptFrames: [],
        }),
        caption_fonts: () => [],
        recent_projects: () => [],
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
        // 30 pieces of music of 4 min at 120 BPM, a ducking region every 8 s, and 120
        // overlays on two layers (a B-roll each minute, a logo each 2 min).
        tracks_view: () => ({
          assetId: 1,
          revision: 1,
          music: Array.from({ length: 30 }, (_, index) => ({
            id: 20_000 + index,
            startMs: index * 160_000,
            endMs: index * 160_000 + 150_000,
            trimMs: 0,
            fileMs: 240_000,
            volumeDb: -12,
            fadeInMs: 500,
            fadeOutMs: 2000,
            ducked: true,
            name: `trilha ${index + 1}.mp3`,
            path: `C:\\músicas\\trilha ${index + 1}.mp3`,
            missing: false,
            url: `http://music/${index}`,
            beatsMs: Array.from({ length: 300 }, (_, beat) => index * 160_000 + beat * 500),
            bpm: 120,
          })),
          overlays: Array.from({ length: 120 }, (_, index) => {
            const logo = index % 2 === 1;
            return {
              id: 30_000 + index,
              startMs: index * 40_000,
              endMs: index * 40_000 + (logo ? 20_000 : 6000),
              trimMs: 0,
              fileMs: logo ? 0 : 30_000,
              image: logo,
              x: logo ? 0.88 : 0.5,
              y: logo ? 0.12 : 0.5,
              width: logo ? 0.18 : 1,
              opacity: 1,
              layer: logo ? 1 : 0,
              aspect: logo ? 1 : 0.5625,
              name: logo ? "logo.png" : `b-roll ${index}.mp4`,
              path: logo ? "C:\\marca\\logo.png" : `C:\\b-roll\\${index}.mp4`,
              // Missing: the page asks for no file while it is measured.
              missing: true,
              url: `http://overlay/${index}`,
            };
          }),
          ducking: { enabled: true, depthDb: 15, attackMs: 250, releaseMs: 500 },
          regions: Array.from({ length: 900 }, (_, index) => ({
            sourceAtUs: index * 8_000_000 + 1_000_000,
            attackStartMs: index * 8000 + 750,
            speechStartMs: index * 8000 + 1000,
            speechEndMs: index * 8000 + 5000,
            releaseEndMs: index * 8000 + 5500,
            depthDb: index % 7 === 0 ? 24 : 15,
            adjusted: index % 7 === 0,
          })),
          waitingForAnalysis: false,
          inOnedrive: false,
        }),
        // Four sound effects a minute over the two hours, on their own track.
        effects_view: () => ({
          assetId: 1,
          revision: 1,
          effects: Array.from({ length: 480 }, (_, index) => ({
            id: 10_000 + index,
            state: index % 3 === 0 ? "suggested" : "accepted",
            manual: false,
            sound: "whoosh-1",
            startMs: index * 15_000,
            sourceMs: index * 15_000,
            lengthMs: 600,
            trimStartMs: 0,
            offsetMs: 0,
            volumeDb: 0,
            enabled: true,
            missing: false,
            cause: "scene",
            wordId: null,
            url: null,
          })),
          marks: [],
          mode: "suggestions",
          intensity: "medium",
        }),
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
  // Measured on the source, as before the edited mode (ADR 0024, item 20).
  await page.getByRole("button", { name: "Ver a fonte" }).click();
  // The six tracks have what the project has.
  await expect(canvas).toHaveAttribute(
    "aria-description",
    "30 músicas, 120 sobreposições, 480 efeitos, 2400 blocos de legenda",
  );
  // No error notice: every command the page needed was answered.
  await expect(page.getByRole("alert")).toHaveCount(0);

  const result = await page.evaluate(async (seconds) => {
    const element = document.querySelector<HTMLCanvasElement>('canvas[role="img"]');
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
          // The wheel scrolls and Ctrl + wheel zooms (ADR 0024, item 11).
          ctrlKey: !shiftKey,
          bubbles: true,
          cancelable: true,
        }),
      );
    };
    const nextFrame = (): Promise<number> =>
      new Promise((resolve) => requestAnimationFrame(resolve));

    await new Promise((resolve) => setTimeout(resolve, 500));

    // On every frame: zoom in around a moving point for the first part,
    // then scroll back and forth, then zoom out. The canvas is not read
    // while frames are timed: reading it back is something the app never does.
    const frames: number[] = [];
    const started = performance.now();
    let previous = await nextFrame();
    let index = 0;
    while (performance.now() - started < seconds * 1000) {
      const phase = (performance.now() - started) / (seconds * 1000);
      if (phase < 0.4) wheel(-100, box.width * (0.2 + 0.6 * phase), false);
      else if (phase < 0.8) wheel(index % 120 < 60 ? 180 : -180, box.width / 2, true);
      else wheel(100, box.width / 2, false);
      const now = await nextFrame();
      frames.push(now - previous);
      previous = now;
      index += 1;
    }
    const elapsed = performance.now() - started;

    // After the timing: the whole media is back on screen and was drawn, and
    // zooming in changes the picture.
    for (let notch = 0; notch < 40; notch += 1) wheel(100, box.width / 2, false);
    await new Promise((resolve) => setTimeout(resolve, 400));
    const whole = { drawn: drawn(), signature: signature() };
    for (let notch = 0; notch < 12; notch += 1) wheel(-100, box.width / 2, false);
    await new Promise((resolve) => setTimeout(resolve, 400));
    const zoomed = signature();
    const probe = (window as unknown as { __timelineProbe: { waveformRequests: number } })
      .__timelineProbe;
    const sorted = [...frames].sort((a, b) => a - b);
    return {
      frames: frames.length,
      seconds: elapsed / 1000,
      fps: (frames.length * 1000) / frames.reduce((sum, value) => sum + value, 0),
      medianMs: sorted[Math.floor(sorted.length / 2)] ?? 0,
      p95Ms: sorted[Math.floor(sorted.length * 0.95)] ?? 0,
      worstMs: sorted[sorted.length - 1] ?? 0,
      slowFrames: frames.filter((value) => value > 25).length,
      drawnAtStart: whole.drawn,
      pictureChanged: zoomed !== whole.signature,
      waveformRequests: probe.waveformRequests,
      canvasWidth: element.width,
    };
  }, SECONDS);

  // A picture of the result, for the sprint report, when asked for.
  const picture = process.env.PARECEREDIT_TRACKS_PICTURE;
  if (picture !== undefined) {
    await page.mouse.move(400, 300);
    await page.screenshot({ path: picture });
  }

  const report = process.env.PARECEREDIT_TRACKS_REPORT;
  if (report !== undefined) writeFileSync(report, JSON.stringify(result));

  // The timeline did draw (ruler, waveform, cuts) and reacted to the input.
  expect(result.drawnAtStart).toBeGreaterThan(result.canvasWidth * 4);
  expect(result.pictureChanged).toBe(true);
  expect(result.waveformRequests).toBeGreaterThan(1);
  // 60 fps: the display refresh sets the ceiling. 58 leaves room for the
  // system to stumble on a few of the 300 frames, not for a slow timeline.
  expect(result.fps).toBeGreaterThanOrEqual(58);
  // Fewer than 5 frames in 100 took more than one and a half refreshes.
  expect(result.slowFrames).toBeLessThanOrEqual(Math.ceil(result.frames * 0.05));
});
