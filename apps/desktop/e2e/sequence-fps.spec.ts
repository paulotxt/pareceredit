import { writeFileSync } from "node:fs";

import { expect, test } from "@playwright/test";

const SECONDS = 5;

// A large window on a display scaled to 150%, as in S2-A7 and S12-A3.
test.use({ viewport: { width: 1920, height: 1080 }, deviceScaleFactor: 1.5 });

/**
 * Criterion S13-A4 (ADR 0025, item 22): the timeline of a sequence of 20
 * clips of three videos, two hours long with 3000 accepted cuts closed
 * inside the clips, runs at 60 frames per second while it is zoomed and
 * scrolled on every frame.
 *
 * The Rust side is simulated. The videos last 80, about 50 and about 30
 * minutes (1500, 937 and 563 times 3.2 s), each with a cut of 0.8 s every
 * 3.2 s: 3000 cuts and 40 minutes removed, 120 minutes kept. Each video is split into clips (9, 6 and 5) whose order mixes the
 * videos. Each video has its own sprite of thumbnails, painted here.
 *
 * Criterion S15-A1 (ADR 0029, item 12) runs the same gesture with the music
 * lane: 50 pieces of music over the two hours, with fades and a beat every
 * half second, and 300 regions of the ducking. The pieces drawn are counted
 * on the canvas, so the lane cannot pass by drawing nothing; with
 * `PARECEREDIT_SEQUENCE_MUSIC_UNSIMULATED` the music is not simulated, and
 * the test must fail (the control).
 *
 * Criterion S16-A5 (ADR 0030, item 19) adds 19 transitions, one on each
 * seam, dissolves and blacks in turn. Their blocks are counted on the
 * canvas, in the band at the foot of the row of clips; with
 * `PARECEREDIT_SEQUENCE_TRANSITIONS_UNSIMULATED` the sequence has none, and
 * the test must fail (the control).
 *
 * Criterion S17-A3 (ADR 0031, item 24) adds 50 overlays of the sequence on
 * their lane: 25 pictures on layer 3 and 25 texts on layer 1, each 100 s
 * long every 144 s, with fades. Their blocks are counted on the canvas, a
 * row of the lane at a time; with `PARECEREDIT_SEQUENCE_OVERLAYS_UNSIMULATED`
 * the sequence has none, and the test must fail (the control).
 */
test("the timeline of a sequence of 20 clips and two hours runs at 60 fps", async ({ page }) => {
  const simulated = {
    withMusic: process.env.PARECEREDIT_SEQUENCE_MUSIC_UNSIMULATED === undefined,
    withTransitions: process.env.PARECEREDIT_SEQUENCE_TRANSITIONS_UNSIMULATED === undefined,
    withOverlays: process.env.PARECEREDIT_SEQUENCE_OVERLAYS_UNSIMULATED === undefined,
  };
  await page.addInitScript(({ withMusic, withTransitions, withOverlays }) => {
    const lengthsMs = [4_800_000, 2_998_400, 1_801_600];
    const pieces = [9, 6, 5];
    const CUT_EVERY = 3_200_000;
    const CUT_LENGTH = 800_000;
    /** A sprite of thumbnails for a video, one per 30 s, in hues of its own. */
    const sprite = (video: number, durationMs: number) => {
      const count = Math.ceil(durationMs / 30_000);
      const columns = 12;
      const rows = Math.ceil(count / columns);
      const sheet = document.createElement("canvas");
      sheet.width = columns * 160;
      sheet.height = rows * 90;
      const paint = sheet.getContext("2d");
      for (let tile = 0; tile < count && paint !== null; tile += 1) {
        paint.fillStyle = `hsl(${video * 120 + ((tile * 11) % 60)} 45% ${30 + (tile % 5) * 6}%)`;
        paint.fillRect((tile % columns) * 160, Math.floor(tile / columns) * 90, 160, 90);
      }
      return {
        url: sheet.toDataURL("image/png"),
        columns,
        rows,
        tileWidth: 160,
        tileHeight: 90,
        intervalMs: 30_000,
        count,
      };
    };
    const assets = lengthsMs.map((durationMs, index) => {
      return {
        id: index + 1,
        fileName: `parte ${index + 1}.mp4`,
        originalPath: `C:\\vídeos\\parte ${index + 1}.mp4`,
        missing: false,
        sizeKib: 2_097_152,
        durationMs,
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
        sprite: sprite(index, durationMs),
        analysed: true,
      };
    });
    /** The accepted cuts of a video, in microseconds: 1.2–2.0 s of every 3.2 s, away from the edges of the clips. */
    const cutsOf = (durationUs: number) => {
      const cuts: { startUs: number; endUs: number }[] = [];
      for (let start = 1_200_000; start + CUT_LENGTH <= durationUs; start += CUT_EVERY) {
        cuts.push({ startUs: start, endUs: start + CUT_LENGTH });
      }
      return cuts;
    };
    const videos = assets.map((asset) => ({
      assetId: asset.id,
      durationUs: asset.durationMs * 1000,
      cuts: cutsOf(asset.durationMs * 1000),
    }));
    const kept = (cuts: { startUs: number; endUs: number }[], startUs: number, endUs: number) =>
      cuts.reduce(
        (length, cut) =>
          length - Math.max(0, Math.min(endUs, cut.endUs) - Math.max(startUs, cut.startUs)),
        endUs - startUs,
      );
    // Each video in equal pieces cut at the start of a kept stretch; the
    // pieces of the three videos taken in turn.
    const queues = videos.map((video, index) => {
      const count = pieces[index] ?? 1;
      const step = Math.floor(video.durationUs / count / CUT_EVERY) * CUT_EVERY;
      return Array.from({ length: count }, (_, piece) => ({
        assetId: video.assetId,
        startUs: piece * step,
        endUs: piece === count - 1 ? video.durationUs : (piece + 1) * step,
      }));
    });
    const order: { assetId: number; startUs: number; endUs: number }[] = [];
    while (queues.some((queue) => queue.length > 0)) {
      for (const queue of queues) {
        const next = queue.shift();
        if (next !== undefined) order.push(next);
      }
    }
    let at = 0;
    const clips = order.map((clip, index) => {
      const video = videos[clip.assetId - 1];
      const durationUs = kept(video?.cuts ?? [], clip.startUs, clip.endUs);
      const entry =
        index > 0 && withTransitions
          ? { kind: index % 2 === 0 ? "black" : "dissolve", durationUs: 500_000 }
          : null;
      const view = {
        id: index + 1,
        ...clip,
        atUs: at,
        durationUs,
        entry,
        window: entry === null ? null : { beforeUs: 250_000, afterUs: 250_000 },
      };
      at += durationUs;
      return view;
    });
    const sequence = { revision: 1, clips, durationUs: at, videos, undo: null, redo: null };
    const total = videos.reduce((sum, video) => sum + video.cuts.length, 0);
    Object.assign(window, { __sequenceSize: { clips: clips.length, cuts: total, durationUs: at } });

    const answers: Record<string, (args: never) => unknown> = {
      app_info: () => ({ name: "ParecerEdit", version: "0.0.0" }),
      probe_request: () => ({ kind: "none" }),
      subscribe: () => null,
      current_project: () => ({ id: "p1", name: "Curso", path: "C:\\p\\curso.autoedit", assets }),
      tasks_snapshot: () => [],
      recent_projects: () => [],
      caption_fonts: () => [],
      "plugin:event|listen": () => 0,
      sequence_view: () => sequence,
      sequence_tracks_view: () => ({
        revision: 1,
        music: Array.from({ length: 50 }, (_, index) => {
          const startMs = index * 144_000;
          return {
            id: 100 + index,
            startMs,
            endMs: startMs + 120_000,
            trimMs: 0,
            fileMs: 180_000,
            volumeDb: 0,
            fadeInMs: 2000,
            fadeOutMs: 3000,
            ducked: true,
            name: `trilha ${index + 1}.mp3`,
            path: `C:\\músicas\\trilha ${index + 1}.mp3`,
            missing: false,
            url: "",
            beatsMs: Array.from({ length: 240 }, (_, beat) => startMs + beat * 500),
            bpm: 120,
          };
        }),
        // 25 pictures on layer 3 (index 2) and 25 texts on layer 1 (index 0).
        overlays: !withOverlays
          ? []
          : Array.from({ length: 50 }, (_, index) => {
              const startMs = Math.floor(index / 2) * 288_000 + (index % 2) * 144_000;
              const picture = index % 2 === 0;
              return {
                id: 500 + index,
                startMs,
                endMs: startMs + 100_000,
                fadeInMs: 1500,
                fadeOutMs: 2500,
                x: 0.85,
                y: 0.15,
                width: 0.2,
                opacity: 0.9,
                layer: picture ? 2 : 0,
                image: picture
                  ? {
                      name: `logotipo ${index}.png`,
                      path: `C:\\marcas\\logotipo ${index}.png`,
                      missing: false,
                      url: "",
                      aspect: 1,
                    }
                  : null,
                text: picture
                  ? null
                  : { content: `Legenda ação ${index}`, template: "minimalista", size: 0.06 },
              };
            }),
        ducking: { enabled: true, depthDb: 15, attackMs: 250, releaseMs: 500 },
        regions: Array.from({ length: 300 }, (_, index) => {
          const at = index * 24_000;
          return {
            assetId: (index % 3) + 1,
            region: {
              sourceAtUs: at * 1000,
              attackStartMs: at,
              speechStartMs: at + 250,
              speechEndMs: at + 2250,
              releaseEndMs: at + 2750,
              depthDb: index % 7 === 0 ? 0 : 15,
              adjusted: index % 7 === 0,
            },
          };
        }),
        inOnedrive: false,
      }),
      sequence_preview: () => ({
        revision: 1,
        width: 1280,
        height: 720,
        frameRate: [30, 1],
        clips: [],
        regions: [],
        notAnalysed: [],
        overlays: [],
      }),
      // The first video is the one chosen: its cuts, all accepted.
      edit_view: ({ assetId }: { assetId: number }) => {
        const video = videos[assetId - 1];
        return {
          assetId,
          revision: 1,
          operations: (video?.cuts ?? []).map((cut, index) => ({
            id: assetId * 10_000 + index,
            kind: "cut",
            startMs: cut.startUs / 1000,
            endMs: cut.endUs / 1000,
            state: "accepted",
            manual: false,
            confidence: 90,
            gainCdb: null,
          })),
          sourceDurationMs: (video?.durationUs ?? 0) / 1000,
          outputDurationMs: kept(video?.cuts ?? [], 0, video?.durationUs ?? 0) / 1000,
          undo: null,
          redo: null,
        };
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
      waveform_window: ({ startMs = 0 }: { startMs?: number }) => ({
        peaksPerKilosecond: 1000,
        startMs,
        peaks: [],
      }),
    };
    // The control: the music of the sequence is not simulated.
    if (!withMusic) delete answers.sequence_tracks_view;
    let nextCallback = 1;
    Object.assign(window, {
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
            : Promise.resolve(answer(args as never));
        },
      },
    });
  }, simulated);

  await page.goto("/");
  const canvas = page.getByRole("img", { name: /^Linha do tempo da sequência/ });
  await expect(canvas).toHaveAccessibleName(
    /20 clipes de 3 vídeos, 3000 cortes fechados, 2:00:00 no total/,
  );
  await expect(canvas).toHaveAccessibleName(
    simulated.withTransitions ? /19 transições$/ : /nenhuma transição$/,
  );
  await expect(canvas).toHaveAccessibleName(
    simulated.withOverlays ? /sobreposições: 50;/ : /sobreposições: nenhuma;/,
  );
  // The lane of the overlays has a row per layer used, and one when none is.
  const overlayRows = simulated.withOverlays ? 2 : 1;
  // No error notice: every command the page needed was answered.
  await expect(page.getByRole("alert")).toHaveCount(0);

  const result = await page.evaluate(
    async ({ seconds, overlayRows }) => {
      const element = document.querySelector<HTMLCanvasElement>('canvas[role="img"]');
      if (element === null) throw new Error("there is no canvas");
      const box = element.getBoundingClientRect();
      /** Number of pixels of the canvas that are not the plain background. */
      const drawn = (): number => {
        const context = element.getContext("2d");
        if (context === null) return 0;
        const { data } = context.getImageData(0, 0, element.width, element.height);
        const background = [data[0], data[1], data[2]];
        let count = 0;
        for (let index = 0; index < data.length; index += 4) {
          if (
            data[index] !== background[0] ||
            data[index + 1] !== background[1] ||
            data[index + 2] !== background[2]
          ) {
            count += 1;
          }
        }
        return count;
      };
      /**
       * The pieces of music drawn in the lane under the clips: runs of the green
       * of a piece on a row of pixels near the bottom of the lane, below the
       * envelope of the regions; a run of at most 2 px of another colour (a
       * beat) does not split a piece.
       */
      const musicPieces = (): number => {
        const context = element.getContext("2d");
        if (context === null) return 0;
        const row = Math.floor(((box.height - 5) * element.height) / box.height);
        const { data } = context.getImageData(0, row, element.width, 1);
        let pieces = 0;
        let inside = false;
        let gap = 0;
        for (let x = 0; x < element.width; x += 1) {
          const [red, green, blue] = [data[x * 4] ?? 0, data[x * 4 + 1] ?? 0, data[x * 4 + 2] ?? 0];
          const isPiece = green > red + 40 && green > blue + 40;
          if (isPiece) {
            if (!inside) pieces += 1;
            inside = true;
            gap = 0;
          } else if (inside && ++gap > 2) {
            inside = false;
          }
        }
        return pieces;
      };
      /**
       * The blocks of the transitions drawn in their band, at the foot of the
       * row of clips (over the music lane, 32 px, and its gap of 2 px): runs of
       * the light blue of a block, brighter than any clip and bluer than the
       * playhead.
       */
      const transitionBlocks = (): number => {
        const context = element.getContext("2d");
        if (context === null) return 0;
        // Over the music lane (32 px) and the lane of the overlays (16 px a row and 2).
        const lane = overlayRows * 16 + 2;
        const row = Math.floor(((box.height - 41 - lane) * element.height) / box.height);
        const { data } = context.getImageData(0, row, element.width, 1);
        let blocks = 0;
        let inside = false;
        for (let x = 0; x < element.width; x += 1) {
          const [red, blue] = [data[x * 4] ?? 0, data[x * 4 + 2] ?? 0];
          const isBlock = red > 115 && blue > red + 35;
          if (isBlock && !inside) blocks += 1;
          inside = isBlock;
        }
        return blocks;
      };
      /**
       * The blocks of the overlays drawn on each row of their lane, under the
       * clips and over the music: runs of the accent of a picture or the amber
       * of a text, on a row of pixels near the foot of the blocks, under their
       * fade handles.
       */
      const overlayBlocks = (): number[] => {
        const context = element.getContext("2d");
        if (context === null) return [];
        const laneTop = box.height - 32 - (overlayRows * 16 + 2);
        return Array.from({ length: overlayRows }, (_, index) => {
          const y = laneTop + index * 16 + 11;
          const row = Math.floor((y * element.height) / box.height);
          const { data } = context.getImageData(0, row, element.width, 1);
          let blocks = 0;
          let inside = false;
          for (let x = 0; x < element.width; x += 1) {
            const [red, green, blue] = [
              data[x * 4] ?? 0,
              data[x * 4 + 1] ?? 0,
              data[x * 4 + 2] ?? 0,
            ];
            const picture = red > 130 && blue > red + 50;
            const text = red > 200 && green > 140 && green < 220 && blue < 130;
            const isBlock = picture || text;
            if (isBlock && !inside) blocks += 1;
            inside = isBlock;
          }
          return blocks;
        });
      };
      const signature = (): string => {
        const context = element.getContext("2d");
        if (context === null) return "";
        const { data } = context.getImageData(0, Math.floor(element.height / 2), element.width, 1);
        return Array.from(data.filter((_, index) => index % 16 === 0)).join(",");
      };
      const wheel = (deltaY: number, x: number, shiftKey: boolean): void => {
        element.dispatchEvent(
          new WheelEvent("wheel", {
            deltaY,
            clientX: box.left + x,
            clientY: box.top + box.height / 2,
            shiftKey,
            ctrlKey: !shiftKey,
            bubbles: true,
            cancelable: true,
          }),
        );
      };
      const nextFrame = (): Promise<number> =>
        new Promise((resolve) => requestAnimationFrame(resolve));
      // The sprites decode before the timing starts.
      await new Promise((resolve) => setTimeout(resolve, 800));

      // Zoom in around a moving point, scroll back and forth, zoom out; the
      // canvas is not read while frames are timed.
      const frames: number[] = [];
      const started = performance.now();
      let previous = await nextFrame();
      let index = 0;
      while (performance.now() - started < seconds * 1000) {
        const phase = (performance.now() - started) / (seconds * 1000);
        if (phase < 0.4) wheel(-100, box.width * (0.2 + 0.6 * phase), false);
        else if (phase < 0.8) wheel(index % 120 < 60 ? 180 : -180, box.width / 2, true);
        else wheel(100, box.width / 2, false);
        const now = await nextFrame();
        frames.push(now - previous);
        previous = now;
        index += 1;
      }
      const elapsed = performance.now() - started;

      for (let notch = 0; notch < 40; notch += 1) wheel(100, box.width / 2, false);
      await new Promise((resolve) => setTimeout(resolve, 400));
      const whole = {
        drawn: drawn(),
        signature: signature(),
        music: musicPieces(),
        transitions: transitionBlocks(),
        overlays: overlayBlocks(),
      };
      for (let notch = 0; notch < 12; notch += 1) wheel(-100, box.width / 2, false);
      await new Promise((resolve) => setTimeout(resolve, 400));
      const zoomed = signature();
      const sorted = [...frames].sort((a, b) => a - b);
      const size = (window as unknown as { __sequenceSize: Record<string, number> }).__sequenceSize;
      return {
        frames: frames.length,
        seconds: elapsed / 1000,
        fps: (frames.length * 1000) / frames.reduce((sum, value) => sum + value, 0),
        medianMs: sorted[Math.floor(sorted.length / 2)] ?? 0,
        p95Ms: sorted[Math.floor(sorted.length * 0.95)] ?? 0,
        worstMs: sorted[sorted.length - 1] ?? 0,
        slowFrames: frames.filter((value) => value > 25).length,
        drawnAtStart: whole.drawn,
        musicPieces: whole.music,
        transitionBlocks: whole.transitions,
        overlayBlocks: whole.overlays,
        pictureChanged: zoomed !== whole.signature,
        canvasWidth: element.width,
        clips: size.clips,
        cuts: size.cuts,
        durationUs: size.durationUs,
      };
    },
    { seconds: SECONDS, overlayRows },
  );

  const picture = process.env.PARECEREDIT_SEQUENCE_TIMELINE_PICTURE;
  if (picture !== undefined) {
    await page.mouse.move(400, 300);
    await page.screenshot({ path: picture });
  }
  const report = process.env.PARECEREDIT_SEQUENCE_TIMELINE_REPORT;
  if (report !== undefined) writeFileSync(report, JSON.stringify(result));

  expect(result.clips).toBe(20);
  expect(result.cuts).toBe(3000);
  expect(result.durationUs).toBe(2 * 60 * 60 * 1_000_000);
  // The timeline did draw (ruler, clips, thumbnails, seams) and reacted.
  expect(result.drawnAtStart).toBeGreaterThan(result.canvasWidth * 4);
  expect(result.pictureChanged).toBe(true);
  // The 50 pieces of music, each drawn apart in the lane.
  expect(result.musicPieces).toBe(50);
  // The 19 transitions, each drawn on its seam.
  expect(result.transitionBlocks).toBe(19);
  // The 50 overlays, 25 pictures on the top row and 25 texts under them.
  expect(result.overlayBlocks).toEqual([25, 25]);
  expect(result.fps).toBeGreaterThanOrEqual(58);
  expect(result.slowFrames).toBeLessThanOrEqual(Math.ceil(result.frames * 0.05));
});
