import { readFileSync, writeFileSync } from "node:fs";
import path from "node:path";

import { test } from "@playwright/test";

/**
 * S14-A3 (ADR 0027, item 12): the colour and the framing of the preview of
 * the sequence against the export. `cargo xtask accept --sprint 14` writes
 * into the folder `PARECEREDIT_STAGE_DUMP` names:
 *
 * - `dump.json`: what the app read for a real project (the dump of the
 *   project probe), with the file behind each address of `stream://`;
 * - `manifest.json`: the frames to show, each with the lossless frame of
 *   its source, decoded by FFmpeg.
 *
 * The page is the player of the sequence the app shows, in a box of the
 * size of the export. For each frame it seeks the clip, draws the frame of
 * the source in place of the frame of the video, and this test takes the
 * picture of the page at a device pixel ratio of 1. The acceptance compares
 * the pictures with the export and judges the criterion; without the
 * folder there is nothing to measure and the test is skipped.
 *
 * S16-A4 (ADR 0030, item 18) runs it on a project with transitions: a
 * sample with a `partner` is the first frame after the cut of a dissolve,
 * where the clip that left waits on its last frame under the one coming
 * in; both stages get the lossless frame of their source.
 */
const DUMP = process.env.PARECEREDIT_STAGE_DUMP;

interface Manifest {
  width: number;
  height: number;
  samples: {
    clip: number;
    sourceUs: number;
    source: string;
    sourceWidth: number;
    sourceHeight: number;
    /** The clip whose table the control of the neighbour's LUT uses, if any. */
    neighbour: number | null;
    /** The last frame of the clip leaving, for the stage that waits in a dissolve (S16-A4). */
    partner?: string | null;
  }[];
}

interface Box {
  left: number;
  top: number;
  width: number;
  height: number;
}

type Probe = {
  show: (clip: number, sourceUs: number) => Promise<Box>;
  draw: (
    url: string,
    width: number,
    height: number,
    tableOf: number | null,
    partner?: boolean,
  ) => Promise<void>;
  showPartner: (clip: number) => Promise<[string, string]>;
};

test.use({ viewport: { width: 1600, height: 1000 }, deviceScaleFactor: 1 });

test("the stage of the sequence gives the colour and the framing of the export (S14-A3)", async ({
  page,
}) => {
  test.skip(DUMP === undefined, "PARECEREDIT_STAGE_DUMP is not set");
  test.setTimeout(600_000);
  const folder = DUMP ?? "";
  const dump = JSON.parse(readFileSync(path.join(folder, "dump.json"), "utf8")) as {
    sequence: unknown;
    assets: unknown;
    preview: unknown;
    media: Record<string, string>;
  };
  const manifest = JSON.parse(readFileSync(path.join(folder, "manifest.json"), "utf8")) as Manifest;
  // The proxies and the tables the app serves on `stream://`, from the same
  // files; the frames of the sources from the folder.
  await page.route("http://stream.localhost/**", async (route) => {
    const address = route.request().url().split("?")[0] ?? "";
    const file = dump.media[address];
    if (file === undefined) return route.fulfill({ status: 404 });
    // The media elements ask for ranges, as the protocol of the app serves.
    const body = readFileSync(file);
    const cors = { "Access-Control-Allow-Origin": "*", "Accept-Ranges": "bytes" };
    const range = /bytes=(\d*)-(\d*)/.exec(route.request().headers()["range"] ?? "");
    if (range === null) return route.fulfill({ body, headers: cors });
    const first = range[1] === "" ? body.length - Number(range[2]) : Number(range[1]);
    const last = range[1] !== "" && range[2] !== "" ? Number(range[2]) : body.length - 1;
    return route.fulfill({
      status: 206,
      body: body.subarray(first, last + 1),
      headers: { ...cors, "Content-Range": `bytes ${first}-${last}/${body.length}` },
    });
  });
  await page.route("http://dump.test/**", (route) =>
    route.fulfill({
      path: path.join(folder, decodeURIComponent(new URL(route.request().url()).pathname.slice(1))),
      headers: { "Access-Control-Allow-Origin": "*" },
    }),
  );
  await page.addInitScript(
    (data: { sequence: unknown; assets: unknown; preview: unknown }) => {
      let nextCallback = 1;
      Object.assign(window, {
        __stageDump: data,
        __TAURI_INTERNALS__: {
          metadata: {
            currentWindow: { label: "main" },
            currentWebview: { label: "main", windowLabel: "main" },
          },
          transformCallback: () => nextCallback++,
          unregisterCallback: () => undefined,
          invoke: (command: string) =>
            command === "probe_request"
              ? Promise.resolve({ kind: "none" })
              : Promise.reject(new Error(`command not simulated: ${command}`)),
        },
      });
    },
    { sequence: dump.sequence, assets: dump.assets, preview: dump.preview },
  );
  const errors: string[] = [];
  page.on("pageerror", (error) => errors.push(error.message));
  await page.goto("/");
  await page.waitForFunction(() => "__stageProbe" in window);

  const results: {
    captures: (string | null)[];
    neighbours: (string | null)[];
    boxes: Box[];
    opacities: ([string, string] | null)[];
  } = {
    captures: [],
    neighbours: [],
    boxes: [],
    opacities: [],
  };
  const capture = async (box: Box, file: string): Promise<string> => {
    await page.screenshot({
      path: path.join(folder, file),
      clip: { x: box.left, y: box.top, width: box.width, height: box.height },
    });
    return file;
  };
  for (const [index, sample] of manifest.samples.entries()) {
    const box = await page.evaluate(
      ([clip, sourceUs]) =>
        (window as unknown as { __stageProbe: Probe }).__stageProbe.show(clip, sourceUs),
      [sample.clip, sample.sourceUs] as const,
    );
    results.boxes.push(box);
    const draw = (tableOf: number | null) =>
      page.evaluate(
        (args) =>
          (window as unknown as { __stageProbe: Probe }).__stageProbe.draw(
            args[0],
            args[1],
            args[2],
            args[3],
          ),
        [
          `http://dump.test/${encodeURIComponent(sample.source)}`,
          sample.sourceWidth,
          sample.sourceHeight,
          tableOf,
        ] as [string, number, number, number | null],
      );
    const partner = sample.partner ?? null;
    if (partner === null) {
      results.opacities.push(null);
    } else {
      results.opacities.push(
        await page.evaluate(
          (clip) => (window as unknown as { __stageProbe: Probe }).__stageProbe.showPartner(clip),
          sample.clip,
        ),
      );
      await page.evaluate(
        (args) =>
          (window as unknown as { __stageProbe: Probe }).__stageProbe.draw(
            args[0],
            args[1],
            args[2],
            null,
            true,
          ),
        [
          `http://dump.test/${encodeURIComponent(partner)}`,
          sample.sourceWidth,
          sample.sourceHeight,
        ] as [string, number, number],
      );
    }
    await draw(null);
    results.captures.push(await capture(box, `captura-${index}.png`));
    if (sample.neighbour === null) {
      results.neighbours.push(null);
    } else {
      await draw(sample.neighbour);
      results.neighbours.push(await capture(box, `captura-${index}-vizinha.png`));
    }
  }
  writeFileSync(path.join(folder, "results.json"), JSON.stringify({ ...results, errors }));
});
