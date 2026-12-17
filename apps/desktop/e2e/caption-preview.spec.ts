import { readFileSync } from "node:fs";

import { expect, test, type Page } from "@playwright/test";

/** A template that ships with the app, as the Rust side sends it. */
const TEMPLATE = JSON.parse(
  readFileSync(
    new URL("../../../crates/ae-subtitles/templates/minimalista.json", import.meta.url),
    "utf8",
  ),
) as unknown;

/** One block on screen from 0 to 2 s of output, in the scene format of ae-subtitles. */
const SCENE = JSON.stringify({
  template: TEMPLATE,
  captions: [
    {
      start_us: 0,
      end_us: 2_000_000,
      lines: [
        [
          { text: "Legenda", start_us: 0, end_us: 1_000_000 },
          { text: "na", start_us: 1_000_000, end_us: 1_400_000 },
          { text: "prévia", start_us: 1_400_000, end_us: 2_000_000 },
        ],
      ],
    },
  ],
});

/**
 * Simulates the Rust side with one portrait asset whose proxy is a video
 * recorded here from a grey canvas, and subtitles on with SCENE.
 */
async function openWithSubtitles(page: Page): Promise<void> {
  await page.addInitScript(
    ({ scene, template }) => {
      // Three seconds of grey, 30 frames per second, recorded in the page.
      const proxy = new Promise<string>((resolve) => {
        const canvas = document.createElement("canvas");
        canvas.width = 360;
        canvas.height = 640;
        const paint = canvas.getContext("2d");
        const recorder = new MediaRecorder(canvas.captureStream(30), {
          mimeType: "video/webm;codecs=vp8",
        });
        const chunks: Blob[] = [];
        recorder.ondataavailable = (event) => chunks.push(event.data);
        recorder.onstop = () =>
          resolve(URL.createObjectURL(new Blob(chunks, { type: "video/webm" })));
        let frame = 0;
        const draw = (): void => {
          if (paint !== null) {
            paint.fillStyle = `rgb(60 60 ${60 + (frame % 30)})`;
            paint.fillRect(0, 0, 360, 640);
          }
          frame += 1;
          if (frame < 90) setTimeout(draw, 1000 / 30);
          else recorder.stop();
        };
        recorder.start();
        draw();
      });
      const asset = (proxyUrl: string) => ({
        id: 1,
        fileName: "vertical.mp4",
        originalPath: "C:\\vídeos\\vertical.mp4",
        missing: false,
        sizeKib: 2048,
        durationMs: 3000,
        container: "mp4",
        videoCodec: "h264",
        width: 1080,
        height: 1920,
        frameRate: [30, 1],
        audio: [],
        voiceTrack: null,
        vfr: false,
        hdr: null,
        rotation: 0,
        mixedSampleRates: false,
        inOnedrive: false,
        proxyUrl,
        proxyFrameRate: [30, 1],
        sprite: null,
        analysed: true,
      });
      const captions = {
        assetId: 1,
        revision: 1,
        template: JSON.stringify(template),
        blocks: [],
        scene,
        width: 1080,
        height: 1920,
        frameRate: [30, 1],
        keptFrames: [{ start: 0, end: 300 }],
      };
      let nextCallback = 1;
      const answers: Record<string, () => unknown> = {
        app_info: () => ({ name: "ParecerEdit", version: "0.0.0" }),
        probe_request: () => ({ kind: "none" }),
        subscribe: () => null,
        current_project: async () => ({
          id: "p1",
          name: "Legendas",
          path: "C:\\p\\legendas.autoedit",
          assets: [asset(await proxy)],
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
        transcript_view: () => ({ assetId: 1, model: null, words: [] }),
        captions_view: () => captions,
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
        edit_view: () => ({
          assetId: 1,
          revision: 1,
          operations: [],
          sourceDurationMs: 3000,
          outputDurationMs: 3000,
          undo: null,
          redo: null,
        }),
        waveform_window: () => ({ peaksPerKilosecond: 1000, startMs: 0, peaks: [] }),
      };
      Object.assign(window, {
        __TAURI_INTERNALS__: {
          metadata: {
            currentWindow: { label: "main" },
            currentWebview: { label: "main", windowLabel: "main" },
          },
          transformCallback: () => nextCallback++,
          unregisterCallback: () => undefined,
          invoke: (command: string) => {
            const answer = answers[command];
            return answer === undefined
              ? Promise.reject(new Error(`command not simulated: ${command}`))
              : Promise.resolve(answer());
          },
        },
      });
    },
    { scene: SCENE, template: TEMPLATE },
  );
  await page.goto("/");
}

/** How many pixels of the subtitle layer are near white (the text of the template). */
async function whitePixels(page: Page): Promise<number> {
  const png = await page.getByTestId("caption-layer").screenshot({ omitBackground: true });
  return page.evaluate(async (data) => {
    const image = new Image();
    image.src = `data:image/png;base64,${data}`;
    await image.decode();
    const canvas = document.createElement("canvas");
    canvas.width = image.width;
    canvas.height = image.height;
    const context = canvas.getContext("2d");
    if (context === null) return 0;
    context.drawImage(image, 0, 0);
    const pixels = context.getImageData(0, 0, image.width, image.height).data;
    let white = 0;
    for (let index = 0; index < pixels.length; index += 4) {
      if (
        (pixels[index] ?? 0) > 230 &&
        (pixels[index + 1] ?? 0) > 230 &&
        (pixels[index + 2] ?? 0) > 230
      )
        white += 1;
    }
    return white;
  }, png.toString("base64"));
}

test("the subtitle engine draws the block over the player", async ({ page }) => {
  const errors: string[] = [];
  page.on("pageerror", (error) => errors.push(error.message));
  await openWithSubtitles(page);

  const video = page.locator("video");
  await expect(video).toBeVisible({ timeout: 15_000 });
  // Play for a moment and stop inside the block (0 to 2 s).
  await video.evaluate(async (element: HTMLVideoElement) => {
    element.muted = true;
    await element.play();
    await new Promise((resolve) => setTimeout(resolve, 600));
    element.pause();
  });
  await expect.poll(() => whitePixels(page), { timeout: 10_000 }).toBeGreaterThan(200);

  await expect(page.getByText("A prévia da legenda não pôde ser desenhada")).toHaveCount(0);
  expect(errors).toEqual([]);
});

test("the layer is empty after the block ends", async ({ page }) => {
  await openWithSubtitles(page);
  const video = page.locator("video");
  await expect(video).toBeVisible({ timeout: 15_000 });
  // Played to the end: the last frames are after the block.
  await video.evaluate(async (element: HTMLVideoElement) => {
    element.muted = true;
    await element.play();
    await new Promise<void>((resolve) => element.addEventListener("ended", () => resolve()));
  });
  await expect.poll(() => whitePixels(page), { timeout: 10_000 }).toBe(0);
});
