import { expect, test, type Page } from "@playwright/test";

import { fitView, xAt, type TimelineView } from "../src/features/timeline/timelineModel";

/** One command the simulated Rust side was asked for, with its arguments. */
interface Call {
  command: string;
  args: Record<string, unknown>;
}

/**
 * The music lane of the timeline of the sequence (S15-A3, ADR 0029, items
 * 1 to 7 and 23): each gesture on the lane gives the command expected with
 * the arguments expected, and after an undo the lane shows again what the
 * simulated command gives back.
 *
 * The simulated Rust side holds two videos, A of 60 s and B of 30 s, laid
 * whole one after the other: 90 s of sequence. The music of the sequence
 * has two pieces, 90 at 10–40 s with fades of 2 s and 3 s, and 91 at
 * 50–70 s; the music goes down once, under speech of A at 20 s. Every
 * command of the music keeps the state before it, and undo and redo walk
 * that history as the real side does.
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
    const piece = (
      id: number,
      startMs: number,
      endMs: number,
      fadeInMs: number,
      fadeOutMs: number,
    ) => ({
      id,
      startMs,
      endMs,
      trimMs: 0,
      fileMs: 60_000,
      volumeDb: 0,
      fadeInMs,
      fadeOutMs,
      ducked: true,
      name: `trilha ${id}.mp3`,
      path: `C:\\músicas\\trilha ${id}.mp3`,
      missing: false,
      url: "",
      beatsMs: [],
      bpm: null,
    });
    type Piece = ReturnType<typeof piece>;
    type Region = {
      assetId: number;
      region: {
        sourceAtUs: number;
        attackStartMs: number;
        speechStartMs: number;
        speechEndMs: number;
        releaseEndMs: number;
        depthDb: number;
        adjusted: boolean;
      };
    };
    type State = { music: Piece[]; regions: Region[] };
    let state: State = {
      music: [piece(90, 10_000, 40_000, 2000, 3000), piece(91, 50_000, 70_000, 0, 0)],
      regions: [
        {
          assetId: 1,
          region: {
            sourceAtUs: 20_000_000,
            attackStartMs: 19_000,
            speechStartMs: 20_000,
            speechEndMs: 23_000,
            releaseEndMs: 24_000,
            depthDb: 15,
            adjusted: false,
          },
        },
      ],
    };
    let revision = 1;
    const undone: State[] = [];
    const redone: State[] = [];
    const copy = (): State => JSON.parse(JSON.stringify(state)) as State;
    const tracks = () => ({
      revision,
      music: state.music,
      overlays: [],
      ducking: { enabled: true, depthDb: 15, attackMs: 250, releaseMs: 500 },
      regions: state.regions,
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
      undo: undone.length > 0 ? "sequence.music" : null,
      redo: redone.length > 0 ? "sequence.music" : null,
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
    const find = (id: number) => state.music.find((music) => music.id === id);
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
      // The app hears the files dropped from Windows through this event.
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
      set_sequence_music_span: (args: {
        musicId: number;
        startMs: number;
        endMs: number;
        trimMs: number;
      }) =>
        changing(() => {
          Object.assign(find(args.musicId) ?? {}, {
            startMs: args.startMs,
            endMs: args.endMs,
            trimMs: args.trimMs,
          });
        }),
      set_sequence_music_fades: (args: { musicId: number; fadeInMs: number; fadeOutMs: number }) =>
        changing(() => {
          Object.assign(find(args.musicId) ?? {}, {
            fadeInMs: args.fadeInMs,
            fadeOutMs: args.fadeOutMs,
          });
        }),
      delete_sequence_music: (args: { musicId: number }) =>
        changing(() => {
          state.music = state.music.filter((music) => music.id !== args.musicId);
        }),
      adjust_sequence_duck_region: (args: { choice: string; depthDb: number | null }) =>
        changing(() => {
          const found = state.regions[0];
          if (found === undefined) return;
          found.region.adjusted = args.choice !== "default";
          found.region.depthDb = args.choice === "off" ? 0 : (args.depthDb ?? 15);
        }),
      add_sequence_music: (args: { path: string; atMs: number }) =>
        changing(() => {
          state.music.push({ ...piece(92, args.atMs, args.atMs + 5000, 0, 0), path: args.path });
        }),
      import_paths: () => ({ found: 1, imported: 1, issues: [] }),
      undo_sequence: () => travel(undone, redone),
      redo_sequence: () => travel(redone, undone),
    };
    const recorded = new Set([
      "set_sequence_music_span",
      "set_sequence_music_fades",
      "delete_sequence_music",
      "adjust_sequence_duck_region",
      "add_sequence_music",
      "import_paths",
      "undo_sequence",
      "redo_sequence",
    ]);
    Object.assign(window, {
      __calls: calls,
      /** Fires the drop of files from Windows, as the webview gives it. */
      __dropFiles: (paths: string[], position: { x: number; y: number }) => {
        const handler = listening.get("tauri://drag-drop");
        const callback = handler === undefined ? undefined : callbacks.get(handler);
        if (callback === undefined) return false;
        callback({ event: "tauri://drag-drop", id: 1, payload: { paths, position } });
        return true;
      },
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

interface MusicLane {
  view: TimelineView;
  /** Page point of a sequence instant: on the envelope, the handles or the body of the lane. */
  at: (ms: number, where: "envelope" | "handles" | "body") => { x: number; y: number };
}

/** The lane is the 30 px over the 2 px at the bottom of the canvas: envelope 10, handles under it. */
async function musicLane(page: Page): Promise<MusicLane> {
  const box = await sequenceCanvas(page).boundingBox();
  if (box === null) throw new Error("the sequence timeline has no box");
  const view = fitView(90_000, box.width);
  const top = box.y + box.height - 32;
  const offset = { envelope: 5, handles: 13, body: 24 };
  return {
    view,
    at: (ms, where) => ({ x: box.x + xAt(view, ms), y: top + offset[where] }),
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

test("on the music lane of the sequence, dragging a piece moves it and its edges trim it", async ({
  page,
}) => {
  await open(page);
  await expect(sequenceCanvas(page)).toHaveAccessibleName(/música: 2 trechos/);
  const lane = await musicLane(page);

  await drag(page, lane.at(25_000, "body"), lane.at(28_000, "body"));
  await expect.poll(() => calls(page, "set_sequence_music_span")).toHaveLength(1);
  const [moved] = await calls(page, "set_sequence_music_span");
  expect(moved?.musicId).toBe(90);
  expect(near(lane.view, moved?.startMs, 13_000)).toBe(true);
  expect((moved?.endMs as number) - (moved?.startMs as number)).toBe(30_000);
  expect(moved?.trimMs).toBe(0);

  // The start of the piece, now near 13 s, goes to 16 s: the file starts 3 s in.
  const start = moved?.startMs as number;
  await drag(page, lane.at(start, "body"), lane.at(start + 3000, "body"));
  await expect.poll(() => calls(page, "set_sequence_music_span")).toHaveLength(2);
  const trimmed = (await calls(page, "set_sequence_music_span"))[1];
  expect(trimmed?.musicId).toBe(90);
  expect(near(lane.view, trimmed?.startMs, start + 3000)).toBe(true);
  expect(trimmed?.endMs).toBe(moved?.endMs);
  expect((trimmed?.trimMs as number) + start).toBe(trimmed?.startMs);

  // The end of the second piece, at 70 s, goes back to 66 s.
  await drag(page, lane.at(70_000, "body"), lane.at(66_000, "body"));
  await expect.poll(() => calls(page, "set_sequence_music_span")).toHaveLength(3);
  const ended = (await calls(page, "set_sequence_music_span"))[2];
  expect(ended?.musicId).toBe(91);
  expect(ended?.startMs).toBe(50_000);
  expect(near(lane.view, ended?.endMs, 66_000)).toBe(true);
});

test("on the music lane of the sequence, the two handles at the top change the fades", async ({
  page,
}) => {
  await open(page);
  const lane = await musicLane(page);
  // The fade in of piece 90 ends at 12 s; it is pulled to 15 s.
  await drag(page, lane.at(12_000, "handles"), lane.at(15_000, "handles"));
  await expect.poll(() => calls(page, "set_sequence_music_fades")).toHaveLength(1);
  const [fadeIn] = await calls(page, "set_sequence_music_fades");
  expect(fadeIn?.musicId).toBe(90);
  expect(near(lane.view, fadeIn?.fadeInMs, 5000)).toBe(true);
  expect(fadeIn?.fadeOutMs).toBe(3000);
  // Its fade out starts at 37 s; it is pulled to 33 s.
  await drag(page, lane.at(37_000, "handles"), lane.at(33_000, "handles"));
  await expect.poll(() => calls(page, "set_sequence_music_fades")).toHaveLength(2);
  const fadeOut = (await calls(page, "set_sequence_music_fades"))[1];
  expect(fadeOut?.musicId).toBe(90);
  expect(fadeOut?.fadeInMs).toBe(fadeIn?.fadeInMs);
  expect(near(lane.view, fadeOut?.fadeOutMs, 7000)).toBe(true);
});

test("on the music lane of the sequence, a region of the ducking takes its depth, off and back", async ({
  page,
}) => {
  await open(page);
  const lane = await musicLane(page);
  // Down 10 px: 5 dB deeper than the 15 dB of the setting.
  const at = lane.at(21_500, "envelope");
  await drag(page, at, { x: at.x, y: at.y + 10 });
  await expect
    .poll(() => calls(page, "adjust_sequence_duck_region"))
    .toEqual([{ assetId: 1, sourceAtUs: 20_000_000, choice: "depth", depthDb: 20 }]);

  await page.mouse.click(at.x, at.y, { button: "right" });
  await page.getByRole("menuitem", { name: "Desligar nesta região" }).click();
  await page.mouse.click(at.x, at.y, { button: "right" });
  await page.getByRole("menuitem", { name: "Voltar ao padrão" }).click();
  await expect
    .poll(() => calls(page, "adjust_sequence_duck_region"))
    .toEqual([
      { assetId: 1, sourceAtUs: 20_000_000, choice: "depth", depthDb: 20 },
      { assetId: 1, sourceAtUs: 20_000_000, choice: "off", depthDb: null },
      { assetId: 1, sourceAtUs: 20_000_000, choice: "default", depthDb: null },
    ]);
});

test("on the music lane of the sequence, Delete and the menu delete a piece, and undo brings it back", async ({
  page,
}) => {
  await open(page);
  const canvas = sequenceCanvas(page);
  const lane = await musicLane(page);
  const second = lane.at(60_000, "body");
  await page.mouse.click(second.x, second.y);
  await page.keyboard.press("Delete");
  await expect.poll(() => calls(page, "delete_sequence_music")).toEqual([{ musicId: 91 }]);
  await expect(canvas).toHaveAccessibleName(/música: 1 trecho;/);

  const first = lane.at(25_000, "body");
  await page.mouse.click(first.x, first.y, { button: "right" });
  await page.getByRole("menuitem", { name: "Apagar o trecho de música" }).click();
  await expect
    .poll(() => calls(page, "delete_sequence_music"))
    .toEqual([{ musicId: 91 }, { musicId: 90 }]);
  await expect(canvas).toHaveAccessibleName(/música: nenhum trecho;/);

  // Undo shows again what the side gives back; redo takes it away again.
  await page.keyboard.press("Control+z");
  await expect.poll(() => calls(page, "undo_sequence")).toHaveLength(1);
  await expect(canvas).toHaveAccessibleName(/música: 1 trecho;/);
  await page.keyboard.press("Control+z");
  await expect(canvas).toHaveAccessibleName(/música: 2 trechos;/);
  await page.keyboard.press("Control+y");
  await expect.poll(() => calls(page, "redo_sequence")).toHaveLength(1);
  await expect(canvas).toHaveAccessibleName(/música: 1 trecho;/);
});

test("a sound file dropped from Windows on the music lane goes there; a video goes to the import", async ({
  page,
}) => {
  await open(page);
  await expect(sequenceCanvas(page)).toBeVisible();
  const lane = await musicLane(page);
  const scale = await page.evaluate(() => window.devicePixelRatio);
  const physical = (point: { x: number; y: number }) => ({
    x: Math.round(point.x * scale),
    y: Math.round(point.y * scale),
  });
  const drop = (paths: string[], point: { x: number; y: number }) =>
    page.evaluate(
      ({ paths, position }) =>
        (
          window as unknown as {
            __dropFiles: (paths: string[], position: { x: number; y: number }) => boolean;
          }
        ).__dropFiles(paths, position),
      { paths, position: physical(point) },
    );

  // One sound and one video on the lane, at 45 s: the sound goes on the
  // music, the video to the import.
  expect(
    await drop(["C:\\sons\\vinheta.wav", "C:\\v\\nova cena.mp4"], lane.at(45_000, "body")),
  ).toBe(true);
  await expect.poll(() => calls(page, "add_sequence_music")).toHaveLength(1);
  const [added] = await calls(page, "add_sequence_music");
  expect(added?.path).toBe("C:\\sons\\vinheta.wav");
  expect(near(lane.view, added?.atMs, 45_000)).toBe(true);
  await expect
    .poll(() => calls(page, "import_paths"))
    .toEqual([{ paths: ["C:\\v\\nova cena.mp4"] }]);

  // A sound dropped off the lane, on the clips, goes to the import too.
  const box = await sequenceCanvas(page).boundingBox();
  if (box === null) throw new Error("the sequence timeline has no box");
  await drop(["C:\\sons\\outra.mp3"], { x: box.x + 200, y: box.y + 70 });
  await expect
    .poll(() => calls(page, "import_paths"))
    .toEqual([{ paths: ["C:\\v\\nova cena.mp4"] }, { paths: ["C:\\sons\\outra.mp3"] }]);
  expect(await calls(page, "add_sequence_music")).toHaveLength(1);
});
