import { expect, test, type Page } from "@playwright/test";

import {
  fitView,
  timeAt,
  xAt,
  zoomAt,
  type TimelineView,
} from "../src/features/timeline/timelineModel";

/** One command the simulated Rust side was asked for, with its arguments. */
interface Call {
  command: string;
  args: Record<string, unknown>;
}

/**
 * The timeline of a sequence of several videos (S13-T04, ADR 0025, items 6,
 * 9 and 10): clips are chosen, moved, trimmed, split, deleted and cut with
 * the commands expected, a video dragged from the list lands between the
 * clips, and a cut accepted in a panel shortens the clip of its video.
 *
 * The simulated Rust side holds two videos: A, "entrevista.mp4", of 60 s,
 * with an accepted cut at 10–12 s and a suggested one at 40–44 s; and B,
 * "b-roll ação.mp4", of 30 s. The sequence is A then B whole: 58 s + 30 s.
 * The side keeps the clips and the cuts as the real one does (the length of
 * a clip is what its video keeps between its entry and exit) and one
 * revision for the whole project.
 */
async function open(page: Page, assembled = true): Promise<void> {
  await page.addInitScript(
    ({ assembled }) => {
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
        {
          ...base,
          id: 1,
          fileName: "entrevista.mp4",
          originalPath: "C:\\v\\entrevista.mp4",
          durationMs: 60_000,
        },
        {
          ...base,
          id: 2,
          fileName: "b-roll ação.mp4",
          originalPath: "C:\\v\\b-roll ação.mp4",
          durationMs: 30_000,
        },
      ];
      type Operation = {
        id: number;
        assetId: number;
        kind: string;
        startMs: number;
        endMs: number;
        state: string;
        manual: boolean;
        confidence: number | null;
        gainCdb: number | null;
      };
      const cut = (id: number, assetId: number, startMs: number, endMs: number, state: string) => ({
        id,
        assetId,
        kind: "cut",
        startMs,
        endMs,
        state,
        manual: false,
        confidence: 90,
        gainCdb: null,
      });
      const operations: Operation[] = [
        cut(1, 1, 10_000, 12_000, "accepted"),
        cut(2, 1, 40_000, 44_000, "suggested"),
      ];
      type Entry = { kind: string; durationUs: number };
      type Clip = {
        id: number;
        assetId: number;
        startUs: number;
        endUs: number;
        entry?: Entry | null;
      };
      let clips: Clip[] = assembled
        ? [
            { id: 10, assetId: 1, startUs: 0, endUs: 60_000_000 },
            { id: 11, assetId: 2, startUs: 0, endUs: 30_000_000 },
          ]
        : [];
      let nextClip = 20;
      let format = { width: 1920, height: 1080, rateNum: 30, rateDen: 1, chosen: false };
      // The music of the sequence (ADR 0025, item 18).
      const seqMusic: Record<string, unknown>[] = [];
      let seqDucking = { enabled: true, depthDb: 15, attackMs: 250, releaseMs: 500 };
      const seqTracks = () => ({
        revision,
        music: seqMusic,
        ducking: seqDucking,
        overlays: [],
        regions: [],
        inOnedrive: false,
      });
      const piece = (id: number) => seqMusic.find((music) => music.id === id);
      let revision = 1;
      const accepted = (assetId: number) =>
        operations
          .filter((operation) => operation.assetId === assetId && operation.state === "accepted")
          .map((operation) => ({
            startUs: operation.startMs * 1000,
            endUs: operation.endMs * 1000,
          }));
      const kept = (assetId: number, startUs: number, endUs: number) =>
        accepted(assetId).reduce(
          (length, stretch) =>
            length -
            Math.max(0, Math.min(endUs, stretch.endUs) - Math.max(startUs, stretch.startUs)),
          endUs - startUs,
        );
      const sequence = () => {
        let at = 0;
        const placed = clips.map((clip, index) => {
          const durationUs = kept(clip.assetId, clip.startUs, clip.endUs);
          // The window of a transition: half on each side (the clips here are long).
          const entry = index > 0 ? (clip.entry ?? null) : null;
          const half = entry === null ? 0 : entry.durationUs / 2;
          const view = {
            ...clip,
            atUs: at,
            durationUs,
            entry,
            window: entry === null ? null : { beforeUs: half, afterUs: half },
          };
          at += durationUs;
          return view;
        });
        const ids = [...new Set(clips.map((clip) => clip.assetId))];
        return {
          revision,
          clips: placed,
          durationUs: at,
          videos: ids.map((assetId) => ({
            assetId,
            durationUs: (assets.find((asset) => asset.id === assetId)?.durationMs ?? 0) * 1000,
            cuts: accepted(assetId),
          })),
          undo: undone.length > 0 ? "sequence.move" : null,
          redo: redone.length > 0 ? "sequence.move" : null,
        };
      };
      // The clips before each edit, and after each undo: the history of the
      // sequence (the cuts of the panels are left out of it here).
      const undone: Clip[][] = [];
      const redone: Clip[][] = [];
      const copy = () => clips.map((clip) => ({ ...clip }));
      const sequencing = (change: () => void) => {
        undone.push(copy());
        redone.length = 0;
        change();
        revision += 1;
        return sequence();
      };
      const travel = (from: Clip[][], to: Clip[][]) => {
        const back = from.pop();
        if (back !== undefined) {
          to.push(copy());
          clips = back;
        }
        revision += 1;
        return sequence();
      };
      const editView = ({ assetId }: { assetId: number }) => {
        const durationMs = assets.find((asset) => asset.id === assetId)?.durationMs ?? 0;
        return {
          assetId,
          revision,
          operations: operations
            .filter((operation) => operation.assetId === assetId)
            .map((operation) => ({ ...operation, assetId: undefined })),
          sourceDurationMs: durationMs,
          outputDurationMs: kept(assetId, 0, durationMs * 1000) / 1000,
          undo: null,
          redo: null,
        };
      };
      const calls: { command: string; args: Record<string, unknown> }[] = [];
      let nextCallback = 1;
      type Args = Record<string, number>;
      // Each answer takes the arguments of its command.
      const answers: Record<string, (args: never) => unknown> = {
        app_info: () => ({ name: "ParecerEdit", version: "0.0.0" }),
        probe_request: () => ({ kind: "none" }),
        subscribe: () => null,
        current_project: () => ({
          id: "p1",
          name: "Dois vídeos",
          path: "C:\\p\\dois.autoedit",
          assets,
        }),
        tasks_snapshot: () => [],
        transcript_view: ({ assetId }) => ({ assetId, model: null, words: [] }),
        captions_view: ({ assetId }) => ({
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
        recent_projects: () => [],
        "plugin:event|listen": () => 0,
        audio_view: ({ assetId }) => ({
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
        edit_view: editView,
        waveform_window: ({ startMs = 0 }) => ({ peaksPerKilosecond: 1000, startMs, peaks: [] }),
        set_operation_state: (args: { assetId: number; operationId: number; state: string }) => {
          const operation = operations.find((candidate) => candidate.id === args.operationId);
          if (operation !== undefined) operation.state = args.state;
          revision += 1;
          return editView(args);
        },
        sequence_view: sequence,
        // The layers of the clips are measured by the probes of Sprint 14.
        sequence_preview: () => ({
          revision,
          width: 1280,
          height: 720,
          frameRate: [30, 1],
          clips: [],
          regions: [],
          notAnalysed: [],
          overlays: [],
        }),
        assemble_sequence: () =>
          sequencing(() => {
            clips = assets.map((asset) => ({
              id: nextClip++,
              assetId: asset.id,
              startUs: 0,
              endUs: asset.durationMs * 1000,
            }));
          }),
        start_sequence: (args: { assetIds: number[] }) =>
          sequencing(() => {
            clips = args.assetIds.map((assetId) => ({
              id: nextClip++,
              assetId,
              startUs: 0,
              endUs: (assets.find((asset) => asset.id === assetId)?.durationMs ?? 0) * 1000,
            }));
          }),
        insert_clip: (args: { assetId: number; startUs: number; endUs: number; index: number }) =>
          sequencing(() => {
            clips.splice(args.index, 0, {
              id: nextClip++,
              assetId: args.assetId,
              startUs: args.startUs,
              endUs: args.endUs,
            });
          }),
        move_clip: (args: { clipId: number; index: number }) =>
          sequencing(() => {
            const clip = clips.find((candidate) => candidate.id === args.clipId);
            if (clip === undefined) return;
            clips = clips.filter((candidate) => candidate !== clip);
            clips.splice(args.index, 0, clip);
          }),
        trim_clip: (args: { clipId: number; startUs: number; endUs: number }) =>
          sequencing(() => {
            const clip = clips.find((candidate) => candidate.id === args.clipId);
            if (clip !== undefined)
              Object.assign(clip, { startUs: args.startUs, endUs: args.endUs });
          }),
        split_clip: (args: { clipId: number; atUs: number }) =>
          sequencing(() => {
            const index = clips.findIndex((candidate) => candidate.id === args.clipId);
            const clip = clips[index];
            if (clip === undefined) return;
            clips.splice(index + 1, 0, { ...clip, id: nextClip++, startUs: args.atUs });
            clip.endUs = args.atUs;
          }),
        delete_clips: (args: { clipIds: number[] }) =>
          sequencing(() => {
            clips = clips.filter((clip) => !args.clipIds.includes(clip.id));
          }),
        cut_sequence: () => sequencing(() => undefined),
        set_transition: (args: { clipId: number; transition: Entry }) =>
          sequencing(() => {
            const clip = clips.find((candidate) => candidate.id === args.clipId);
            if (clip !== undefined) clip.entry = { ...args.transition };
          }),
        clear_transition: (args: { clipId: number }) =>
          sequencing(() => {
            const clip = clips.find((candidate) => candidate.id === args.clipId);
            if (clip !== undefined) clip.entry = null;
          }),
        "plugin:dialog|save": () => "C:\\saída\\Sequência - ParecerEdit.mp4",
        export_sequence: () => 7,
        export_sequence_interchange: () => "C:\\saída\\Sequência - ParecerEdit.edl",
        "plugin:dialog|open": () => "C:\\músicas\\trilha.mp3",
        sequence_tracks_view: seqTracks,
        add_sequence_music: (args: { path: string; atMs: number }) => {
          revision += 1;
          seqMusic.push({
            id: 90 + seqMusic.length,
            startMs: args.atMs,
            endMs: args.atMs + 30_000,
            trimMs: 0,
            fileMs: 30_000,
            volumeDb: 0,
            fadeInMs: 0,
            fadeOutMs: 0,
            ducked: true,
            name: "trilha.mp3",
            path: args.path,
            missing: false,
            url: "",
            beatsMs: [],
            bpm: null,
          });
          return seqTracks();
        },
        set_sequence_music_span: (args: { musicId: number; startMs: number; endMs: number }) => {
          revision += 1;
          Object.assign(piece(args.musicId) ?? {}, { startMs: args.startMs, endMs: args.endMs });
          return seqTracks();
        },
        set_sequence_music_volume: (args: { musicId: number; volumeDb: number }) => {
          revision += 1;
          Object.assign(piece(args.musicId) ?? {}, { volumeDb: args.volumeDb });
          return seqTracks();
        },
        set_sequence_ducking: (args: typeof seqDucking) => {
          revision += 1;
          seqDucking = { ...args };
          return seqTracks();
        },
        project_settings: () => ({
          name: "Aulas",
          path: "C:\\projetos\\aulas.aeproj",
          createdAt: 1_700_000_000,
          appVersion: "2.1.0",
          schemaVersion: 9,
        }),
        sequence_format: () => format,
        set_sequence_format: (args: { format: typeof format }) => {
          format =
            args.format === null
              ? { width: 1920, height: 1080, rateNum: 30, rateDen: 1, chosen: false }
              : args.format;
          return format;
        },
        undo_sequence: () => travel(undone, redone),
        redo_sequence: () => travel(redone, undone),
      };
      const recorded = new Set([
        "edit_view",
        "set_operation_state",
        "assemble_sequence",
        "start_sequence",
        "insert_clip",
        "move_clip",
        "trim_clip",
        "split_clip",
        "delete_clips",
        "cut_sequence",
        "set_transition",
        "clear_transition",
        "export_sequence",
        "export_sequence_interchange",
        "add_sequence_music",
        "set_sequence_music_span",
        "set_sequence_music_volume",
        "set_sequence_ducking",
        "set_sequence_format",
        "undo_sequence",
        "redo_sequence",
        "undo",
        "redo",
      ]);
      Object.assign(window, {
        __calls: calls,
        __TAURI_INTERNALS__: {
          metadata: {
            currentWindow: { label: "main" },
            currentWebview: { label: "main", windowLabel: "main" },
          },
          transformCallback: () => nextCallback++,
          unregisterCallback: () => undefined,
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
    },
    { assembled },
  );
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

/** The colour of the clip lane at a page point, low in the clip, below its name. */
const clipColour = (page: Page, point: { x: number; y: number }): Promise<number[]> =>
  page.evaluate((at) => {
    const canvas = document.querySelector<HTMLCanvasElement>('canvas[role="img"]');
    const context = canvas?.getContext("2d");
    if (canvas === null || canvas === undefined || context === null || context === undefined)
      return [];
    const box = canvas.getBoundingClientRect();
    const ratio = canvas.width / box.width;
    const x = Math.round((at.x - box.left) * ratio);
    // Over the music lane (32 px) at the bottom and the empty lane of the
    // overlays over it (one row of 16 px and 2).
    const y = Math.round((box.height - 46 - 18) * ratio);
    return Array.from(context.getImageData(x, y, 1, 1).data);
  }, point);

const sequenceCanvas = (page: Page) =>
  page.getByRole("img", { name: /^Linha do tempo da sequência/ });

interface Lane {
  view: TimelineView;
  /** Page coordinates of a sequence instant, in the lane of clips or on the ruler. */
  at: (ms: number, where?: "lane" | "ruler", dx?: number) => { x: number; y: number };
}

async function lane(page: Page, lengthMs: number): Promise<Lane> {
  const box = await sequenceCanvas(page).boundingBox();
  if (box === null) throw new Error("the sequence timeline has no box");
  const view = fitView(lengthMs, box.width);
  return {
    view,
    at: (ms, where = "lane", dx = 0) => ({
      x: box.x + xAt(view, ms) + dx,
      y: box.y + (where === "ruler" ? 8 : 70),
    }),
  };
}

/** A microsecond value within one pixel of `ms` on the view. */
const near = (view: TimelineView, value: unknown, ms: number): boolean =>
  typeof value === "number" && Math.abs(value / 1000 - ms) <= view.msPerPixel * 1.5;

async function drag(
  page: Page,
  from: { x: number; y: number },
  to: { x: number; y: number },
  modifiers: ("Shift" | "Alt")[] = [],
) {
  for (const key of modifiers) await page.keyboard.down(key);
  await page.mouse.move(from.x, from.y);
  await page.mouse.down();
  await page.mouse.move((from.x + to.x) / 2, (from.y + to.y) / 2, { steps: 4 });
  await page.mouse.move(to.x, to.y, { steps: 4 });
  await page.mouse.up();
  for (const key of modifiers) await page.keyboard.up(key);
}

test("the sequence shows its clips and a click on one picks its video for the panels", async ({
  page,
}) => {
  await open(page);
  await expect(sequenceCanvas(page)).toHaveAccessibleName(
    /2 clipes de 2 vídeos, 1 corte fechado, 1:28 no total/,
  );
  const { at } = await lane(page, 88_000);
  // B is from 58 to 88 s of the sequence.
  const point = at(70_000);
  await page.mouse.click(point.x, point.y);
  await expect
    .poll(async () => (await calls(page, "edit_view")).some((args) => args.assetId === 2))
    .toBe(true);
});

test("dragging a clip moves it, and dragging its edge trims it in kept time", async ({ page }) => {
  await open(page);
  await expect(sequenceCanvas(page)).toBeVisible();
  const { at, view } = await lane(page, 88_000);
  // B, dragged to the start, goes before A.
  await drag(page, at(70_000), at(3_000));
  await expect.poll(() => calls(page, "move_clip")).toEqual([{ clipId: 11, index: 0 }]);

  // Now B is 0–30 s and A 30–88 s. The end of A, dragged from 88 s to
  // 70 s, leaves 40 s of A: past its cut of 2 s, so it ends at 42 s of the
  // video.
  await drag(page, at(88_000, "lane", -2), at(70_000), ["Alt"]);
  await expect.poll(async () => (await calls(page, "trim_clip")).length).toBe(1);
  const [trim] = await calls(page, "trim_clip");
  expect(trim?.clipId).toBe(10);
  expect(trim?.startUs).toBe(0);
  expect(near(view, trim?.endUs, 42_000)).toBe(true);
  await expect(sequenceCanvas(page)).toHaveAccessibleName(/2 clipes de 2 vídeos, 1 corte fechado/);
});

test("S splits the clip at the playhead, Delete deletes the clip chosen, and a marked stretch is cut", async ({
  page,
}) => {
  await open(page);
  await expect(sequenceCanvas(page)).toBeVisible();
  const { at, view } = await lane(page, 88_000);
  // The ruler puts the playhead at 20 s of the sequence: 22 s of A, past its cut.
  const ruler = at(20_000, "ruler");
  await page.mouse.click(ruler.x, ruler.y);
  await page.keyboard.press("s");
  await expect.poll(async () => (await calls(page, "split_clip")).length).toBe(1);
  const [split] = await calls(page, "split_clip");
  expect(split?.clipId).toBe(10);
  expect(near(view, split?.atUs, 22_000)).toBe(true);
  await expect(sequenceCanvas(page)).toHaveAccessibleName(/3 clipes de 2 vídeos/);

  // The second piece of A (20–58 s) is chosen and deleted.
  const piece = at(40_000);
  await page.mouse.click(piece.x, piece.y);
  await page.keyboard.press("Delete");
  await expect.poll(() => calls(page, "delete_clips")).toEqual([{ clipIds: [20] }]);
  await expect(sequenceCanvas(page)).toHaveAccessibleName(/2 clipes de 2 vídeos/);

  // Now A is 0–20 s and B 20–50 s: Shift + drag marks 25–35 s, Delete cuts it.
  const lengthNow = await lane(page, 50_000);
  await drag(page, lengthNow.at(25_000), lengthNow.at(35_000), ["Shift", "Alt"]);
  await page.keyboard.press("Delete");
  await expect.poll(async () => (await calls(page, "cut_sequence")).length).toBe(1);
  const [stretch] = await calls(page, "cut_sequence");
  expect(near(lengthNow.view, stretch?.startUs, 25_000)).toBe(true);
  expect(near(lengthNow.view, stretch?.endUs, 35_000)).toBe(true);
});

test("a video dragged from the list lands between the clips", async ({ page }) => {
  await open(page);
  await expect(sequenceCanvas(page)).toBeVisible();
  await page.getByRole("button", { name: "Biblioteca de mídia" }).click();
  const item = page
    .getByRole("list", { name: /mídia/i })
    .getByRole("button", { name: /b-roll ação\.mp4/ });
  const box = await item.boundingBox();
  if (box === null) throw new Error("the video has no box");
  const { at } = await lane(page, 88_000);
  // Past the middle of A (29 s), before the middle of B (73 s): between them.
  await drag(page, { x: box.x + 20, y: box.y + box.height / 2 }, at(50_000));
  await expect
    .poll(() => calls(page, "insert_clip"))
    .toEqual([{ assetId: 2, startUs: 0, endUs: 30_000_000, index: 1 }]);
  await expect(sequenceCanvas(page)).toHaveAccessibleName(
    /3 clipes de 2 vídeos, 1 corte fechado, 1:58 no total/,
  );
});

test("a cut accepted in the panel of a video shortens its clip", async ({ page }) => {
  await open(page);
  await expect(sequenceCanvas(page)).toHaveAccessibleName(/1 corte fechado, 1:28 no total/);
  // A is the video chosen; its suggested cut of 40–44 s is accepted.
  await page.getByRole("button", { name: "Aceitar", exact: true, pressed: false }).click();
  await expect.poll(async () => (await calls(page, "set_operation_state")).length).toBe(1);
  await expect(sequenceCanvas(page)).toHaveAccessibleName(/2 cortes fechados, 1:24 no total/);
});

test("without a sequence, a video dropped on the timeline of one video starts one", async ({
  page,
}) => {
  await open(page, false);
  await expect(page.getByRole("img", { name: /Linha do tempo de entrevista\.mp4/ })).toBeVisible();
  await expect(sequenceCanvas(page)).toHaveCount(0);
  await page.getByRole("button", { name: "Biblioteca de mídia" }).click();
  const item = page
    .getByRole("list", { name: /mídia/i })
    .getByRole("button", { name: /b-roll ação\.mp4/ });
  const box = await item.boundingBox();
  const section = await page.getByRole("region", { name: "Linha do tempo" }).boundingBox();
  if (box === null || section === null) throw new Error("no box");
  // Dropped on the right half: after the video on screen.
  await drag(
    page,
    { x: box.x + 20, y: box.y + box.height / 2 },
    { x: section.x + section.width * 0.75, y: section.y + section.height / 2 },
  );
  await expect.poll(() => calls(page, "start_sequence")).toEqual([{ assetIds: [1, 2] }]);
  await expect(sequenceCanvas(page)).toHaveAccessibleName(/2 clipes de 2 vídeos/);
});

test("the button assembles every video of the project", async ({ page }) => {
  await open(page, false);
  await page.getByRole("button", { name: "Montar sequência" }).click();
  await expect.poll(async () => (await calls(page, "assemble_sequence")).length).toBe(1);
  await expect(sequenceCanvas(page)).toHaveAccessibleName(
    /2 clipes de 2 vídeos, 1 corte fechado, 1:28 no total/,
  );
});

test("on a seam, a transition is put, changed, lengthened, deleted and the deletion undone (S16-A5)", async ({
  page,
}) => {
  await open(page);
  const canvas = sequenceCanvas(page);
  await expect(canvas).toHaveAccessibleName(/nenhuma transição/);
  const box = await canvas.boundingBox();
  if (box === null) throw new Error("the sequence timeline has no box");
  const { at, view } = await lane(page, 88_000);
  // The band of the transitions: the 14 px at the foot of the row of clips,
  // over the music lane (32 px), the empty lane of the overlays (18 px) and
  // the gap of 2 px.
  const band = (ms: number, dx = 0) => ({
    x: at(ms).x + dx,
    y: box.y + box.height - 34 - 18 - 2 - 7,
  });
  // The seam of A and B is at 58 s: its button puts a dissolve of 0.5 s.
  const seam = band(58_000);
  await page.mouse.move(seam.x, seam.y);
  await page.mouse.click(seam.x, seam.y);
  await expect
    .poll(() => calls(page, "set_transition"))
    .toEqual([{ clipId: 11, transition: { kind: "dissolve", durationUs: 500_000 } }]);
  await expect(canvas).toHaveAccessibleName(/1 transição/);

  // A click on it opens its kind and length: one command each.
  await page.mouse.click(seam.x, seam.y);
  await page.getByRole("menuitemradio", { name: "Passar pelo preto" }).click();
  await page.mouse.click(seam.x, seam.y);
  await expect(page.getByRole("menuitemradio", { name: "Passar pelo preto" })).toBeChecked();
  await page.getByRole("menuitemradio", { name: "2 s" }).click();
  await expect
    .poll(async () => (await calls(page, "set_transition")).slice(1))
    .toEqual([
      { clipId: 11, transition: { kind: "black", durationUs: 500_000 } },
      { clipId: 11, transition: { kind: "black", durationUs: 2_000_000 } },
    ]);

  // Eight notches of Ctrl + wheel over the seam bring it close (zoom of 1.25
  // a notch, anchored at the pointer, on a whole pixel as the events give
  // it); then its end, 1 s after the seam, is dragged to 1.25 s: 2.5 s, the
  // same on both sides.
  let zoomed = view;
  await page.keyboard.down("Control");
  for (let notch = 0; notch < 8; notch += 1) {
    await page.mouse.move(Math.round(seam.x), seam.y);
    await page.mouse.wheel(0, -100);
    zoomed = zoomAt(zoomed, 1 / 1.25, Math.round(seam.x) - box.x, 88_000, box.width);
  }
  await page.keyboard.up("Control");
  const close = (ms: number, dx = 0) => ({ x: box.x + xAt(zoomed, ms) + dx, y: seam.y });
  await drag(page, close(59_000, -1), close(59_250));
  await expect.poll(async () => (await calls(page, "set_transition")).length).toBe(4);
  const dragged = (await calls(page, "set_transition"))[3] as {
    clipId: number;
    transition: { kind: string; durationUs: number };
  };
  expect(dragged.clipId).toBe(11);
  expect(dragged.transition.kind).toBe("black");
  const asked = 2 * (timeAt(zoomed, close(59_250).x - box.x) - 58_000);
  expect(Math.abs(dragged.transition.durationUs / 1000 - asked)).toBeLessThanOrEqual(
    zoomed.msPerPixel * 3,
  );
  expect(Math.abs(dragged.transition.durationUs / 1000 - 2_500)).toBeLessThanOrEqual(
    zoomed.msPerPixel * 3,
  );

  // The drag left it chosen: Delete deletes it, and Ctrl+Z brings it back.
  await page.keyboard.press("Delete");
  await expect.poll(() => calls(page, "clear_transition")).toEqual([{ clipId: 11 }]);
  await expect(canvas).toHaveAccessibleName(/nenhuma transição/);
  await page.keyboard.press("Control+z");
  await expect.poll(async () => (await calls(page, "undo_sequence")).length).toBe(1);
  await expect(canvas).toHaveAccessibleName(/1 transição/);
  // Nothing else was asked of the sequence.
  for (const command of ["move_clip", "trim_clip", "delete_clips", "cut_sequence"]) {
    expect(await calls(page, command)).toEqual([]);
  }
});

test("Ctrl+Z undoes a move of the sequence and Ctrl+Shift+Z does it again", async ({ page }) => {
  await open(page);
  await expect(sequenceCanvas(page)).toBeVisible();
  const { at } = await lane(page, 88_000);
  const colourAt = (ms: number) => clipColour(page, at(ms));
  // The first frame of the timeline is drawn.
  await expect.poll(async () => (await colourAt(5_000))[3]).toBe(255);
  // A is at 0–58 s and B at 58–88 s: their colours at 5 s and 80 s.
  const a = await colourAt(5_000);
  const b = await colourAt(80_000);
  expect(a).not.toEqual(b);

  await drag(page, at(70_000), at(3_000));
  await expect.poll(() => calls(page, "move_clip")).toEqual([{ clipId: 11, index: 0 }]);
  // B first now: B's colour at 5 s.
  await expect.poll(() => colourAt(5_000)).toEqual(b);

  await page.keyboard.press("Control+z");
  await expect.poll(async () => (await calls(page, "undo_sequence")).length).toBe(1);
  await expect.poll(() => colourAt(5_000)).toEqual(a);
  await page.keyboard.press("Control+Shift+z");
  await expect.poll(async () => (await calls(page, "redo_sequence")).length).toBe(1);
  await expect.poll(() => colourAt(5_000)).toEqual(b);
  // The undo of one video was never asked for.
  expect(await calls(page, "undo")).toEqual([]);
});

test("the player of the sequence takes the place of the player, and the ruler and the panels move it", async ({
  page,
}) => {
  await open(page);
  const player = page.getByRole("group", { name: "Player da sequência" });
  await expect(player).toBeVisible();
  const timecode = player.locator("span.font-mono");
  await expect(timecode).toHaveText("00:00:00:00");
  const { at } = await lane(page, 88_000);
  // The ruler at 20 s of the sequence.
  const ruler = at(20_000, "ruler");
  await page.mouse.click(ruler.x, ruler.y);
  await expect(timecode).toHaveText(/^00:00:(19:2\d|20:0\d)$/);
  // The suggested cut of A at 40 s, asked for in the panel: 38 s of the
  // sequence, since the cut of 10–12 s is closed before it.
  await page
    .getByTitle(/^Ir para/)
    .nth(1)
    .click();
  await expect(timecode).toHaveText("00:00:38:00");
  // The accepted cut of 10–12 s is closed: its go-to lands on its seam, at
  // 10 s of the sequence, and raises no notice.
  await page
    .getByTitle(/^Ir para/)
    .nth(0)
    .click();
  await expect(timecode).toHaveText("00:00:10:00");
  await expect(page.getByRole("alert")).toHaveCount(0);
});

test("in the sequence, Exportar exports the whole sequence with the options chosen", async ({
  page,
}) => {
  await open(page);
  await expect(sequenceCanvas(page)).toBeVisible();
  await page.getByRole("button", { name: "Exportar", exact: true }).click();
  const dialog = page.getByRole("dialog", { name: "Exportar sequência" });
  await expect(dialog).toContainText("Um segmento por clipe");
  // No subtitles alone for the sequence; the video is the default.
  const target = dialog.getByRole("combobox", { name: /^O que exportar/ });
  await expect(target).toHaveValue("video");
  await expect(target.locator("option")).toHaveCount(4);
  await dialog.getByRole("combobox", { name: /^Formato/ }).selectOption("vertical");
  await dialog.getByRole("button", { name: "Escolher destino e exportar" }).click();
  await expect
    .poll(() => calls(page, "export_sequence"))
    .toEqual([
      {
        outputPath: "C:\\saída\\Sequência - ParecerEdit.mp4",
        options: { preset: "vertical", frameRate: null, quality: null, bitrateKbps: null },
      },
    ]);
});

test("in the sequence, Exportar writes the cuts of every clip as an EDL", async ({ page }) => {
  await open(page);
  await expect(sequenceCanvas(page)).toBeVisible();
  await page.getByRole("button", { name: "Exportar", exact: true }).click();
  const dialog = page.getByRole("dialog", { name: "Exportar sequência" });
  await dialog.getByRole("combobox", { name: /^O que exportar/ }).selectOption("edl");
  await expect(dialog).toContainText("aponta para os vídeos originais");
  await dialog.getByRole("button", { name: "Escolher destino e exportar" }).click();
  await expect
    .poll(() => calls(page, "export_sequence_interchange"))
    .toEqual([{ outputPath: "C:\\saída\\Sequência - ParecerEdit.mp4", format: "edl" }]);
  await expect(page.getByText("Sequência - ParecerEdit.edl")).toBeVisible();
  expect(await calls(page, "export_sequence")).toEqual([]);
});

test("the project settings show the format of the sequence and choose another", async ({
  page,
}) => {
  await open(page);
  await expect(sequenceCanvas(page)).toBeVisible();
  await page.getByRole("button", { name: "Configurações do projeto" }).click();
  const form = page.getByRole("form", { name: "Formato da sequência" });
  await expect(form).toContainText("1920 × 1080, 30 fps");
  await expect(form).toContainText("Vem do primeiro clipe");
  const apply = form.getByRole("button", { name: "Usar este formato" });
  await expect(apply).toBeDisabled();
  await form.getByLabel("Largura").fill("1081");
  await expect(form.getByRole("alert")).toHaveText(
    "Largura e altura precisam ser números pares, de 2 a 8192.",
  );
  await expect(apply).toBeDisabled();
  await form.getByLabel("Largura").fill("1080");
  await form.getByLabel("Altura").fill("1920");
  await form.getByLabel("Quadros por segundo").selectOption({ label: "25" });
  await apply.click();
  await expect(form).toContainText("1080 × 1920, 25 fps");
  await expect(form).toContainText("Escolhido aqui");
  await form.getByRole("button", { name: "Seguir o primeiro clipe" }).click();
  await expect(form).toContainText("1920 × 1080, 30 fps");
  await expect
    .poll(() => calls(page, "set_sequence_format"))
    .toEqual([
      { format: { width: 1080, height: 1920, rateNum: 25, rateDen: 1, chosen: true } },
      { format: null },
    ]);
});

test("in the sequence, the panel of tracks edits the music of the whole sequence", async ({
  page,
}) => {
  await open(page);
  await expect(sequenceCanvas(page)).toBeVisible();
  await page.getByRole("tab", { name: /^Faixas/ }).click();
  const section = page.getByRole("region", { name: "Música da sequência" });
  await expect(section).toContainText("Toca na prévia da sequência e entra na exportação dela");
  await expect(section).toContainText("Nenhuma música na sequência");
  await section.getByRole("button", { name: "Adicionar música" }).click();
  const list = section.getByRole("list", { name: "Trechos de música da sequência" });
  await expect(list).toContainText("trilha.mp3");
  await list.getByLabel("Início (ms)").fill("2000");
  await list.getByLabel("Início (ms)").press("Enter");
  await list.getByLabel("Volume (dB)").fill("-6");
  await list.getByLabel("Volume (dB)").press("Enter");
  await section.getByLabel("Abaixar a música durante a fala").uncheck();
  await expect
    .poll(() => calls(page, "add_sequence_music"))
    .toEqual([{ path: "C:\\músicas\\trilha.mp3", atMs: 0 }]);
  await expect
    .poll(() => calls(page, "set_sequence_music_span"))
    .toEqual([{ musicId: 90, startMs: 2000, endMs: 32_000, trimMs: 0 }]);
  await expect
    .poll(() => calls(page, "set_sequence_music_volume"))
    .toEqual([{ musicId: 90, volumeDb: -6 }]);
  await expect
    .poll(() => calls(page, "set_sequence_ducking"))
    .toEqual([{ enabled: false, depthDb: 15, attackMs: 250, releaseMs: 500 }]);
  // The music of each video is kept to its clip, and the panel says so.
  await expect(page.getByText(/ficam presas ao clipe dele/)).toBeVisible();
});
