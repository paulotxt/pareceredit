import { expect, test, type Page } from "@playwright/test";

import { fitView, timeAt, xAt, zoomAt } from "../src/features/timeline/timelineModel";

const DURATION_MS = 60_000;
/** The zoom step of one wheel notch, as in `Timeline.tsx`. */
const ZOOM_STEP = 1.25;

/**
 * A project of one minute with three accepted cuts, on a simulated Rust
 * side that records the adjustments it is asked for.
 */
async function open(page: Page, spriteUrl: string | null = null): Promise<void> {
  await page.addInitScript(
    ({ durationMs, spriteUrl }) => {
      const asset = {
        id: 1,
        fileName: "um minuto.mp4",
        originalPath: "C:\\vídeos\\um minuto.mp4",
        missing: false,
        sizeKib: 20_480,
        durationMs,
        container: "mp4",
        videoCodec: "h264",
        width: 1280,
        height: 720,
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
        sprite:
          spriteUrl === null
            ? null
            : {
                url: spriteUrl,
                columns: 4,
                rows: 3,
                tileWidth: 160,
                tileHeight: 90,
                intervalMs: 5000,
                count: 12,
              },
        analysed: true,
      };
      const operations = [
        [10_000, 12_000],
        [30_000, 31_000],
        [50_000, 51_000],
      ].map(([startMs, endMs], index) => ({
        id: index + 1,
        kind: "cut",
        startMs,
        endMs,
        state: "accepted",
        manual: false,
        confidence: 90,
        gainCdb: null,
      }));
      const view = () => ({
        assetId: 1,
        revision: 1,
        operations,
        sourceDurationMs: durationMs,
        outputDurationMs: durationMs - 4000,
        undo: null,
        redo: null,
      });
      const calls: Record<string, number>[] = [];
      let nextCallback = 1;
      const answers: Record<string, (args: Record<string, number>) => unknown> = {
        app_info: () => ({ name: "ParecerEdit", version: "0.0.0" }),
        probe_request: () => ({ kind: "none" }),
        subscribe: () => null,
        current_project: () => ({
          id: "p1",
          name: "Um minuto",
          path: "C:\\p\\um-minuto.autoedit",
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
        edit_view: view,
        waveform_window: ({ startMs = 0 }) => ({ peaksPerKilosecond: 1000, startMs, peaks: [] }),
        // Like the real command: the operation becomes the user's own.
        adjust_operation: (args) => {
          calls.push(args);
          const operation = operations.find((candidate) => candidate.id === args.operationId);
          if (operation !== undefined) {
            Object.assign(operation, { startMs: args.startMs, endMs: args.endMs, manual: true });
          }
          return view();
        },
      };
      Object.assign(window, {
        __adjustments: calls,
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
    { durationMs: DURATION_MS, spriteUrl },
  );
  await page.goto("/");
  await expect(page.getByRole("img", { name: /Linha do tempo de um minuto\.mp4/ })).toBeVisible();
  await expect(page.getByRole("img", { name: /3 cortes aceitos/ })).toBeVisible();
  // These tests are about the source, with the cuts over it (ADR 0024, item 1).
  await page.getByRole("button", { name: "Ver a fonte" }).click();
}

const adjustments = (page: Page): Promise<Record<string, number>[]> =>
  page.evaluate(
    () => (window as unknown as { __adjustments: Record<string, number>[] }).__adjustments,
  );

/** Colour of one pixel of the canvas, at a position in CSS pixels. */
const pixel = (page: Page, x: number, y: number): Promise<number[]> =>
  page.evaluate(
    (at) => {
      const canvas = document.querySelector<HTMLCanvasElement>('canvas[role="img"]');
      const context = canvas?.getContext("2d");
      if (canvas === null || context === null || context === undefined) return [];
      const ratio = canvas.width / canvas.clientWidth;
      const data = context.getImageData(Math.round(at.x * ratio), Math.round(at.y * ratio), 1, 1);
      return Array.from(data.data);
    },
    { x, y },
  );

test("dragging the edge of a cut adjusts it where the view was left", async ({ page }) => {
  await open(page);
  const canvas = page.locator("canvas");
  const box = await canvas.boundingBox();
  if (box === null) throw new Error("the canvas has no box");
  const middle = { x: box.x + box.width / 2, y: box.y + box.height / 2 };

  // Zoom in six notches around the middle (30 s), with the playhead far
  // away at zero. The same steps on the model give the view to expect.
  await page.mouse.move(middle.x, middle.y);
  let view = fitView(DURATION_MS, box.width);
  for (let notch = 0; notch < 6; notch += 1) {
    // Ctrl + wheel zooms (ADR 0024, item 11).
    await page.evaluate(({ x, y }) => {
      document.querySelector('canvas[role="img"]')?.dispatchEvent(
        new WheelEvent("wheel", {
          deltaY: -100,
          clientX: x,
          clientY: y,
          ctrlKey: true,
          bubbles: true,
          cancelable: true,
        }),
      );
    }, middle);
    view = zoomAt(view, 1 / ZOOM_STEP, box.width / 2, DURATION_MS, box.width);
  }
  // Several frames go by: the view must stay where the user put it, not
  // jump back to the playhead.
  await page.waitForTimeout(300);
  expect(view.startMs).toBeGreaterThan(20_000);

  // The end of the second cut (31 s) is on screen; drag it 50 pixels later.
  const edgeX = Math.round(xAt(view, 31_000));
  expect(edgeX).toBeGreaterThan(0);
  expect(edgeX).toBeLessThan(box.width - 60);
  await page.mouse.move(box.x + edgeX, middle.y);
  await page.mouse.down();
  await page.mouse.move(box.x + edgeX + 25, middle.y, { steps: 5 });
  await page.mouse.move(box.x + edgeX + 50, middle.y, { steps: 5 });
  await page.mouse.up();

  const calls = await adjustments(page);
  expect(calls).toHaveLength(1);
  expect(calls[0]).toMatchObject({ assetId: 1, operationId: 2, startMs: 30_000 });
  const expectedEnd = timeAt(view, edgeX + 50);
  expect(Math.abs((calls[0]?.endMs ?? 0) - expectedEnd)).toBeLessThanOrEqual(2);
  // The description of the timeline follows the edit.
  await expect(page.getByRole("img", { name: /3 cortes aceitos/ })).toBeVisible();

  // A press away from any edge adjusts nothing.
  await page.mouse.click(box.x + 20, middle.y);
  expect(await adjustments(page)).toHaveLength(1);
});

test("clicking the timeline moves the playhead there", async ({ page }) => {
  await open(page);
  const canvas = page.locator("canvas");
  const box = await canvas.boundingBox();
  if (box === null) throw new Error("the canvas has no box");

  // 200 pixels in, on the ruler: nothing but background before the click.
  const foreground = [231, 233, 238];
  const isForeground = (colour: number[]): boolean =>
    colour.length >= 3 &&
    foreground.every((value, index) => Math.abs((colour[index] ?? 0) - value) <= 8);
  expect(isForeground(await pixel(page, 200, 14))).toBe(false);

  await page.mouse.click(box.x + 200, box.y + box.height / 2);
  await page.waitForTimeout(150);
  expect(isForeground(await pixel(page, 200, 14))).toBe(true);
  // The line is at the click only: 30 pixels to the side it is not there.
  expect(isForeground(await pixel(page, 230, 14))).toBe(false);
  expect(await adjustments(page)).toHaveLength(0);
});

test("thumbnails that fail to load do not stop the timeline", async ({ page }) => {
  // The address answers 404: the image ends up broken.
  await open(page, "/miniaturas-que-nao-existem.jpg");
  const canvas = page.locator("canvas");
  const box = await canvas.boundingBox();
  if (box === null) throw new Error("the canvas has no box");
  await page.waitForTimeout(300);

  // The timeline keeps drawing: a click still moves the playhead.
  const foreground = [231, 233, 238];
  const isForeground = (colour: number[]): boolean =>
    colour.length >= 3 &&
    foreground.every((value, index) => Math.abs((colour[index] ?? 0) - value) <= 8);
  // Click at 20 s, far from the edges of every cut: a fixed pixel lands on
  // an edge whenever the side panel changes the width of the timeline, and a
  // press on an edge grabs it instead of moving the playhead.
  const clickX = Math.round(xAt(fitView(DURATION_MS, box.width), 20_000));
  await page.mouse.click(box.x + clickX, box.y + box.height / 2);
  await page.waitForTimeout(150);
  expect(isForeground(await pixel(page, clickX, 14))).toBe(true);
});
