import { readFileSync, writeFileSync } from "node:fs";
import path from "node:path";

import { expect, test } from "@playwright/test";

/**
 * S9-A3 (ADR 0020, item 24): the real shader of the preview against the
 * export, on the frames `cargo xtask accept --sprint 9` writes into the
 * folder `PARECEREDIT_COLOUR_DUMP` names. Without it there is nothing to
 * measure and the test is skipped.
 *
 * It records every number in `results.json` and as `METRIC` lines; the
 * acceptance judges the criterion. Here only the controls are asserted:
 * they prove the metric sees the colour and an interpolation error.
 */
const DUMP = process.env.PARECEREDIT_COLOUR_DUMP;

interface Manifest {
  size: number;
  picture: { width: number; height: number };
  adjustments: string[];
  fixtures: { name: string; width: number; height: number }[];
  frames_ms: number[];
}

interface Measure {
  meanPct: number;
  p99: number;
  max: number;
  /** Signed mean difference of each channel, in levels. */
  bias: [number, number, number];
}

/** Mean absolute difference in % of 255. */
function difference(a: Buffer, b: Buffer): number {
  let sum = 0;
  for (let index = 0; index < a.length; index += 1)
    sum += Math.abs((a[index] ?? 0) - (b[index] ?? 0));
  return (sum / a.length / 255) * 100;
}

test("the preview shader gives the colour of the export (S9-A3)", async ({ page }) => {
  test.skip(DUMP === undefined, "PARECEREDIT_COLOUR_DUMP is not set");
  test.setTimeout(600_000);
  const dump = DUMP ?? "";
  const manifest = JSON.parse(readFileSync(path.join(dump, "manifest.json"), "utf8")) as Manifest;
  const url = (file: string): string => `http://dump.test/${file}`;
  await page.route("http://dump.test/**", (route) =>
    route.fulfill({
      path: path.join(dump, decodeURIComponent(new URL(route.request().url()).pathname.slice(1))),
      headers: { "Access-Control-Allow-Origin": "*" },
    }),
  );
  await page.addInitScript(() => {
    let nextCallback = 1;
    Object.assign(window, {
      // Asks main.tsx for the colour renderer instead of the app.
      __colourMeasurement: true,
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
  });
  await page.goto("/");
  await page.waitForFunction(() => "__colourProbe" in window);

  type Probe = {
    table: (url: string, size: number) => Promise<void>;
    compare: (
      input: string,
      expected: string,
      width: number,
      height: number,
      interpolation?: string,
    ) => Promise<Measure>;
    compareThrough420: (
      input: string,
      expected: string,
      width: number,
      height: number,
    ) => Promise<Measure>;
    video: (
      url: string,
      seconds: number,
      expected: string,
      width: number,
      height: number,
    ) => Promise<Measure>;
  };
  const table = (file: string, size: number) =>
    page.evaluate(
      ([file, size]) =>
        (window as unknown as { __colourProbe: Probe }).__colourProbe.table(
          file as string,
          size as number,
        ),
      [url(file), size] as const,
    );
  const compare = (
    input: string,
    expected: string,
    width: number,
    height: number,
    interpolation = "trilinear",
  ) =>
    page.evaluate(
      (args) =>
        (window as unknown as { __colourProbe: Probe }).__colourProbe.compare(
          args[0],
          args[1],
          args[2],
          args[3],
          args[4],
        ),
      [url(input), url(expected), width, height, interpolation] as [
        string,
        string,
        number,
        number,
        string,
      ],
    );

  const results: Record<string, number> = {};
  const record = (name: string, value: number): void => {
    results[name] = value;
    process.stdout.write(`METRIC ${name} ${value.toFixed(4)}\n`);
  };

  // Lossless parity: the shader on the test picture against lut3d.
  const { width: pw, height: ph } = manifest.picture;
  for (const adjustment of manifest.adjustments) {
    await table(`tables/${adjustment}.f32`, manifest.size);
    const parity = await compare("lossless/source.rgb", `lossless/${adjustment}.rgb`, pw, ph);
    record(`s9a3_lossless_${adjustment}_pct`, parity.meanPct);
    record(`s9a3_lossless_${adjustment}_p99`, parity.p99);
    record(`s9a3_lossless_${adjustment}_max`, parity.max);
  }
  // Controls with (a): nearest point, and the table moved by one cell.
  await table("tables/a.f32", manifest.size);
  const nearest = await compare("lossless/source.rgb", "lossless/a.rgb", pw, ph, "nearest");
  record("s9a3_control_nearest_pct", nearest.meanPct);
  record("s9a3_control_nearest_p99", nearest.p99);
  record("s9a3_control_nearest_max", nearest.max);
  await table("tables/a-shifted.f32", manifest.size);
  const shifted = await compare("lossless/source.rgb", "lossless/a.rgb", pw, ph);
  record("s9a3_control_shifted_pct", shifted.meanPct);
  record("s9a3_control_shifted_p99", shifted.p99);
  record("s9a3_control_shifted_max", shifted.max);
  // The controls of ADR 0020, item 24, as fixed before measuring, asked
  // for more than 1 % on the mean: a 65-point table moves at most 4
  // levels, which the mean cannot see. The per-pixel control replaces it
  // (note of S9-T07): the shader is off by the rounding of the last bit at
  // most, and each control by more.
  for (const adjustment of manifest.adjustments)
    expect(results[`s9a3_lossless_${adjustment}_max`]).toBeLessThanOrEqual(1);
  expect(nearest.max).toBeGreaterThan(1);
  expect(shifted.max).toBeGreaterThan(1);

  // Through the export: P (the shader on B) against E, worst of the frames.
  for (const fixture of manifest.fixtures) {
    const { name, width, height } = fixture;
    for (const adjustment of manifest.adjustments) {
      await table(`tables/${adjustment}.f32`, manifest.size);
      let plain = 0;
      let plainP99 = 0;
      let neutral = 0;
      let through420 = 0;
      let control = Number.POSITIVE_INFINITY;
      for (const at of manifest.frames_ms) {
        const e = `${name}/${at}-${adjustment}.rgb`;
        const p = await compare(`${name}/${at}-plain.rgb`, e, width, height);
        plain = Math.max(plain, p.meanPct);
        plainP99 = Math.max(plainP99, p.p99);
        neutral = Math.max(
          neutral,
          (await compare(`${name}/${at}-neutral.rgb`, e, width, height)).meanPct,
        );
        through420 = Math.max(
          through420,
          (
            await page.evaluate(
              (args) =>
                (window as unknown as { __colourProbe: Probe }).__colourProbe.compareThrough420(
                  args[0],
                  args[1],
                  args[2],
                  args[3],
                ),
              [url(`${name}/${at}-plain.rgb`), url(e), width, height] as [
                string,
                string,
                number,
                number,
              ],
            )
          ).meanPct,
        );
        control = Math.min(
          control,
          difference(
            readFileSync(path.join(dump, `${name}/${at}-plain.rgb`)),
            readFileSync(path.join(dump, e)),
          ),
        );
      }
      record(`s9a3_preview_${name}_${adjustment}_worst_pct`, plain);
      record(`s9a3_preview_${name}_${adjustment}_worst_p99`, plainP99);
      record(`s9a3_preview_neutral_${name}_${adjustment}_worst_pct`, neutral);
      record(`s9a3_preview_420_${name}_${adjustment}_worst_pct`, through420);
      record(`s9a3_control_${name}_${adjustment}_least_pct`, control);
      expect(control).toBeGreaterThan(1);
    }
    // Diagnostic: the webview's decoder against FFmpeg's, without colour.
    const rate = name === "picture" ? 25 : 30;
    // The frame FFmpeg decoded at `at` is the one the webview shows from
    // `at` to `at` plus one frame; the neighbours tell a frame off by one
    // from a difference of decoding.
    let decoder = 0;
    for (const at of manifest.frames_ms) {
      const measures: Measure[] = [];
      for (const offset of [-1, 0, 1]) {
        measures.push(
          await page.evaluate(
            (args) =>
              (window as unknown as { __colourProbe: Probe }).__colourProbe.video(
                args[0],
                args[1],
                args[2],
                args[3],
                args[4],
              ),
            [
              url(`${name}/plain.mp4`),
              at / 1000 + (offset + 0.5) / rate,
              url(`${name}/${at}-plain.rgb`),
              width,
              height,
            ] as [string, number, string, number, number],
          ),
        );
      }
      const [before, same, after] = measures;
      if (same === undefined || before === undefined || after === undefined) continue;
      decoder = Math.max(decoder, same.meanPct);
      process.stdout.write(
        `DIAGNOSTIC webview ${name} ${at} ms: ${same.meanPct.toFixed(3)} % ` +
          `(frame before ${before.meanPct.toFixed(3)} %, after ${after.meanPct.toFixed(3)} %), ` +
          `bias ${same.bias.map((value) => value.toFixed(2)).join(" ")}`,
      );
    }
    record(`s9a3_webview_decoder_${name}_worst_pct`, decoder);
  }
  writeFileSync(path.join(dump, "results.json"), JSON.stringify(results, null, 2));
});
