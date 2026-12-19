import { expect, test, type Page } from "@playwright/test";

/**
 * The preview of the picture (ADR 0020, items 17 and 19) with a real video
 * recorded here: a 640×360 source, red on the left half and blue on the
 * right, reframed to 9:16 with the window on the left edge until 1.5 s and
 * on the right edge after, and a colour table that inverts every colour.
 */
async function openFramed(page: Page): Promise<void> {
  await page.addInitScript(() => {
    const proxy = new Promise<string>((resolve) => {
      const canvas = document.createElement("canvas");
      canvas.width = 640;
      canvas.height = 360;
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
          paint.fillStyle = "rgb(200 40 40)";
          paint.fillRect(0, 0, 320, 360);
          paint.fillStyle = "rgb(40 40 200)";
          paint.fillRect(320, 0, 320, 360);
          // A line that changes, so that every frame is a new one.
          paint.fillStyle = `rgb(${frame % 255} 0 0)`;
          paint.fillRect(0, 0, 640, 2);
        }
        frame += 1;
        if (frame < 90) setTimeout(draw, 1000 / 30);
        else recorder.stop();
      };
      recorder.start();
      draw();
    });
    // The inverting table, 2³ points, red fastest.
    const table: number[] = [];
    for (let b = 0; b < 2; b += 1)
      for (let g = 0; g < 2; g += 1) for (let r = 0; r < 2; r += 1) table.push(1 - r, 1 - g, 1 - b);
    const tableUrl = URL.createObjectURL(new Blob([new Float32Array(table)]));
    const width = 0.316_406_25; // 202 of 640 pixels: 9:16 of 360.
    const asset = (proxyUrl: string) => ({
      id: 1,
      fileName: "horizontal.mp4",
      originalPath: "C:\\vídeos\\horizontal.mp4",
      missing: false,
      sizeKib: 2048,
      durationMs: 3000,
      container: "mp4",
      videoCodec: "h264",
      width: 640,
      height: 360,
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
    let nextCallback = 1;
    const answers: Record<string, () => unknown> = {
      app_info: () => ({ name: "ParecerEdit", version: "0.0.0" }),
      probe_request: () => ({ kind: "none" }),
      subscribe: () => null,
      current_project: async () => ({
        id: "p1",
        name: "Imagem",
        path: "C:\\p\\imagem.autoedit",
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
      captions_view: () => ({
        assetId: 1,
        revision: 1,
        template: null,
        blocks: [],
        scene: null,
        width: 202,
        height: 360,
        frameRate: [30, 1],
        keptFrames: [{ start: 0, end: 90 }],
      }),
      caption_fonts: () => [],
      recent_projects: () => [],
      "plugin:event|listen": () => 0,
      audio_view: () => ({
        assetId: 1,
        hasAudio: false,
        chain: null,
        targetLufs: null,
        preview: null,
      }),
      frame_view: () => ({
        sourceWidth: 640,
        sourceHeight: 360,
        format: { aspect: "9:16", mode: "center" },
        facesAvailable: false,
        effectiveAspect: "9:16",
        outputWidth: 202,
        outputHeight: 360,
        formatUpscale: null,
        holds: [],
        zooms: [],
        windows: [
          { atUs: 0, x: 0, y: 0, width, height: 1 },
          { atUs: 1_500_000, x: 1 - width, y: 0, width, height: 1 },
        ],
        colour: { lut: null, intensity: 100, exposure: 0, contrast: 0, saturation: 100 },
        colourTableUrl: tableUrl,
        colourTableSize: 2,
        missingLut: null,
      }),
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
  });
  await page.goto("/");
}

/** Stops the video at `seconds` and waits for the frame to be shown. */
async function seek(page: Page, seconds: number): Promise<void> {
  await page.locator("video").evaluate(async (element: HTMLVideoElement, at: number) => {
    element.pause();
    element.currentTime = at;
    await new Promise<void>((resolve) =>
      element.addEventListener("seeked", () => resolve(), { once: true }),
    );
    await new Promise((resolve) => setTimeout(resolve, 100));
  }, seconds);
}

/** The edges of the video and of the stage, in page pixels. */
async function edges(page: Page) {
  return page.locator("video").evaluate((element: HTMLVideoElement) => {
    const stage = element.parentElement?.getBoundingClientRect();
    const picture = element.getBoundingClientRect();
    return {
      videoLeft: picture.left,
      videoRight: picture.right,
      videoHeight: picture.height,
      stageLeft: stage?.left ?? 0,
      stageWidth: stage?.width ?? 0,
      stageHeight: stage?.height ?? 0,
    };
  });
}

/** The colour at the middle of the colour canvas. */
async function middleColour(page: Page): Promise<number[]> {
  return page.getByTestId("colour-preview").evaluate((canvas: HTMLCanvasElement) => {
    const copy = document.createElement("canvas");
    copy.width = canvas.width;
    copy.height = canvas.height;
    const context = copy.getContext("2d");
    if (context === null) return [];
    context.drawImage(canvas, 0, 0);
    const x = Math.floor(canvas.width / 4);
    const y = Math.floor(canvas.height / 2);
    return Array.from(context.getImageData(x, y, 1, 1).data.slice(0, 3));
  });
}

test("the player shows the window of each frame and the colour of the export", async ({ page }) => {
  const errors: string[] = [];
  page.on("pageerror", (error) => errors.push(error.message));
  await openFramed(page);
  const video = page.locator("video");
  await expect(video).toHaveAttribute("data-framed", "true", { timeout: 15_000 });
  // The proxies of the app come from stream://, another origin: without
  // CORS the colour canvas could not read their frames (the blob: URLs of
  // this test are of the same origin, and would not show it).
  await expect(video).toHaveAttribute("crossorigin", "anonymous");

  // Until 1.5 s the window is on the left edge: the left of the picture is
  // at the left of the output box, and the picture fills its height.
  await seek(page, 0.5);
  await expect
    .poll(async () => {
      const box = await edges(page);
      const outputWidth = (box.stageHeight * 202) / 360;
      const outputLeft = box.stageLeft + (box.stageWidth - outputWidth) / 2;
      return (
        Math.abs(box.videoLeft - outputLeft) < 1.5 &&
        Math.abs(box.videoHeight - box.stageHeight) < 1.5
      );
    })
    .toBe(true);

  // After 1.5 s, on the right edge.
  await seek(page, 2);
  await expect
    .poll(async () => {
      const box = await edges(page);
      const outputWidth = (box.stageHeight * 202) / 360;
      const outputRight = box.stageLeft + (box.stageWidth + outputWidth) / 2;
      return Math.abs(box.videoRight - outputRight) < 1.5;
    })
    .toBe(true);

  // The colour canvas draws the frame through the table: red on the left
  // quarter becomes its inverse, cyan.
  await expect
    .poll(async () => {
      const [red = 0, green = 0, blue = 0] = await middleColour(page);
      return red < 90 && green > 180 && blue > 180;
    })
    .toBe(true);
  await expect(page.getByText(/A cor não pode ser mostrada/)).toHaveCount(0);
  expect(errors).toEqual([]);
});
