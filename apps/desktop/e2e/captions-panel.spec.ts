import { readFileSync } from "node:fs";

import { expect, test } from "@playwright/test";

/** The templates that ship with the app, as `caption_templates` answers them. */
const TEMPLATES = [
  "minimalista",
  "podcast",
  "social-media",
  "highlight",
  "cinematografico",
  "institucional",
].map((id) =>
  JSON.stringify(
    JSON.parse(
      readFileSync(
        new URL(`../../../crates/ae-subtitles/templates/${id}.json`, import.meta.url),
        "utf8",
      ),
    ),
  ),
);

/**
 * The [LEGENDAS] module against a simulated Rust side that keeps the state:
 * turning the subtitles on, the gallery drawn by the engine, picking a
 * template and splitting a block.
 */
test("the subtitles panel turns them on, styles and edits them", async ({ page }) => {
  await page.addInitScript(
    ({ templates }) => {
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
      const state = { template: null as string | null, revision: 1, edits: [] as unknown[] };
      const view = () => ({
        assetId: 1,
        revision: state.revision,
        template: state.template,
        blocks:
          state.template === null
            ? []
            : [
                {
                  key: 1,
                  pinned: null,
                  startMs: 0,
                  endMs: 1400,
                  lines: [words.map((word) => ({ id: word.id, text: word.text }))],
                  style: null,
                  hidden: false,
                },
              ],
        scene: null,
        width: 1920,
        height: 1080,
        frameRate: [30, 1],
        keptFrames: [{ start: 0, end: 90 }],
      });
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
          revision: state.revision,
          operations: [],
          sourceDurationMs: 3000,
          outputDurationMs: 3000,
          undo: state.template === null ? null : "captions.template",
          redo: null,
        }),
        waveform_window: () => ({ peaksPerKilosecond: 1000, startMs: 0, peaks: [] }),
        caption_templates: () => templates,
        caption_fonts: () => [],
        captions_view: () => view(),
        set_caption_template: ({ template }) => {
          state.template = template as string;
          state.revision += 1;
          return view();
        },
        disable_captions: () => {
          state.template = null;
          state.revision += 1;
          return view();
        },
        edit_caption_blocks: ({ blocks }) => {
          state.edits.push(blocks);
          state.revision += 1;
          return view();
        },
      };
      Object.assign(window, {
        __captionsProbe: state,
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
    },
    { templates: TEMPLATES },
  );
  await page.goto("/");

  await page.getByRole("tab", { name: "Legendas" }).click();
  await expect(page.getByRole("status").filter({ hasText: "Pronto para gerar" })).toBeVisible();
  await page.getByRole("button", { name: "Legendas: Gerar legendas" }).click();
  await expect(page.getByRole("status").filter({ hasText: "Aplicadas: 1 bloco" })).toBeVisible();
  await expect(page.getByRole("button", { name: "Desfazer" })).toHaveAttribute(
    "title",
    /mudar o estilo da legenda/,
  );

  // The six pictures of the gallery come from the engine: each has drawn text.
  const gallery = page.getByRole("list", { name: "Templates de legenda" });
  await expect(gallery.getByRole("button")).toHaveCount(6);
  await expect(gallery.getByRole("button", { name: "Minimalista" })).toHaveAttribute(
    "aria-pressed",
    "true",
  );
  // The fewest drawn pixels among the six pictures.
  const leastDrawn = () =>
    gallery.locator("canvas").evaluateAll((canvases) => {
      const counts = canvases.map((canvas) => {
        const element = canvas as HTMLCanvasElement;
        if (element.width === 0) return 0;
        const pixels = element
          .getContext("2d")
          ?.getImageData(0, 0, element.width, element.height).data;
        let count = 0;
        for (let index = 3; pixels !== undefined && index < pixels.length; index += 4)
          if ((pixels[index] ?? 0) > 0) count += 1;
        return count;
      });
      return counts.length === 6 ? Math.min(...counts) : 0;
    });
  await expect.poll(leastDrawn, { timeout: 15_000 }).toBeGreaterThan(100);

  // Picking another template sends it whole.
  await gallery.getByRole("button", { name: "Destaque" }).click();
  await expect(gallery.getByRole("button", { name: "Destaque" })).toHaveAttribute(
    "aria-pressed",
    "true",
  );

  // Splitting the block at "pessoal" pins two blocks.
  const blocks = page.getByRole("list", { name: "Blocos de legenda" });
  await blocks.getByRole("button", { name: "pessoal" }).click();
  await blocks.getByRole("button", { name: "Dividir o bloco na palavra selecionada" }).click();
  await expect
    .poll(() =>
      page.evaluate(
        () =>
          (window as unknown as { __captionsProbe: { edits: unknown[] } }).__captionsProbe.edits,
      ),
    )
    .toEqual([
      [
        { lines: [[1, 2]], style: null },
        { lines: [[3]], style: null },
      ],
    ]);

  await page.getByRole("button", { name: "Desligar legendas" }).click();
  await expect(page.getByRole("status").filter({ hasText: "Pronto para gerar" })).toBeVisible();
});
