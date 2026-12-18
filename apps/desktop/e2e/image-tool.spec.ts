import { expect, test } from "@playwright/test";

/**
 * The "Imagem" tool against a simulated Rust side that keeps the state:
 * choosing a format, the warning that the picture is enlarged, a zoom
 * past the resolution available and the colour (ADR 0020).
 */
test("the image tool sets the format, the zooms and the colour", async ({ page }) => {
  await page.addInitScript(() => {
    const asset = {
      id: 1,
      fileName: "entrevista.mp4",
      originalPath: "C:\\vídeos\\entrevista.mp4",
      missing: false,
      sizeKib: 2048,
      durationMs: 3000,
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
    const words = ["Bom", "dia", "pessoal"].map((text, index) => ({
      id: index + 1,
      text,
      startMs: index * 500,
      endMs: index * 500 + 400,
      confidence: 95,
      filler: false,
      removed: false,
      suggestion: null,
    }));
    const state = {
      aspect: null as string | null,
      zoomed: false,
      colour: null as unknown,
      revision: 1,
      calls: [] as unknown[],
    };
    const frame = () => {
      const vertical = state.aspect === "9:16";
      return {
        sourceWidth: 1920,
        sourceHeight: 1080,
        format: state.aspect === null ? null : { aspect: state.aspect, mode: "center" },
        facesAvailable: false,
        effectiveAspect: state.aspect,
        outputWidth: vertical ? 1080 : 1920,
        outputHeight: vertical ? 1920 : 1080,
        formatUpscale: vertical ? 1.776 : null,
        holds: [],
        zooms: state.zoomed
          ? [
              {
                id: 9,
                wordId: 2,
                word: "dia",
                startMs: 500,
                endMs: 900,
                scale: 1.25,
                style: "smooth",
                point: null,
                auto: false,
                cut: false,
                upscale: vertical ? 2.22 : 1.25,
              },
            ]
          : [],
        windows: [],
        colour: state.colour,
        colourTableUrl: null,
        colourTableSize: 65,
        missingLut: null,
      };
    };
    const changed = (name: string, args: Record<string, unknown>) => {
      state.calls.push({ name, ...args });
      state.revision += 1;
      return frame();
    };
    let nextCallback = 1;
    const answers: Record<string, (args: Record<string, unknown>) => unknown> = {
      app_info: () => ({ name: "ParecerEdit", version: "0.0.0" }),
      probe_request: () => ({ kind: "none" }),
      subscribe: () => null,
      current_project: () => ({
        id: "p1",
        name: "Entrevista",
        path: "C:\\p\\entrevista.autoedit",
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
      recent_projects: () => [],
      "plugin:event|listen": () => 0,
      audio_view: () => ({
        assetId: 1,
        hasAudio: true,
        chain: null,
        targetLufs: null,
        preview: null,
      }),
      frame_view: () => frame(),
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
        revision: state.revision,
        operations: [],
        sourceDurationMs: 3000,
        outputDurationMs: 3000,
        undo: null,
        redo: null,
      }),
      waveform_window: () => ({ peaksPerKilosecond: 1000, startMs: 0, peaks: [] }),
      captions_view: () => ({
        assetId: 1,
        revision: 1,
        template: null,
        blocks: [],
        scene: null,
        width: 1920,
        height: 1080,
        frameRate: [30, 1],
        keptFrames: [{ start: 0, end: 90 }],
      }),
      caption_templates: () => [],
      caption_fonts: () => [],
      set_frame_format: (args) => {
        const format = args.format as { aspect: string } | null;
        state.aspect = format === null ? null : format.aspect;
        return changed("set_frame_format", args);
      },
      zoom_marked_words: (args) => {
        state.zoomed = true;
        return changed("zoom_marked_words", args);
      },
      set_colour: (args) => {
        state.colour = args.colour;
        return changed("set_colour", args);
      },
    };
    Object.assign(window, {
      __imageProbe: state,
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
  const calls = () =>
    page.evaluate(
      () => (window as unknown as { __imageProbe: { calls: unknown[] } }).__imageProbe.calls,
    );

  await page.getByRole("tab", { name: "Imagem" }).click();
  await expect(page.getByText("Saída com o preset atual: 1920×1080")).toBeVisible();
  // No face option: the face model is not installed (B8).
  await expect(page.getByText(/rosto/i)).toHaveCount(0);

  await page.getByLabel("Proporção da saída").selectOption("9:16");
  await expect(page.getByText("Saída com o preset atual: 1080×1920")).toBeVisible();
  await expect(page.getByText("A imagem será ampliada 1,78× para caber na saída.")).toBeVisible();

  // The zoom says it passes the resolution available (S9-A2).
  await page.getByRole("button", { name: "Zoom nas palavras marcadas" }).click();
  await expect(page.getByText("“dia” · 0:00.5")).toBeVisible();
  await expect(
    page.getByText("Passa da resolução disponível: a imagem será ampliada 2,22× no pico."),
  ).toBeVisible();

  const exposure = page.getByLabel("Exposição (EV)");
  await exposure.fill("1");
  await exposure.press("Enter");
  await expect(page.getByRole("button", { name: "Tirar a cor" })).toBeVisible();

  expect(await calls()).toEqual([
    {
      name: "set_frame_format",
      assetId: 1,
      preset: "original",
      format: { aspect: "9:16", mode: "center" },
    },
    { name: "zoom_marked_words", assetId: 1, preset: "original" },
    {
      name: "set_colour",
      assetId: 1,
      preset: "original",
      colour: { lut: null, intensity: 100, exposure: 1, contrast: 0, saturation: 100 },
    },
  ]);
});
