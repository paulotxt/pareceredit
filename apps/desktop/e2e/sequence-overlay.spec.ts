import { readFileSync, writeFileSync } from "node:fs";
import path from "node:path";

import { test } from "@playwright/test";

/**
 * S17-A2 (ADR 0031, item 23, amended): the overlays of the sequence in the
 * preview against the export. `cargo xtask accept --sprint 17` writes into
 * the folder `PARECEREDIT_STAGE_DUMP` names the dump of the project probe
 * and a manifest of the frames to show, as for S14-A3
 * (`sequence-colour.spec.ts`), each with the frame of the program it is.
 *
 * For each frame the page seeks the clip, draws the lossless frame of the
 * source on the stage, and this test takes the picture of the page with the
 * layer of the sequence as the browser shows it; then the same picture with
 * the layer hidden (the guard) and with every element at its opacity
 * without the fades (the control). The acceptance compares the pictures
 * with the export; without the folder the test is skipped.
 */
const DUMP = process.env.PARECEREDIT_STAGE_DUMP;

interface Manifest {
  samples: {
    clip: number;
    sourceUs: number;
    source: string;
    sourceWidth: number;
    sourceHeight: number;
    /** The frame of the program the sample is. */
    frame: number;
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
  draw: (url: string, width: number, height: number, tableOf: number | null) => Promise<void>;
  overlays: () => unknown;
  flattenOverlays: () => Promise<void>;
  hideOverlays: (hidden: boolean) => Promise<void>;
};

test.use({ viewport: { width: 1600, height: 1000 }, deviceScaleFactor: 1 });

test("the overlays of the sequence in the preview give the export (S17-A2)", async ({ page }) => {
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

  const onProbe = {
    overlays: () =>
      page.evaluate(() => (window as unknown as { __stageProbe: Probe }).__stageProbe.overlays()),
    flatten: () =>
      page.evaluate(() =>
        (window as unknown as { __stageProbe: Probe }).__stageProbe.flattenOverlays(),
      ),
    hide: (hidden: boolean) =>
      page.evaluate(
        (value) => (window as unknown as { __stageProbe: Probe }).__stageProbe.hideOverlays(value),
        hidden,
      ),
  };
  const results: {
    boxes: Box[];
    captures: string[];
    guards: string[];
    controls: string[];
    layers: unknown[];
  } = { boxes: [], captures: [], guards: [], controls: [], layers: [] };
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
    await page.evaluate(
      (args) =>
        (window as unknown as { __stageProbe: Probe }).__stageProbe.draw(
          args[0],
          args[1],
          args[2],
          null,
        ),
      [
        `http://dump.test/${encodeURIComponent(sample.source)}`,
        sample.sourceWidth,
        sample.sourceHeight,
      ] as [string, number, number],
    );
    // The pictures of the texts are drawn apart, by the worker.
    await page.waitForTimeout(300);
    results.layers.push(await onProbe.overlays());
    results.captures.push(await capture(box, `captura-${index}.png`));
    await onProbe.hide(true);
    results.guards.push(await capture(box, `guarda-${index}.png`));
    await onProbe.hide(false);
    await onProbe.flatten();
    results.controls.push(await capture(box, `controle-${index}.png`));
  }
  writeFileSync(path.join(folder, "results.json"), JSON.stringify({ ...results, errors }));
});
