import { expect, test, type Page } from "@playwright/test";

import { fitView, xAt, type TimelineView } from "../src/features/timeline/timelineModel";

/** One command the simulated Rust side was asked for, with its arguments. */
interface Call {
  command: string;
  args: Record<string, unknown>;
}

/**
 * The lane of the overlays of the timeline of the sequence (S17-A3, ADR
 * 0031, items 16 and 24): each gesture on the lane gives the command
 * expected with the arguments expected, and after an undo the lane shows
 * again what the simulated command gives back.
 *
 * The simulated Rust side holds two videos, A of 60 s and B of 30 s, laid
 * whole one after the other: 90 s of sequence, without music. Over it are
 * two overlays: the picture 70 at 10–40 s on layer 3, with fades of 2 s
 * and 3 s, and the text 71 at 50–70 s on layer 1. Every command of the
 * overlays keeps the state before it, and undo and redo walk that history
 * as the real side does.
 */
async function open(page: Page): Promise<void> {
  await page.addInitScript(() => {
    const base = {
      missing: false,
      sizeKib: 20_480,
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
    const assets = [
      { ...base, id: 1, fileName: "fala.mp4", originalPath: "C:\\v\\fala.mp4", durationMs: 60_000 },
      {
        ...base,
        id: 2,
        fileName: "b-roll.mp4",
        originalPath: "C:\\v\\b-roll.mp4",
        durationMs: 30_000,
      },
    ];
    const overlay = (
      id: number,
      startMs: number,
      endMs: number,
      fadeInMs: number,
      fadeOutMs: number,
      layer: number,
      picture: boolean,
    ) => ({
      id,
      startMs,
      endMs,
      fadeInMs,
      fadeOutMs,
      x: 0.5,
      y: 0.5,
      width: 0.25,
      opacity: 1,
      layer,
      image: picture
        ? {
            name: "logotipo ação.png",
            path: "C:\\marcas\\logotipo ação.png",
            missing: false,
            url: "",
            aspect: 1,
          }
        : null,
      text: picture ? null : { content: "Sequência ação", template: "minimalista", size: 0.06 },
    });
    type Overlay = ReturnType<typeof overlay>;
    type State = { overlays: Overlay[] };
    let state: State = {
      overlays: [
        overlay(70, 10_000, 40_000, 2000, 3000, 2, true),
        overlay(71, 50_000, 70_000, 0, 0, 0, false),
      ],
    };
    let revision = 1;
    const undone: State[] = [];
    const redone: State[] = [];
    const copy = (): State => JSON.parse(JSON.stringify(state)) as State;
    const tracks = () => ({
      revision,
      music: [],
      overlays: state.overlays,
      ducking: { enabled: true, depthDb: 15, attackMs: 250, releaseMs: 500 },
      regions: [],
      inOnedrive: false,
    });
    const changing = (change: () => void) => {
      undone.push(copy());
      redone.length = 0;
      change();
      revision += 1;
      return tracks();
    };
    const clips = [
      { id: 10, assetId: 1, startUs: 0, endUs: 60_000_000, atUs: 0, durationUs: 60_000_000 },
      {
        id: 11,
        assetId: 2,
        startUs: 0,
        endUs: 30_000_000,
        atUs: 60_000_000,
        durationUs: 30_000_000,
      },
    ];
    const sequence = () => ({
      revision,
      clips,
      durationUs: 90_000_000,
      videos: assets.map((asset) => ({
        assetId: asset.id,
        durationUs: asset.durationMs * 1000,
        cuts: [],
      })),
      undo: undone.length > 0 ? "sequence.overlay.span" : null,
      redo: redone.length > 0 ? "sequence.overlay.span" : null,
    });
    const travel = (from: State[], to: State[]) => {
      const back = from.pop();
      if (back !== undefined) {
        to.push(copy());
        state = back;
      }
      revision += 1;
      return sequence();
    };
    const find = (id: number) => state.overlays.find((each) => each.id === id);
    const calls: Call[] = [];
    let nextCallback = 1;
    const callbacks = new Map<number, (event: unknown) => void>();
    const listening = new Map<string, number>();
    type Args = Record<string, never>;
    const answers: Record<string, (args: never) => unknown> = {
      app_info: () => ({ name: "ParecerEdit", version: "0.0.0" }),
      probe_request: () => ({ kind: "none" }),
      subscribe: () => null,
      current_project: () => ({ id: "p1", name: "Dois", path: "C:\\p\\dois.autoedit", assets }),
      tasks_snapshot: () => [],
      recent_projects: () => [],
      "plugin:event|listen": (args: { event: string; handler: number }) => {
        listening.set(args.event, args.handler);
        return listening.size;
      },
      transcript_view: ({ assetId }: { assetId: number }) => ({ assetId, model: null, words: [] }),
      captions_view: ({ assetId }: { assetId: number }) => ({
        assetId,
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
      audio_view: ({ assetId }: { assetId: number }) => ({
        assetId,
        hasAudio: true,
        chain: null,
        targetLufs: null,
        preview: null,
      }),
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
      tracks_view: ({ assetId }: { assetId: number }) => ({
        assetId,
        revision: 1,
        music: [],
        overlays: [],
        ducking: { enabled: true, depthDb: 15, attackMs: 250, releaseMs: 500 },
        regions: [],
        waitingForAnalysis: false,
        inOnedrive: false,
      }),
      effects_view: ({ assetId }: { assetId: number }) => ({
        assetId,
        revision: 1,
        effects: [],
        marks: [],
        mode: "suggestions",
        intensity: "medium",
      }),
      edit_view: ({ assetId }: { assetId: number }) => ({
        assetId,
        revision,
        operations: [],
        sourceDurationMs: assets.find((asset) => asset.id === assetId)?.durationMs ?? 0,
        outputDurationMs: assets.find((asset) => asset.id === assetId)?.durationMs ?? 0,
        undo: null,
        redo: null,
      }),
      waveform_window: ({ startMs = 0 }: { startMs?: number }) => ({
        peaksPerKilosecond: 1000,
        startMs,
        peaks: [],
      }),
      sequence_view: sequence,
      sequence_preview: () => ({
        revision,
        width: 1280,
        height: 720,
        frameRate: [30, 1],
        clips: [],
        music: [],
        regions: [],
        notAnalysed: [],
        overlays: [],
      }),
      sequence_tracks_view: tracks,
      caption_templates: () => [
        JSON.stringify({ id: "minimalista", name: "Minimalista" }),
        JSON.stringify({ id: "destaque", name: "Destaque" }),
      ],
      set_sequence_overlay_span: (args: { overlayId: number; startMs: number; endMs: number }) =>
        changing(() => {
          Object.assign(find(args.overlayId) ?? {}, { startMs: args.startMs, endMs: args.endMs });
        }),
      set_sequence_overlay_fades: (args: {
        overlayId: number;
        fadeInMs: number;
        fadeOutMs: number;
      }) =>
        changing(() => {
          Object.assign(find(args.overlayId) ?? {}, {
            fadeInMs: args.fadeInMs,
            fadeOutMs: args.fadeOutMs,
          });
        }),
      set_sequence_overlay_placement: (args: {
        overlayId: number;
        x: number;
        y: number;
        width: number;
        opacity: number;
        layer: number;
      }) =>
        changing(() => {
          const { overlayId, ...placement } = args;
          Object.assign(find(overlayId) ?? {}, placement);
        }),
      set_sequence_overlay_text: (args: {
        overlayId: number;
        content: string;
        template: string;
        size: number;
      }) =>
        changing(() => {
          const found = find(args.overlayId);
          if (found !== undefined)
            found.text = { content: args.content, template: args.template, size: args.size };
        }),
      delete_sequence_overlay: (args: { overlayId: number }) =>
        changing(() => {
          state.overlays = state.overlays.filter((each) => each.id !== args.overlayId);
        }),
      add_sequence_text: (args: { content: string; atMs: number }) =>
        changing(() => {
          state.overlays.push({
            ...overlay(72, args.atMs, args.atMs + 5000, 0, 0, 0, false),
            text: { content: args.content, template: "minimalista", size: 0.06 },
          });
        }),
      undo_sequence: () => travel(undone, redone),
      redo_sequence: () => travel(redone, undone),
    };
    const recorded = new Set([
      "set_sequence_overlay_span",
      "set_sequence_overlay_fades",
      "set_sequence_overlay_placement",
      "set_sequence_overlay_text",
      "delete_sequence_overlay",
      "add_sequence_text",
      "undo_sequence",
      "redo_sequence",
    ]);
    Object.assign(window, {
      __calls: calls,
      __TAURI_INTERNALS__: {
        metadata: {
          currentWindow: { label: "main" },
          currentWebview: { label: "main", windowLabel: "main" },
        },
        transformCallback: (callback: (event: unknown) => void) => {
          const id = nextCallback++;
          callbacks.set(id, callback);
          return id;
        },
        unregisterCallback: (id: number) => callbacks.delete(id),
        invoke: (command: string, args: Args = {} as Args) => {
          if (recorded.has(command))
            calls.push({ command, args: JSON.parse(JSON.stringify(args)) });
          const answer = answers[command];
          return answer === undefined
            ? Promise.reject(new Error(`command not simulated: ${command}`))
            : Promise.resolve(answer(args as never));
        },
      },
    });
  });
  await page.goto("/");
}

const calls = (page: Page, command: string): Promise<Record<string, unknown>[]> =>
  page.evaluate(
    (name) =>
      (window as unknown as { __calls: Call[] }).__calls
        .filter((call) => call.command === name)
        .map((call) => call.args),
    command,
  );

const sequenceCanvas = (page: Page) =>
  page.getByRole("img", { name: /^Linha do tempo da sequência/ });

interface OverlayLane {
  view: TimelineView;
  /** Page point of a sequence instant on a row: on the fade handles or the body of the blocks. */
  at: (ms: number, row: number, where: "handles" | "body") => { x: number; y: number };
}

/**
 * The lane is a row of 16 px per layer used, and 2 px, over the music lane
 * (30 px and 2) at the bottom of the canvas; the highest layer is on top.
 */
async function overlayLane(page: Page, rows: number): Promise<OverlayLane> {
  const box = await sequenceCanvas(page).boundingBox();
  if (box === null) throw new Error("the sequence timeline has no box");
  const view = fitView(90_000, box.width);
  const top = box.y + box.height - 32 - (rows * 16 + 2);
  const offset = { handles: 3, body: 11 };
  return {
    view,
    at: (ms, row, where) => ({ x: box.x + xAt(view, ms), y: top + row * 16 + offset[where] }),
  };
}

/** A value within two pixels of `ms` on the view. */
const near = (view: TimelineView, value: unknown, ms: number): boolean =>
  typeof value === "number" && Math.abs(value - ms) <= view.msPerPixel * 2;

async function drag(page: Page, from: { x: number; y: number }, to: { x: number; y: number }) {
  // Alt lets go of the magnet: the pointer decides alone.
  await page.keyboard.down("Alt");
  await page.mouse.move(from.x, from.y);
  await page.mouse.down();
  await page.mouse.move((from.x + to.x) / 2, (from.y + to.y) / 2, { steps: 4 });
  await page.mouse.move(to.x, to.y, { steps: 4 });
  await page.mouse.up();
  await page.keyboard.up("Alt");
}

test("on the lane of the overlays of the sequence, dragging a block moves it and its edges trim it", async ({
  page,
}) => {
  await open(page);
  await expect(sequenceCanvas(page)).toHaveAccessibleName(/sobreposições: 2;/);
  const lane = await overlayLane(page, 2);

  // The picture, on the top row (layer 3), moves 3 s to the right.
  await drag(page, lane.at(25_000, 0, "body"), lane.at(28_000, 0, "body"));
  await expect.poll(() => calls(page, "set_sequence_overlay_span")).toHaveLength(1);
  const [moved] = await calls(page, "set_sequence_overlay_span");
  expect(moved?.overlayId).toBe(70);
  expect(near(lane.view, moved?.startMs, 13_000)).toBe(true);
  expect((moved?.endMs as number) - (moved?.startMs as number)).toBe(30_000);

  // Its start, now near 13 s, goes to 16 s; its end stays.
  const start = moved?.startMs as number;
  await drag(page, lane.at(start, 0, "body"), lane.at(start + 3000, 0, "body"));
  await expect.poll(() => calls(page, "set_sequence_overlay_span")).toHaveLength(2);
  const trimmed = (await calls(page, "set_sequence_overlay_span"))[1];
  expect(trimmed?.overlayId).toBe(70);
  expect(near(lane.view, trimmed?.startMs, start + 3000)).toBe(true);
  expect(trimmed?.endMs).toBe(moved?.endMs);

  // The end of the text, on the row under it (layer 1), goes back from 70 s to 66 s.
  await drag(page, lane.at(70_000, 1, "body"), lane.at(66_000, 1, "body"));
  await expect.poll(() => calls(page, "set_sequence_overlay_span")).toHaveLength(3);
  const ended = (await calls(page, "set_sequence_overlay_span"))[2];
  expect(ended?.overlayId).toBe(71);
  expect(ended?.startMs).toBe(50_000);
  expect(near(lane.view, ended?.endMs, 66_000)).toBe(true);
});

test("on the lane of the overlays of the sequence, the two handles at the top change the fades", async ({
  page,
}) => {
  await open(page);
  const lane = await overlayLane(page, 2);
  // The fade in of the picture ends at 12 s; it is pulled to 15 s.
  await drag(page, lane.at(12_000, 0, "handles"), lane.at(15_000, 0, "handles"));
  await expect.poll(() => calls(page, "set_sequence_overlay_fades")).toHaveLength(1);
  const [fadeIn] = await calls(page, "set_sequence_overlay_fades");
  expect(fadeIn?.overlayId).toBe(70);
  expect(near(lane.view, fadeIn?.fadeInMs, 5000)).toBe(true);
  expect(fadeIn?.fadeOutMs).toBe(3000);
  // Its fade out starts at 37 s; it is pulled to 33 s.
  await drag(page, lane.at(37_000, 0, "handles"), lane.at(33_000, 0, "handles"));
  await expect.poll(() => calls(page, "set_sequence_overlay_fades")).toHaveLength(2);
  const fadeOut = (await calls(page, "set_sequence_overlay_fades"))[1];
  expect(fadeOut?.overlayId).toBe(70);
  expect(fadeOut?.fadeInMs).toBe(fadeIn?.fadeInMs);
  expect(near(lane.view, fadeOut?.fadeOutMs, 7000)).toBe(true);
});

test("on the lane of the overlays of the sequence, Delete and the menu delete a block, and undo brings it back", async ({
  page,
}) => {
  await open(page);
  await page.getByRole("tab", { name: "Faixas" }).click();
  const canvas = sequenceCanvas(page);
  await expect(canvas).toHaveAccessibleName(/sobreposições: 2;/);
  const lane = await overlayLane(page, 2);
  const text = lane.at(60_000, 1, "body");
  await page.mouse.click(text.x, text.y);
  // The block chosen on the lane is the one the panel shows.
  await expect(page.getByRole("button", { name: "Escolher Sequência ação" })).toHaveAttribute(
    "aria-pressed",
    "true",
  );
  await page.keyboard.press("Delete");
  await expect.poll(() => calls(page, "delete_sequence_overlay")).toEqual([{ overlayId: 71 }]);
  await expect(canvas).toHaveAccessibleName(/sobreposições: 1;/);

  // With the text gone, the lane has one row: the picture's.
  const one = await overlayLane(page, 1);
  const picture = one.at(25_000, 0, "body");
  await page.mouse.click(picture.x, picture.y, { button: "right" });
  await page.getByRole("menuitem", { name: "Apagar a sobreposição" }).click();
  await expect
    .poll(() => calls(page, "delete_sequence_overlay"))
    .toEqual([{ overlayId: 71 }, { overlayId: 70 }]);
  await expect(canvas).toHaveAccessibleName(/sobreposições: nenhuma;/);

  // Undo shows again what the side gives back; redo takes it away again.
  await canvas.focus();
  await page.keyboard.press("Control+z");
  await expect.poll(() => calls(page, "undo_sequence")).toHaveLength(1);
  await expect(canvas).toHaveAccessibleName(/sobreposições: 1;/);
  await page.keyboard.press("Control+z");
  await expect(canvas).toHaveAccessibleName(/sobreposições: 2;/);
  await page.keyboard.press("Control+y");
  await expect.poll(() => calls(page, "redo_sequence")).toHaveLength(1);
  await expect(canvas).toHaveAccessibleName(/sobreposições: 1;/);
});

test("the panel adds a text at the cursor of the sequence and its form places and rewrites it", async ({
  page,
}) => {
  await open(page);
  await page.getByRole("tab", { name: "Faixas" }).click();
  const panel = page.getByRole("region", { name: "Sobreposições da sequência" });
  await panel.getByLabel("Texto novo").fill("Inscreva-se já");
  await panel.getByRole("button", { name: "Adicionar texto" }).click();
  await expect
    .poll(() => calls(page, "add_sequence_text"))
    .toEqual([{ content: "Inscreva-se já", atMs: 0 }]);
  await expect(sequenceCanvas(page)).toHaveAccessibleName(/sobreposições: 3;/);

  await panel.getByRole("button", { name: "Escolher logotipo ação.png" }).click();
  const form = panel.getByRole("group", { name: "logotipo ação.png" });
  await form.getByLabel("Opacidade (%)").fill("60");
  await form.getByLabel("Opacidade (%)").press("Enter");
  await expect
    .poll(() => calls(page, "set_sequence_overlay_placement"))
    .toEqual([{ overlayId: 70, x: 0.5, y: 0.5, width: 0.25, opacity: 0.6, layer: 2 }]);
  await form.getByLabel("Camada").selectOption({ label: "Camada 4" });
  await expect.poll(() => calls(page, "set_sequence_overlay_placement")).toHaveLength(2);
  expect((await calls(page, "set_sequence_overlay_placement"))[1]).toEqual({
    overlayId: 70,
    x: 0.5,
    y: 0.5,
    width: 0.25,
    opacity: 0.6,
    layer: 3,
  });

  await panel.getByRole("button", { name: "Escolher Sequência ação" }).click();
  const text = panel.getByRole("group", { name: "Sequência ação" });
  await text.getByRole("textbox", { name: "Texto", exact: true }).fill("Sequência nova");
  await text.getByRole("button", { name: "Aplicar o texto" }).click();
  // The form is named by the text, which is now the new one.
  const rewritten = panel.getByRole("group", { name: "Sequência nova" });
  await rewritten.getByRole("combobox", { name: "Modelo" }).selectOption("destaque");
  await expect
    .poll(() => calls(page, "set_sequence_overlay_text"))
    .toEqual([
      { overlayId: 71, content: "Sequência nova", template: "minimalista", size: 0.06 },
      { overlayId: 71, content: "Sequência nova", template: "destaque", size: 0.06 },
    ]);
});
