import { expect, test, type Page } from "@playwright/test";

import { fitView, xAt, type TimelineView } from "../src/features/timeline/timelineModel";

const DURATION_MS = 60_000;

/** One command the simulated Rust side was asked for, with its arguments. */
interface Call {
  command: string;
  args: Record<string, number>;
}

/**
 * Criterion S12-A2 (ADR 0024, item 19): on the timeline in its edited mode,
 * splitting, deleting a clip with ripple, trimming both edges of a clip and
 * undoing each send the commands expected, and the drawing follows.
 *
 * The simulated Rust side holds a minute of video with two accepted cuts,
 * 10–12 s and 30–35 s, so the edited video is 53 s of three clips: A (0–10
 * s), B (12–30 s, edited 10–28 s) and C (35–60 s, edited 28–53 s). It keeps
 * an undo stack as the real one does, and records every edit command.
 */
async function open(page: Page): Promise<void> {
  await page.addInitScript(
    ({ durationMs }) => {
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
        sprite: null,
        analysed: true,
      };
      type Operation = {
        id: number;
        kind: string;
        startMs: number;
        endMs: number;
        state: string;
        manual: boolean;
        confidence: number | null;
        gainCdb: number | null;
      };
      let operations: Operation[] = [
        [10_000, 12_000],
        [30_000, 35_000],
      ].map(([startMs, endMs], index) => ({
        id: index + 1,
        kind: "cut",
        startMs: startMs ?? 0,
        endMs: endMs ?? 0,
        state: "accepted",
        manual: false,
        confidence: 90,
        gainCdb: null,
      }));
      const undo: Operation[][] = [];
      let revision = 1;
      const view = () => ({
        assetId: 1,
        revision,
        operations: operations.map((operation) => ({ ...operation })),
        sourceDurationMs: durationMs,
        outputDurationMs: durationMs,
        undo: undo.length > 0 ? { label: "cuts.adjust" } : null,
        redo: null,
      });
      /** An edit: the state before it goes on the undo stack. */
      const edit = (change: () => void) => {
        undo.push(operations.map((operation) => ({ ...operation })));
        change();
        revision += 1;
        operations.sort((a, b) => a.startMs - b.startMs);
        return view();
      };
      const calls: { command: string; args: Record<string, number> }[] = [];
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
        adjust_operation: (args) =>
          edit(() => {
            const operation = operations.find((candidate) => candidate.id === args.operationId);
            if (operation !== undefined) {
              Object.assign(operation, { startMs: args.startMs, endMs: args.endMs, manual: true });
            }
          }),
        cut_range: (args) =>
          edit(() => {
            operations.push({
              id: 100 + operations.length,
              kind: "cut",
              startMs: args.startMs ?? 0,
              endMs: args.endMs ?? 0,
              state: "accepted",
              manual: true,
              confidence: null,
              gainCdb: null,
            });
          }),
        undo: () => {
          const before = undo.pop();
          if (before !== undefined) operations = before;
          revision += 1;
          return view();
        },
      };
      const edits = new Set(["adjust_operation", "cut_range", "undo", "redo"]);
      Object.assign(window, {
        __calls: calls,
        __TAURI_INTERNALS__: {
          metadata: {
            currentWindow: { label: "main" },
            currentWebview: { label: "main", windowLabel: "main" },
          },
          transformCallback: () => nextCallback++,
          unregisterCallback: () => undefined,
          invoke: (command: string, args: Record<string, number> = {}) => {
            if (edits.has(command)) calls.push({ command, args: { ...args } });
            const answer = answers[command];
            return answer === undefined
              ? Promise.reject(new Error(`command not simulated: ${command}`))
              : Promise.resolve(answer(args));
          },
        },
      });
    },
    { durationMs: DURATION_MS },
  );
  await page.goto("/");
  await expect(page.getByRole("img", { name: /Linha do tempo de um minuto\.mp4/ })).toBeVisible();
  await expect(page.getByRole("img", { name: /2 cortes aceitos/ })).toBeVisible();
  // The edited mode is the one the timeline opens in.
  await expect(page.getByRole("button", { name: "Ver a fonte" })).toHaveAttribute(
    "aria-pressed",
    "false",
  );
}

const calls = (page: Page): Promise<Call[]> =>
  page.evaluate(() => (window as unknown as { __calls: Call[] }).__calls);

/** Colour of one pixel of the timeline, at a position in CSS pixels of its canvas. */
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

/** The red of a closed cut (`--color-danger`), drawn at 90 % over the surface. */
const isSeam = (colour: number[]): boolean =>
  (colour[0] ?? 0) > 200 && (colour[1] ?? 255) < 110 && (colour[2] ?? 255) < 110;

/**
 * Waits until the red of a closed cut is drawn at every edited time of
 * `seams` and at none of `gone`, on the whole video of `lengthMs`: the
 * drawing after an edit or an undo. Times of `gone` must be away from any
 * seam that stays.
 */
async function expectSeams(
  page: Page,
  { box, videoY }: Timeline,
  lengthMs: number,
  seams: number[],
  gone: number[],
): Promise<void> {
  const view = fitView(lengthMs, box.width);
  const red = async (ms: number): Promise<boolean> =>
    isSeam(await pixel(page, xAt(view, ms), videoY));
  await expect
    .poll(async () => ({
      shown: await Promise.all(seams.map(red)),
      hidden: await Promise.all(gone.map(red)),
    }))
    .toEqual({ shown: seams.map(() => true), hidden: gone.map(() => false) });
}

const clipCount = (page: Page, clips: number) =>
  expect(page.getByRole("img", { name: new RegExp(`, ${clips} clipes no vídeo editado`) }));

interface Timeline {
  box: { x: number; y: number; width: number; height: number };
  /** Page coordinates of an edited time, on the video lane. */
  at: (view: TimelineView, editedMs: number, dx?: number) => { x: number; y: number };
  /** Height inside the canvas where the video lane is. */
  videoY: number;
}

async function timeline(page: Page): Promise<Timeline> {
  const box = await page.locator('canvas[role="img"]').boundingBox();
  if (box === null) throw new Error("the timeline has no box");
  // Below the ruler (18 px), in the video lane, which takes what the
  // others leave.
  const videoY = 40;
  return {
    box,
    videoY,
    at: (view, editedMs, dx = 0) => ({ x: box.x + xAt(view, editedMs) + dx, y: box.y + videoY }),
  };
}

test("splitting at the playhead and deleting a clip cuts its stretch, and undo brings it back", async ({
  page,
}) => {
  await open(page);
  const lane = await timeline(page);
  const { box, at } = lane;
  const view = fitView(53_000, box.width);
  await clipCount(page, 3).toBeVisible();
  await expectSeams(page, lane, 53_000, [10_000, 28_000], []);

  // A click on clip B at 18 s of the edited video selects it and puts the
  // playhead at 20 s of the source; S splits B there.
  const split = at(view, 18_000);
  await page.mouse.click(split.x, split.y);
  await page.keyboard.press("s");
  await clipCount(page, 4).toBeVisible();

  // A click on the right half of B (23 s edited, 25 s of the source) picks
  // the clip that goes from the split to the cut; Delete deletes it.
  const right = at(view, 23_000);
  await page.mouse.click(right.x, right.y);
  await page.keyboard.press("Delete");
  await expect(page.getByRole("img", { name: /3 cortes aceitos/ })).toBeVisible();
  // The clip deleted goes from the split to the cut: the split is where
  // the click put the playhead, 20 s of the source within a pixel.
  const [cut] = await calls(page);
  expect(await calls(page)).toHaveLength(1);
  expect(cut).toMatchObject({ command: "cut_range", args: { assetId: 1, endMs: 30_000 } });
  expect(Math.abs((cut?.args.startMs ?? 0) - 20_000)).toBeLessThanOrEqual(view.msPerPixel);

  // The edited video is now 43 s and still fits the width: A, the left half
  // of B (10–18 s) and C (18–43 s); the seams are at 10 s and 18 s of 43.
  await clipCount(page, 3).toBeVisible();
  // The second seam is where the cut starts: 20 s of the source within a
  // pixel, 8 s after the start of B in the edited video.
  const seam = 10_000 + ((cut?.args.startMs ?? 0) - 12_000);
  // The playhead, left inside the deleted clip, now sits on that seam: a
  // click on the ruler at 5 s takes it away, selecting nothing, so the red
  // can be seen.
  await page.mouse.click(box.x + xAt(fitView(43_000, box.width), 5_000), box.y + 9);
  await expectSeams(page, lane, 43_000, [10_000, seam], [28_000 * (43 / 53)]);

  // Ctrl+Z asks for the undo: the cut is gone again, the video is 53 s and
  // the seams are back where they were. The split was before the cut and
  // stays.
  await page.keyboard.press("Control+z");
  await expect(page.getByRole("img", { name: /2 cortes aceitos/ })).toBeVisible();
  expect((await calls(page)).at(-1)).toEqual({ command: "undo", args: { assetId: 1 } });
  await clipCount(page, 4).toBeVisible();
  await expectSeams(page, lane, 53_000, [10_000, 28_000], [18_000]);
});

test("undo and redo take a split, and a join, before the project, while one is the last thing done", async ({
  page,
}) => {
  await open(page);
  const lane = await timeline(page);
  const { box, at } = lane;
  const view = fitView(53_000, box.width);

  // S splits B at 20 s of the source; Ctrl+Z takes the split back and
  // Ctrl+Shift+Z puts it back, and neither goes to the Rust side.
  const inB = at(view, 18_000);
  await page.mouse.click(inB.x, inB.y);
  await page.keyboard.press("s");
  await clipCount(page, 4).toBeVisible();
  await page.keyboard.press("Control+z");
  await clipCount(page, 3).toBeVisible();
  await page.keyboard.press("Control+Shift+z");
  await clipCount(page, 4).toBeVisible();
  expect(await calls(page)).toEqual([]);

  // The menu of the left half of B joins it to the right half; Ctrl+Z
  // splits it again, still without the Rust side.
  const leftOfB = at(view, 14_000);
  await page.mouse.click(leftOfB.x, leftOfB.y, { button: "right" });
  const menu = page.getByRole("menu", { name: "Ações da linha do tempo" });
  await menu.getByRole("menuitem", { name: /Juntar/ }).click();
  await expect(menu).toBeHidden();
  await clipCount(page, 3).toBeVisible();
  await page.keyboard.press("Control+z");
  await clipCount(page, 4).toBeVisible();
  expect(await calls(page)).toEqual([]);

  // A cut after the split: Ctrl+Z now undoes the cut, and the split stays.
  const inC = at(view, 40_000);
  await page.mouse.click(inC.x, inC.y);
  await page.keyboard.press("Delete");
  await expect(page.getByRole("img", { name: /3 cortes aceitos/ })).toBeVisible();
  await page.keyboard.press("Control+z");
  await expect(page.getByRole("img", { name: /2 cortes aceitos/ })).toBeVisible();
  await clipCount(page, 4).toBeVisible();
  expect((await calls(page)).map((call) => call.command)).toEqual(["cut_range", "undo"]);
});

test("deleting a selected clip closes the gap, from the key and from the menu", async ({
  page,
}) => {
  await open(page);
  const lane = await timeline(page);
  const { box, at } = lane;
  const view = fitView(53_000, box.width);

  // Clip C: 35–60 s of the source, 28–53 s edited. Once deleted, the video
  // is A and B, 28 s, and the seam between them is at 10 s of 28.
  const clipC = at(view, 40_000);
  await page.mouse.click(clipC.x, clipC.y);
  await page.keyboard.press("Delete");
  await expect(page.getByRole("img", { name: /3 cortes aceitos/ })).toBeVisible();
  await expectSeams(page, lane, 28_000, [10_000], [10_000 * (28 / 53)]);
  await page.keyboard.press("Control+z");
  await expect(page.getByRole("img", { name: /2 cortes aceitos/ })).toBeVisible();
  await expectSeams(page, lane, 53_000, [10_000, 28_000], [10_000 * (53 / 28)]);

  // The same from the menu of the right button, on clip A. The video is B
  // and C, 43 s, with the seam at 18 s of 43.
  const clipA = at(view, 5_000);
  await page.mouse.click(clipA.x, clipA.y, { button: "right" });
  const menu = page.getByRole("menu", { name: "Ações da linha do tempo" });
  await expect(menu).toBeVisible();
  await menu.getByRole("menuitem", { name: /Apagar o clipe/ }).click();
  await expect(menu).toBeHidden();
  await expect(page.getByRole("img", { name: /3 cortes aceitos/ })).toBeVisible();
  await expectSeams(page, lane, 43_000, [18_000], [28_000 * (43 / 53)]);

  expect(await calls(page)).toEqual([
    { command: "cut_range", args: { assetId: 1, startMs: 35_000, endMs: 60_000 } },
    { command: "undo", args: { assetId: 1 } },
    { command: "cut_range", args: { assetId: 1, startMs: 0, endMs: 10_000 } },
  ]);
});

test("trimming the end and the start of a clip moves the cut beside it, and undo brings it back", async ({
  page,
}) => {
  await open(page);
  const lane = await timeline(page);
  const { box, at } = lane;
  const view = fitView(53_000, box.width);

  // The end of clip A (10 s), grabbed 2 px to its left and dragged to 11 s:
  // the cut 10–12 s now starts where the pointer let go.
  const endOfA = at(view, 10_000, -2);
  const to = at(view, 11_000);
  await page.mouse.move(endOfA.x, endOfA.y);
  await page.mouse.down();
  await page.mouse.move(to.x, to.y, { steps: 8 });
  await page.mouse.up();
  await expect.poll(async () => (await calls(page)).length).toBe(1);
  const trimEnd = (await calls(page))[0];
  expect(trimEnd).toMatchObject({
    command: "adjust_operation",
    args: { assetId: 1, operationId: 1, endMs: 12_000 },
  });
  // The clip now ends where the pointer let go: 11 s, within a pixel.
  const endMs = trimEnd?.args.startMs ?? 0;
  expect(Math.abs(endMs - 11_000)).toBeLessThanOrEqual(view.msPerPixel + 2);
  // The video grew by what A gained: the seams are at the new end of A and
  // 18 s after it, on the whole of the longer video.
  const longer = 53_000 + (endMs - 10_000);
  await expectSeams(page, lane, longer, [endMs, endMs + 18_000], []);
  await page.keyboard.press("Control+z");
  await expect.poll(async () => (await calls(page)).at(-1)?.command).toBe("undo");
  await expectSeams(page, lane, 53_000, [10_000, 28_000], []);

  // The start of clip C (28 s edited), grabbed 2 px to its right and dragged
  // 1 s later: the cut 30–35 s now ends 1 s later in the source.
  const startOfC = at(view, 28_000, 2);
  const later = at(view, 29_000);
  await page.mouse.move(startOfC.x, startOfC.y);
  await page.mouse.down();
  await page.mouse.move(later.x, later.y, { steps: 8 });
  await page.mouse.up();
  await expect.poll(async () => (await calls(page)).length).toBe(3);
  const trimStart = (await calls(page))[2];
  expect(trimStart).toMatchObject({
    command: "adjust_operation",
    args: { assetId: 1, operationId: 2, startMs: 30_000 },
  });
  const cutEnd = trimStart?.args.endMs ?? 0;
  expect(Math.abs(cutEnd - 36_000)).toBeLessThanOrEqual(view.msPerPixel + 2);
  // The video lost what C lost; the seam of B and C stays at 28 s, now on
  // a shorter whole, and the seam is no longer where 28 s of 53 was.
  const shorter = 53_000 - (cutEnd - 35_000);
  await expectSeams(page, lane, shorter, [10_000, 28_000], [28_000 * (shorter / 53_000)]);
  await page.keyboard.press("Control+z");
  await expect.poll(async () => (await calls(page)).at(-1)?.command).toBe("undo");
  await expect(page.getByRole("img", { name: /2 cortes aceitos/ })).toBeVisible();
  await expectSeams(page, lane, 53_000, [10_000, 28_000], []);
  expect((await calls(page)).map((call) => call.command)).toEqual([
    "adjust_operation",
    "undo",
    "adjust_operation",
    "undo",
  ]);
});

test("the source mode is one click away and shows the whole media", async ({ page }) => {
  await open(page);
  const toggle = page.getByRole("button", { name: "Ver a fonte" });
  await toggle.click();
  await expect(toggle).toHaveAttribute("aria-pressed", "true");
  const { box, videoY } = await timeline(page);
  // On the source the cut 10–12 s is a shaded stretch where 11 s of 60 is.
  await page.waitForTimeout(150);
  const source = fitView(DURATION_MS, box.width);
  const shade = await pixel(page, xAt(source, 11_000), videoY);
  expect((shade[0] ?? 0) - (shade[1] ?? 0)).toBeGreaterThan(30);
  await toggle.click();
  await expect(toggle).toHaveAttribute("aria-pressed", "false");
});
