import { expect, test, type Page } from "@playwright/test";

import { ENVELOPE_HEIGHT, layoutLanes, type Lane } from "../src/features/timeline/lanes";
import { fitView, timeAt, xAt, type TimelineView } from "../src/features/timeline/timelineModel";

const DURATION_MS = 60_000;

interface Call {
  command: string;
  args: Record<string, unknown>;
}

/**
 * A project of one minute without cuts, with one piece on every track: a
 * piece of music (5-25 s, a beat every 500 ms) with a ducking region (10-14 s), a logo (30-40 s),
 * an effect (45 s) and two subtitle blocks that touch (50-52 s and 52-54 s).
 * The simulated Rust side records every command it is asked for.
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
      const words = [50_000, 51_000, 52_000, 53_000].map((startMs, index) => ({
        id: index + 1,
        text: `palavra${index + 1}`,
        startMs,
        endMs: startMs + 800,
        confidence: 100,
        filler: false,
        removed: false,
        suggestion: null,
      }));
      const tracks = () => ({
        assetId: 1,
        revision: 1,
        music: [
          {
            id: 21,
            startMs: 5000,
            endMs: 25_000,
            trimMs: 0,
            fileMs: 60_000,
            volumeDb: -12,
            fadeInMs: 0,
            fadeOutMs: 0,
            ducked: true,
            name: "trilha.mp3",
            path: "C:\\músicas\\trilha.mp3",
            missing: true,
            url: "http://music/21",
            // 120 BPM: a beat every 500 ms of the piece.
            beatsMs: Array.from({ length: 40 }, (_, beat) => 5000 + beat * 500),
            bpm: 120,
          },
        ],
        overlays: [
          {
            id: 31,
            startMs: 30_000,
            endMs: 40_000,
            trimMs: 0,
            fileMs: 0,
            image: true,
            x: 0.88,
            y: 0.12,
            width: 0.18,
            opacity: 1,
            layer: 1,
            aspect: 1,
            name: "logo.png",
            path: "C:\\marca\\logo.png",
            missing: true,
            url: "http://overlay/31",
          },
        ],
        ducking: { enabled: true, depthDb: 15, attackMs: 250, releaseMs: 500 },
        regions: [
          {
            sourceAtUs: 10_000_000,
            attackStartMs: 9750,
            speechStartMs: 10_000,
            speechEndMs: 14_000,
            releaseEndMs: 14_500,
            depthDb: 15,
            adjusted: false,
          },
        ],
        waitingForAnalysis: false,
        inOnedrive: false,
      });
      const effects = () => ({
        assetId: 1,
        revision: 1,
        effects: [
          {
            id: 41,
            state: "accepted",
            manual: true,
            sound: "pop-1",
            startMs: 45_000,
            sourceMs: 45_000,
            lengthMs: 1000,
            trimStartMs: 0,
            offsetMs: 0,
            volumeDb: 0,
            enabled: true,
            missing: false,
            cause: null,
            wordId: null,
            url: null,
          },
        ],
        marks: [],
        mode: "suggestions",
        intensity: "medium",
      });
      const block = (key: number, startMs: number, ids: number[]) => ({
        key,
        pinned: null,
        startMs,
        endMs: startMs + 2000,
        lines: [ids.map((id) => ({ id, text: `palavra${id}` }))],
        style: null,
        hidden: false,
      });
      const captions = () => ({
        assetId: 1,
        revision: 1,
        template: null,
        blocks: [block(1, 50_000, [1, 2]), block(3, 52_000, [3, 4])],
        scene: null,
        width: 1280,
        height: 720,
        frameRate: [30, 1],
        keptFrames: [],
      });
      const view = () => ({
        assetId: 1,
        revision: 1,
        operations: [],
        sourceDurationMs: durationMs,
        outputDurationMs: durationMs,
        undo: null,
        redo: null,
      });
      const calls: { command: string; args: unknown }[] = [];
      const recorded = (answer: () => unknown) => (args: unknown, command: string) => {
        calls.push({ command, args });
        return answer();
      };
      let nextCallback = 1;
      const answers: Record<string, (args: unknown, command: string) => unknown> = {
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
        transcript_view: () => ({ assetId: 1, model: "small", words }),
        captions_view: captions,
        caption_fonts: () => [],
        recent_projects: () => [],
        "plugin:event|listen": () => 0,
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
        tracks_view: tracks,
        effects_view: effects,
        edit_view: view,
        waveform_window: (args) => ({
          peaksPerKilosecond: 1000,
          startMs: (args as { startMs: number }).startMs,
          peaks: [],
        }),
        set_music_span: recorded(tracks),
        set_overlay_span: recorded(tracks),
        delete_music: recorded(tracks),
        delete_effect: recorded(effects),
        delete_overlay: recorded(tracks),
        adjust_duck_region: recorded(tracks),
        set_effect_timing: recorded(effects),
        edit_caption_blocks: recorded(captions),
        cut_range: recorded(view),
      };
      Object.assign(window, {
        __calls: calls,
        __TAURI_INTERNALS__: {
          metadata: {
            currentWindow: { label: "main" },
            currentWebview: { label: "main", windowLabel: "main" },
          },
          transformCallback: () => nextCallback++,
          unregisterCallback: () => undefined,
          invoke: (command: string, args: unknown = {}) => {
            const answer = answers[command];
            return answer === undefined
              ? Promise.reject(new Error(`command not simulated: ${command}`))
              : Promise.resolve(answer(args, command));
          },
        },
      });
    },
    { durationMs: DURATION_MS },
  );
  await page.goto("/");
  await expect(page.getByRole("img", { name: /Linha do tempo de um minuto\.mp4/ })).toBeVisible();
  // These tests place pieces on the source, with the cuts over it (ADR 0024, item 1).
  await page.getByRole("button", { name: "Ver a fonte" }).click();
  await expect(page.locator("canvas")).toHaveAttribute(
    "aria-description",
    "1 músicas, 1 sobreposições, 1 efeitos, 2 blocos de legenda",
  );
}

const calls = (page: Page): Promise<Call[]> =>
  page.evaluate(() => (window as unknown as { __calls: Call[] }).__calls);

/** The canvas, its lanes and the view: the whole minute fits. */
async function geometry(page: Page) {
  const box = await page.locator("canvas").boundingBox();
  if (box === null) throw new Error("the canvas has no box");
  const lanes = layoutLanes(box.height, 0);
  const lane = (kind: Lane["kind"], layer = 0): Lane => {
    const found = lanes.find((candidate) => candidate.kind === kind && candidate.layer === layer);
    if (found === undefined) throw new Error(`no ${kind} lane`);
    return found;
  };
  const view: TimelineView = fitView(DURATION_MS, box.width);
  /** Page coordinates of `ms` in the middle of `target`, or `dy` below its top. */
  const at = (ms: number, target: Lane, dy = target.height / 2) => ({
    x: box.x + xAt(view, ms),
    y: box.y + target.top + dy,
  });
  return { box, lane, view, at };
}

async function drag(page: Page, from: { x: number; y: number }, dx: number, dy = 0) {
  await page.mouse.move(from.x, from.y);
  await page.mouse.down();
  await page.mouse.move(from.x + dx / 2, from.y + dy / 2, { steps: 4 });
  await page.mouse.move(from.x + dx, from.y + dy, { steps: 4 });
  await page.mouse.up();
}

test("moving and trimming a piece of music sends one command per gesture", async ({ page }) => {
  await open(page);
  const { lane, view, at } = await geometry(page);
  const music = lane("music");
  const clipY = ENVELOPE_HEIGHT + (music.height - ENVELOPE_HEIGHT) / 2;

  // Its body, dragged 80 pixels later.
  const body = at(15_000, music, clipY);
  await drag(page, body, 80);
  let recorded = await calls(page);
  expect(recorded).toHaveLength(1);
  expect(recorded[0]?.command).toBe("set_music_span");
  const moved = Math.round(timeAt(view, xAt(view, 15_000) + 80) - 15_000);
  const args = recorded[0]?.args as Record<string, number>;
  expect(args).toMatchObject({ assetId: 1, musicId: 21, trimMs: 0 });
  expect(Math.abs((args.startMs ?? 0) - (5000 + moved))).toBeLessThanOrEqual(2);
  expect((args.endMs ?? 0) - (args.startMs ?? 0)).toBe(20_000);

  // Its start edge, trimmed 40 pixels: the file starts later.
  await drag(page, at(5000, music, clipY), 40);
  recorded = await calls(page);
  expect(recorded).toHaveLength(2);
  const trim = recorded[1]?.args as Record<string, number>;
  expect(trim.endMs).toBe(25_000);
  expect(trim.trimMs).toBe((trim.startMs ?? 0) - 5000);
  expect(trim.trimMs).toBeGreaterThan(1000);
});

test("Delete removes the selected overlay; a click alone sends nothing", async ({ page }) => {
  await open(page);
  const { lane, at } = await geometry(page);
  await page.mouse.click(at(35_000, lane("overlay", 1)).x, at(35_000, lane("overlay", 1)).y);
  expect(await calls(page)).toHaveLength(0);
  await page.keyboard.press("Delete");
  const recorded = await calls(page);
  expect(recorded).toEqual([{ command: "delete_overlay", args: { assetId: 1, overlayId: 31 } }]);
});

test("an effect moves by its offset, the envelope by its depth", async ({ page }) => {
  await open(page);
  const { lane, view, at } = await geometry(page);
  // Alt: free of the magnet, which would pull the effect onto the edge of a
  // subtitle block near where it lands (ADR 0024, item 13).
  await page.keyboard.down("Alt");
  await drag(page, at(45_500, lane("effects")), 50);
  await page.keyboard.up("Alt");
  const moved = Math.round(timeAt(view, xAt(view, 45_500) + 50) - 45_500);
  // The envelope of the region at 10-14 s, dragged 10 pixels down: 5 dB deeper.
  await drag(page, at(12_000, lane("music"), ENVELOPE_HEIGHT / 2), 0, 10);
  const recorded = await calls(page);
  expect(recorded.map((call) => call.command)).toEqual(["set_effect_timing", "adjust_duck_region"]);
  const timing = recorded[0]?.args as Record<string, number | null>;
  expect(timing).toMatchObject({ assetId: 1, effectId: 41, trimStartMs: 0, lengthMs: 1000 });
  expect(Math.abs((timing.offsetMs ?? 0) - moved)).toBeLessThanOrEqual(2);
  expect(recorded[1]?.args).toEqual({
    assetId: 1,
    sourceAtUs: 10_000_000,
    choice: "depth",
    depthDb: 20,
  });
});

test("subtitle blocks pass words across their border and hide on Delete", async ({ page }) => {
  await open(page);
  const { lane, at } = await geometry(page);
  const captions = lane("captions");
  // The border at 52 s, dragged back to 50.5 s: words 2 goes to the second block.
  const border = at(52_000, captions);
  const target = at(50_500, captions);
  await drag(page, border, target.x - border.x);
  // The second block selected, then deleted.
  await page.mouse.click(at(53_000, captions).x, at(53_000, captions).y);
  await page.keyboard.press("Delete");
  const recorded = await calls(page);
  expect(recorded).toEqual([
    {
      command: "edit_caption_blocks",
      args: {
        assetId: 1,
        blocks: [
          { lines: [[1]], style: null, hidden: false },
          { lines: [[2, 3, 4]], style: null, hidden: false },
        ],
      },
    },
    {
      command: "edit_caption_blocks",
      args: { assetId: 1, blocks: [{ lines: [[3, 4]], style: null, hidden: true }] },
    },
  ]);
});

test("trimming the start of the video and deleting a marked stretch cut the source", async ({
  page,
}) => {
  await open(page);
  const { lane, view, at } = await geometry(page);
  const video = lane("video");
  // Two pixels in: the start of the media is under the pointer.
  const start = at(0, video);
  await drag(page, { x: start.x + 2, y: start.y }, 60);
  const head = Math.round(timeAt(view, 62));
  // Shift and drag marks a stretch; Delete cuts it.
  const from = at(20_000, video);
  await page.keyboard.down("Shift");
  await drag(page, from, 100);
  await page.keyboard.up("Shift");
  await page.keyboard.press("Delete");
  const recorded = await calls(page);
  expect(recorded.map((call) => call.command)).toEqual(["cut_range", "cut_range"]);
  const first = recorded[0]?.args as Record<string, number>;
  expect(first.startMs).toBe(0);
  expect(Math.abs((first.endMs ?? 0) - head)).toBeLessThanOrEqual(2);
  const second = recorded[1]?.args as Record<string, number>;
  expect(Math.abs((second.startMs ?? 0) - 20_000)).toBeLessThanOrEqual(2);
  expect(Math.abs((second.endMs ?? 0) - timeAt(view, xAt(view, 20_000) + 100))).toBeLessThanOrEqual(
    2,
  );
});

test("a dragged overlay lands on a beat of the music, unless Alt is held", async ({ page }) => {
  await open(page);
  const { lane, view, at } = await geometry(page);
  const overlay = lane("overlay", 1);
  // Its start, at 30 s, dragged to about 23.85 s: 150 ms from the beat at
  // 24 s, 350 ms from the one at 23.5 s.
  const pixels = Math.round((23_850 - 30_000) / view.msPerPixel);
  const free = Math.round(timeAt(view, xAt(view, 35_000) + pixels) - 35_000);
  expect(Math.abs(30_000 + free - 24_000)).toBeLessThan(8 * view.msPerPixel);
  await drag(page, at(35_000, overlay), pixels);
  await page.keyboard.down("Alt");
  await drag(page, at(35_000, overlay), pixels);
  await page.keyboard.up("Alt");
  const recorded = await calls(page);
  expect(recorded.map((call) => call.command)).toEqual(["set_overlay_span", "set_overlay_span"]);
  expect(recorded[0]?.args).toEqual({
    assetId: 1,
    overlayId: 31,
    startMs: 24_000,
    endMs: 34_000,
    trimMs: 0,
  });
  const loose = recorded[1]?.args as Record<string, number>;
  expect(Math.abs((loose.startMs ?? 0) - (30_000 + free))).toBeLessThanOrEqual(2);
  expect(loose.startMs).not.toBe(24_000);
});

test("Delete removes the selected music and effect; overlays and effects trim at their end", async ({
  page,
}) => {
  await open(page);
  const { lane, view, at } = await geometry(page);
  const music = lane("music");
  const clipY = ENVELOPE_HEIGHT + (music.height - ENVELOPE_HEIGHT) / 2;
  const piece = at(15_000, music, clipY);
  await page.mouse.click(piece.x, piece.y);
  await page.keyboard.press("Delete");
  const effect = at(45_500, lane("effects"));
  await page.mouse.click(effect.x, effect.y);
  await page.keyboard.press("Delete");
  // The end of the logo (40 s), 40 pixels earlier: far from any beat.
  await drag(page, at(40_000, lane("overlay", 1)), -40);
  // The end of the effect (46 s), 4 pixels earlier: the sound is shorter.
  await drag(page, at(46_000, lane("effects")), -4);
  const recorded = await calls(page);
  expect(recorded.map((call) => call.command)).toEqual([
    "delete_music",
    "delete_effect",
    "set_overlay_span",
    "set_effect_timing",
  ]);
  expect(recorded[0]?.args).toEqual({ assetId: 1, musicId: 21 });
  expect(recorded[1]?.args).toEqual({ assetId: 1, effectId: 41 });
  const logo = recorded[2]?.args as Record<string, number>;
  expect(logo).toMatchObject({ assetId: 1, overlayId: 31, startMs: 30_000, trimMs: 0 });
  const logoEnd = timeAt(view, xAt(view, 40_000) - 40);
  expect(Math.abs((logo.endMs ?? 0) - logoEnd)).toBeLessThanOrEqual(2);
  const timing = recorded[3]?.args as Record<string, number>;
  expect(timing).toMatchObject({ assetId: 1, effectId: 41, offsetMs: 0, trimStartMs: 0 });
  const length = timeAt(view, xAt(view, 46_000) - 4) - 45_000;
  expect(Math.abs((timing.lengthMs ?? 0) - length)).toBeLessThanOrEqual(2);
  expect(timing.lengthMs).toBeLessThan(1000);
});
