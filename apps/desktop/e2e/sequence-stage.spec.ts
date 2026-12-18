import { expect, test, type Page } from "@playwright/test";

/**
 * The stages of the player of the sequence (ADR 0027, items 3 and 4) with
 * real videos recorded here, in a sequence of 1280 × 720. The first clip is
 * a 640 × 360 source, red on the left half and blue on the right, reframed
 * to 9:16 with the window on the left edge and a colour table that inverts
 * every colour. The second is a green source shown as it is.
 */
async function openSequence(page: Page): Promise<void> {
  await page.addInitScript(() => {
    const record = (left: string, right: string): Promise<string> =>
      new Promise<string>((resolve) => {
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
            paint.fillStyle = left;
            paint.fillRect(0, 0, 320, 360);
            paint.fillStyle = right;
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
    const proxies = Promise.all([
      record("rgb(200 40 40)", "rgb(40 40 200)"),
      record("rgb(40 200 40)", "rgb(40 200 40)"),
    ]);
    // The inverting table, 2³ points, red fastest.
    const table: number[] = [];
    for (let b = 0; b < 2; b += 1)
      for (let g = 0; g < 2; g += 1) for (let r = 0; r < 2; r += 1) table.push(1 - r, 1 - g, 1 - b);
    const tableUrl = URL.createObjectURL(new Blob([new Float32Array(table)]));
    const width = 0.316_406_25; // 202 of 640 pixels: 9:16 of 360.
    const asset = (id: number, proxyUrl: string) => ({
      id,
      fileName: `vídeo ${id}.mp4`,
      originalPath: `C:\\vídeos\\vídeo ${id}.mp4`,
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
    const frame = (framed: boolean) => ({
      sourceWidth: 640,
      sourceHeight: 360,
      format: framed ? { aspect: "9:16", mode: "center" } : null,
      facesAvailable: false,
      effectiveAspect: framed ? "9:16" : null,
      outputWidth: framed ? 202 : 640,
      outputHeight: 360,
      formatUpscale: null,
      holds: [],
      zooms: [],
      windows: framed ? [{ atUs: 0, x: 0, y: 0, width, height: 1 }] : [],
      colour: framed
        ? { lut: null, intensity: 100, exposure: 0, contrast: 0, saturation: 100 }
        : null,
      colourTableUrl: framed ? tableUrl : null,
      colourTableSize: framed ? 2 : 0,
      missingLut: null,
      hdr: false,
    });
    const clip = (id: number, atUs: number) => ({
      id,
      assetId: id,
      startUs: 0,
      endUs: 3_000_000,
      atUs,
      durationUs: 3_000_000,
    });
    const previewClip = (id: number, atUs: number) => ({
      clipId: id,
      assetId: id,
      startUs: 0,
      endUs: 3_000_000,
      atUs,
      captions: {
        scene: null,
        width: id === 1 ? 202 : 640,
        height: 360,
        frameRate: [30, 1],
        keptFrames: [{ start: 0, end: 90 }],
      },
      frame: frame(id === 1),
      voiceUrl: null,
      effects: [],
    });
    let nextCallback = 1;
    const answers: Record<string, (args: Record<string, unknown>) => unknown> = {
      app_info: () => ({ name: "ParecerEdit", version: "0.0.0" }),
      probe_request: () => ({ kind: "none" }),
      subscribe: () => null,
      current_project: async () => {
        const [first, second] = await proxies;
        return {
          id: "p1",
          name: "Sequência",
          path: "C:\\p\\sequencia.autoedit",
          assets: [asset(1, first), asset(2, second)],
        };
      },
      sequence_view: () => ({
        revision: 1,
        clips: [clip(1, 0), clip(2, 3_000_000)],
        durationUs: 6_000_000,
        videos: [1, 2].map((assetId) => ({ assetId, durationUs: 3_000_000, cuts: [] })),
        undo: null,
        redo: null,
      }),
      sequence_preview: () => ({
        revision: 1,
        width: 1280,
        height: 720,
        frameRate: [30, 1],
        clips: [previewClip(1, 0), previewClip(2, 3_000_000)],
        regions: [],
        notAnalysed: [],
      }),
      sequence_tracks_view: () => ({
        revision: 1,
        music: [],
        ducking: { enabled: true, depthDb: 15, attackMs: 250, releaseMs: 500 },
        inOnedrive: false,
      }),
      tasks_snapshot: () => [],
      transcript_view: ({ assetId }) => ({ assetId, model: null, words: [] }),
      captions_view: ({ assetId }) => ({
        assetId,
        revision: 1,
        template: null,
        blocks: [],
        scene: null,
        width: 640,
        height: 360,
        frameRate: [30, 1],
        keptFrames: [{ start: 0, end: 90 }],
      }),
      caption_fonts: () => [],
      recent_projects: () => [],
      "plugin:event|listen": () => 0,
      audio_view: ({ assetId }) => ({
        assetId,
        hasAudio: false,
        chain: null,
        targetLufs: null,
        preview: null,
      }),
      frame_view: ({ assetId }) => frame(assetId === 1),
      tracks_view: ({ assetId }) => ({
        assetId,
        revision: 1,
        music: [],
        overlays: [],
        ducking: { enabled: true, depthDb: 15, attackMs: 250, releaseMs: 500 },
        regions: [],
        waitingForAnalysis: false,
        inOnedrive: false,
      }),
      effects_view: ({ assetId }) => ({
        assetId,
        revision: 1,
        effects: [],
        marks: [],
        mode: "suggestions",
        intensity: "medium",
      }),
      edit_view: ({ assetId }) => ({
        assetId,
        revision: 1,
        operations: [],
        sourceDurationMs: 3000,
        outputDurationMs: 3000,
        undo: null,
        redo: null,
      }),
      waveform_window: () => ({ peaksPerKilosecond: 1000, startMs: 0, peaks: [] }),
    };
    const missing: string[] = [];
    Object.assign(window, {
      __missingCommands: missing,
      __TAURI_INTERNALS__: {
        metadata: {
          currentWindow: { label: "main" },
          currentWebview: { label: "main", windowLabel: "main" },
        },
        transformCallback: () => nextCallback++,
        unregisterCallback: () => undefined,
        invoke: (command: string, args: Record<string, unknown> = {}) => {
          const answer = answers[command];
          if (answer === undefined) {
            missing.push(command);
            return Promise.reject(new Error(`command not simulated: ${command}`));
          }
          return Promise.resolve(answer(args));
        },
      },
    });
  });
  await page.goto("/");
}

/** Moves the playhead of the sequence to `seconds` with its position bar. */
async function seekSequence(page: Page, seconds: number): Promise<void> {
  await page
    .getByRole("group", { name: "Player da sequência" })
    .getByRole("slider")
    .evaluate((input: HTMLInputElement, at: number) => {
      input.value = String(at);
      input.dispatchEvent(new Event("input", { bubbles: true }));
    }, seconds);
}

/** The boxes of stage `index`: its format, its clip and its picture. */
async function boxes(page: Page, index: number) {
  return page.getByTestId(`sequence-stage-${index}`).evaluate((stage: HTMLElement) => {
    const rect = (element: Element | null) => {
      const box = element?.getBoundingClientRect();
      return {
        left: box?.left ?? 0,
        top: box?.top ?? 0,
        width: box?.width ?? 0,
        height: box?.height ?? 0,
      };
    };
    return {
      opacity: stage.style.opacity,
      stage: rect(stage),
      clip: rect(stage.firstElementChild),
      video: rect(stage.querySelector("video")),
      colourShown: (
        stage.querySelector("canvas[data-testid^='sequence-colour']") as HTMLElement | null
      )?.style.display,
    };
  });
}

/** The colour at a quarter of the width, half the height, of a colour canvas. */
async function colourAt(page: Page, index: number): Promise<number[]> {
  return page.getByTestId(`sequence-colour-${index}`).evaluate((canvas: HTMLCanvasElement) => {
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

test("each clip of the sequence is framed, coloured and fitted as the export does", async ({
  page,
}) => {
  const errors: string[] = [];
  page.on("pageerror", (error) => errors.push(error.message));
  await openSequence(page);
  await expect(page.getByTestId("sequence-stage-0")).toBeVisible({ timeout: 15_000 });

  // The first clip: a 9:16 box centred in the 16:9 box of the sequence,
  // with bars on both sides, its window on the left edge of the source.
  await seekSequence(page, 0.5);
  await expect
    .poll(
      async () => {
        const shown = await boxes(page, 0);
        const expected = (shown.stage.height * 202) / 360;
        return (
          shown.opacity === "1" &&
          Math.abs(shown.stage.width / shown.stage.height - 16 / 9) < 0.01 &&
          Math.abs(shown.clip.width - expected) < 1.5 &&
          Math.abs(shown.clip.left - (shown.stage.left + (shown.stage.width - expected) / 2)) <
            1.5 &&
          Math.abs(shown.video.left - shown.clip.left) < 1.5 &&
          Math.abs(shown.video.height - shown.stage.height) < 1.5 &&
          shown.colourShown === "block"
        );
      },
      { timeout: 15_000 },
    )
    .toBe(true);
  // Red on the left quarter of the source, through the inverting table: cyan.
  await expect
    .poll(async () => {
      const [r = 0, g = 0, b = 0] = await colourAt(page, 0);
      return r < 100 && g > 150 && b > 150;
    })
    .toBe(true);

  // The second clip, on the other stage: the whole box of the sequence,
  // without colour.
  await seekSequence(page, 4);
  await expect
    .poll(
      async () => {
        const shown = await boxes(page, 1);
        return (
          shown.opacity === "1" &&
          Math.abs(shown.clip.width - shown.stage.width) < 1.5 &&
          Math.abs(shown.clip.height - shown.stage.height) < 1.5 &&
          shown.colourShown === "none"
        );
      },
      { timeout: 15_000 },
    )
    .toBe(true);
  expect((await boxes(page, 0)).opacity).toBe("0");

  const missing = await page.evaluate(
    () => (window as unknown as { __missingCommands: string[] }).__missingCommands,
  );
  expect(missing).toEqual([]);
  expect(errors).toEqual([]);
});
