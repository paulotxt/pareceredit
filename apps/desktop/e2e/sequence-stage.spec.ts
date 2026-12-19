import { readFileSync } from "node:fs";

import { expect, test, type Page } from "@playwright/test";

/** A template that ships with the app, as the Rust side sends it. */
const TEMPLATE = JSON.parse(
  readFileSync(
    new URL("../../../crates/ae-subtitles/templates/minimalista.json", import.meta.url),
    "utf8",
  ),
) as unknown;

/** One block on screen from 0 to 2 s of the output of the second clip. */
const SCENE = JSON.stringify({
  template: TEMPLATE,
  captions: [
    {
      start_us: 0,
      end_us: 2_000_000,
      lines: [[{ text: "Segundo", start_us: 0, end_us: 2_000_000 }]],
    },
  ],
});

/**
 * The stages of the player of the sequence (ADR 0027, items 3 and 4) with
 * real videos recorded here, in a sequence of 1280 × 720. The first clip is
 * a 640 × 360 source, red on the left half and blue on the right, reframed
 * to 9:16 with the window on the left edge and a colour table that inverts
 * every colour. The second is a green source shown as it is, with one
 * subtitle block over its first 2 s.
 */
async function openSequence(page: Page): Promise<void> {
  await page.addInitScript((scene: string) => {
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
    // The treated voice of the second video: 3 s of silence, 48 kHz mono.
    const samples = 48_000 * 3;
    const wav = new DataView(new ArrayBuffer(44 + samples * 2));
    const text = (at: number, value: string): void => {
      for (let index = 0; index < value.length; index += 1)
        wav.setUint8(at + index, value.charCodeAt(index));
    };
    text(0, "RIFF");
    wav.setUint32(4, 36 + samples * 2, true);
    text(8, "WAVEfmt ");
    wav.setUint32(16, 16, true);
    wav.setUint16(20, 1, true);
    wav.setUint16(22, 1, true);
    wav.setUint32(24, 48_000, true);
    wav.setUint32(28, 96_000, true);
    wav.setUint16(32, 2, true);
    wav.setUint16(34, 16, true);
    text(36, "data");
    wav.setUint32(40, samples * 2, true);
    const voiceUrl = URL.createObjectURL(new Blob([wav.buffer], { type: "audio/wav" }));
    const voicesAsked: number[] = [];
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
      exportAtUs: atUs,
      clipId: id,
      assetId: id,
      startUs: 0,
      endUs: 3_000_000,
      atUs,
      captions: {
        scene: id === 2 ? scene : null,
        width: id === 1 ? 202 : 640,
        height: 360,
        frameRate: [30, 1],
        keptFrames: [{ start: 0, end: 90 }],
      },
      frame: frame(id === 1),
      // The second has its treated voice; the first has a chain whose voice
      // is not rendered yet.
      voiceUrl: id === 2 ? voiceUrl : null,
      voicePending: id === 1,
      effects: [],
      music: [],
      regions: [],
      overlays: [],
      removed: [],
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
        music: [],
        regions: [],
        notAnalysed: [],
        overlays: [],
      }),
      render_voice_preview: ({ assetId }) => {
        voicesAsked.push(assetId as number);
        return 5;
      },
      sequence_tracks_view: () => ({
        revision: 1,
        music: [],
        overlays: [],
        ducking: { enabled: true, depthDb: 15, attackMs: 250, releaseMs: 500 },
        regions: [],
        inOnedrive: false,
      }),
      tasks_snapshot: () => [],
      transcript_view: ({ assetId }) => ({ assetId, model: null, words: [] }),
      // A template, so that the panel of the captions shows its safe areas.
      captions_view: ({ assetId }) => ({
        assetId,
        revision: 1,
        template: JSON.stringify((JSON.parse(scene) as { template: unknown }).template),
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
      // A treated voice for the panel of the audio, whichever video it shows.
      audio_view: ({ assetId }) => ({
        assetId,
        hasAudio: true,
        chain: { preset: "podcast", denoiseDb: 20, targetLufs: null },
        targetLufs: -16,
        preview: {
          url: voiceUrl,
          gainDb: 0,
          beforeLufs: -20,
          afterLufs: -16,
          before: [-20],
          after: [-16],
          stepMs: 100,
        },
        external: null,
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
      __voicesAsked: voicesAsked,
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
  }, SCENE);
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

/**
 * How many pixels of the subtitle layer of stage `index` are near white. The
 * picture and the colour under it are hidden during the screenshot: only the
 * layer is counted.
 */
async function whitePixels(page: Page, index: number): Promise<number> {
  const stage = page.getByTestId(`sequence-stage-${index}`);
  const hide = (visibility: string) =>
    stage.evaluate((element: HTMLElement, value: string) => {
      for (const under of element.querySelectorAll<HTMLElement>(
        "video, canvas[data-testid^='sequence-colour']",
      ))
        under.style.visibility = value;
    }, visibility);
  await hide("hidden");
  const png = await stage.getByTestId("caption-layer").screenshot({ omitBackground: true });
  await hide("");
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
  // Its treated voice is heard instead of the sound of its proxy.
  await expect
    .poll(() =>
      page.getByTestId("sequence-stage-1").evaluate((stage: HTMLElement) => {
        const video = stage.querySelector("video");
        const voice = stage.querySelector("audio");
        return {
          voice: voice?.getAttribute("src")?.startsWith("blob:") === true,
          videoMuted: video?.muted,
          voiceMuted: voice?.muted,
        };
      }),
    )
    .toEqual({ voice: true, videoMuted: true, voiceMuted: false });
  // Its subtitle, drawn by the engine of the export on its own stage (one
  // short word: about a hundred white pixels at the size of the test).
  await expect.poll(() => whitePixels(page, 1), { timeout: 10_000 }).toBeGreaterThan(50);

  // Back on the first clip, which has none: its stage draws nothing.
  await seekSequence(page, 0.5);
  await expect.poll(async () => (await boxes(page, 0)).opacity).toBe("1");
  await expect.poll(() => whitePixels(page, 0), { timeout: 10_000 }).toBe(0);

  // The first clip has no voice yet: its proxy is heard, and its voice was
  // asked for once, however many times the preview was read.
  expect(
    await page
      .getByTestId("sequence-stage-0")
      .evaluate((stage: HTMLElement) => [
        stage.querySelector("video")?.muted,
        stage.querySelector("audio")?.getAttribute("src"),
      ]),
  ).toEqual([false, null]);
  expect(
    await page.evaluate(() => (window as unknown as { __voicesAsked: number[] }).__voicesAsked),
  ).toEqual([1]);

  // The proxies of the app come from stream://, another origin: without
  // CORS the colour canvas could not read their frames (the blob: URLs of
  // this test are of the same origin, and would not show it).
  for (const index of [0, 1]) {
    expect(
      await page
        .getByTestId(`sequence-video-${index}`)
        .evaluate((video: HTMLVideoElement) => video.crossOrigin),
    ).toBe("anonymous");
  }

  const missing = await page.evaluate(
    () => (window as unknown as { __missingCommands: string[] }).__missingCommands,
  );
  expect(missing).toEqual([]);
  expect(errors).toEqual([]);
});

test("the controls of the preview work over the player of the sequence", async ({ page }) => {
  const errors: string[] = [];
  page.on("pageerror", (error) => errors.push(error.message));
  await openSequence(page);
  await expect(page.getByTestId("sequence-stage-0")).toBeVisible({ timeout: 15_000 });
  const player = page.getByRole("group", { name: "Player da sequência" });

  // The safe area of a platform is shaded over the format of the sequence.
  await page.getByRole("tab", { name: "Legendas" }).click();
  await page.getByLabel("Área segura", { exact: true }).selectOption("tiktok");
  const shade = player.getByRole("img", { name: "Área segura do TikTok" });
  await expect(shade).toBeVisible();
  const stageBox = await page.getByTestId("sequence-stage-0").boundingBox();
  const shadeBox = await shade.boundingBox();
  expect(stageBox).not.toBeNull();
  expect(shadeBox).not.toBeNull();
  if (stageBox !== null && shadeBox !== null) {
    expect(Math.abs(shadeBox.width / shadeBox.height - 16 / 9)).toBeLessThan(0.01);
    expect(shadeBox.width).toBeLessThanOrEqual(stageBox.width + 1);
  }

  // The whole frame: the first clip shows its whole source, with its colour.
  await page.getByRole("tab", { name: "Imagem" }).click();
  await page.getByLabel("Mostrar o quadro inteiro").check();
  await seekSequence(page, 0.5);
  await expect
    .poll(
      async () => {
        const shown = await boxes(page, 0);
        return (
          shown.opacity === "1" &&
          Math.abs(shown.clip.width - shown.stage.width) < 1.5 &&
          Math.abs(shown.video.width - shown.clip.width) < 1.5 &&
          shown.colourShown === "block"
        );
      },
      { timeout: 15_000 },
    )
    .toBe(true);

  // "Antes": the second clip lets the sound of its proxy through instead of
  // its treated voice, and "Depois" brings the voice back.
  await seekSequence(page, 4);
  const mutes = (): Promise<[boolean, boolean]> =>
    page.getByTestId("sequence-stage-1").evaluate((stage: HTMLElement) => {
      const video = stage.querySelector("video");
      const voice = stage.querySelector("audio");
      return [video?.muted === true, voice?.muted === true];
    });
  await expect.poll(mutes, { timeout: 15_000 }).toEqual([true, false]);
  await page.getByRole("tab", { name: "Áudio" }).click();
  await page.getByRole("button", { name: "Antes", exact: true }).click();
  await expect.poll(mutes).toEqual([false, true]);
  await page.getByRole("button", { name: "Depois", exact: true }).click();
  await expect.poll(mutes).toEqual([true, false]);

  expect(errors).toEqual([]);
});
