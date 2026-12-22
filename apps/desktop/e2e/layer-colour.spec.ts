import { readFileSync, writeFileSync } from "node:fs";
import path from "node:path";

import { expect, test } from "@playwright/test";

/**
 * The guard of S18-A1 (ADR 0032, item 13): Edge reads the exports of
 * `ae-export/tests/layer_colour.rs` through a `<canvas>`, at the same
 * frames and over the same regions, and its colour must agree with the
 * reading of item 12 (`found` in `leitura.json`) within 2 levels.
 *
 * `cargo xtask accept --sprint 18` sets `PARECEREDIT_LAYER_COLOUR` to the
 * folder of `leitura.json`; without it there is nothing to read and the
 * test is skipped. Every number goes to `leitura-edge.json` and to METRIC
 * lines; the acceptance judges the criterion.
 */
const FOLDER = process.env.PARECEREDIT_LAYER_COLOUR;

interface Region {
  x: number;
  y: number;
  width: number;
  height: number;
}

interface Place {
  layer: string;
  at: number;
  region: Region | null;
  mask: string | null;
  found: [number, number, number];
}

interface Export {
  source: string;
  file: string;
  width: number;
  height: number;
  rate: number;
  places: Place[];
}

interface Read {
  source: string;
  layer: string;
  at: number;
  edge: [number, number, number];
  found: [number, number, number];
  levels: number;
}

test("Edge reads the burned layers as the rule does (S18-A1 guard)", async ({ page }) => {
  test.skip(FOLDER === undefined, "PARECEREDIT_LAYER_COLOUR is not set");
  test.setTimeout(600_000);
  const folder = FOLDER ?? "";
  const exports = JSON.parse(readFileSync(path.join(folder, "leitura.json"), "utf8")) as Export[];
  // The exports are served with byte ranges, as a file server would: the
  // seek of a `<video>` asks for them.
  await page.route("http://leitura.test/**", (route) => {
    const name = decodeURIComponent(new URL(route.request().url()).pathname.slice(1));
    if (name === "index.html")
      return route.fulfill({ contentType: "text/html", body: "<!doctype html><body></body>" });
    const body = readFileSync(path.join(folder, name));
    const range = /bytes=(\d+)-(\d*)/.exec(route.request().headers()["range"] ?? "");
    if (range === null)
      return route.fulfill({
        body,
        headers: { "Content-Type": "video/mp4", "Accept-Ranges": "bytes" },
      });
    const first = Number(range[1]);
    const last = range[2] === "" ? body.length - 1 : Math.min(Number(range[2]), body.length - 1);
    return route.fulfill({
      status: 206,
      body: body.subarray(first, last + 1),
      headers: {
        "Content-Type": "video/mp4",
        "Accept-Ranges": "bytes",
        "Content-Range": `bytes ${first}-${last}/${body.length}`,
      },
    });
  });
  await page.goto("http://leitura.test/index.html");

  const reads: Read[] = [];
  for (const exported of exports) {
    // The instants of the export, each read once.
    const instants = [...new Set(exported.places.map((place) => place.at))];
    for (const at of instants) {
      // The middle of the frame the Rust test decodes (`floor(at * rate)`).
      const time = (Math.floor(at * exported.rate) + 0.5) / exported.rate;
      const places = exported.places.filter((place) => place.at === at);
      // The means are taken in the page: only three numbers a place come
      // back. A mask goes in as base64, one byte a pixel.
      const measured = await page.evaluate(
        async ({ url, time, width, height, regions }) => {
          const video = document.createElement("video");
          video.muted = true;
          video.preload = "auto";
          video.src = url;
          await new Promise<void>((resolve, reject) => {
            video.onloadeddata = () => resolve();
            video.onerror = () => reject(new Error(`the video ${url} does not load`));
          });
          // The frame is drawn once it is presented after the seek; a
          // paused video may not call back, so the seek alone also ends
          // the wait after a second.
          const presented = new Promise<void>((resolve) => {
            video.requestVideoFrameCallback(() => resolve());
            setTimeout(resolve, 1000);
          });
          const seeked = new Promise<void>((resolve) => {
            video.onseeked = () => resolve();
          });
          video.currentTime = time;
          await seeked;
          await presented;
          const canvas = document.createElement("canvas");
          canvas.width = width;
          canvas.height = height;
          const context = canvas.getContext("2d", { willReadFrequently: true });
          if (context === null) throw new Error("no 2d context");
          context.drawImage(video, 0, 0, width, height);
          const data = context.getImageData(0, 0, width, height).data;
          const shownAt = video.currentTime;
          video.removeAttribute("src");
          video.load();
          const means = regions.map((place) => {
            const mask = place.mask === null ? null : atob(place.mask);
            const sum = [0, 0, 0];
            let count = 0;
            for (let index = 0; index < width * height; index += 1) {
              if (mask !== null) {
                if (mask.charCodeAt(index) !== 1) continue;
              } else if (place.region !== null) {
                const x = index % width;
                const y = Math.floor(index / width);
                const r = place.region;
                if (x < r.x || x >= r.x + r.width || y < r.y || y >= r.y + r.height) continue;
              }
              for (let channel = 0; channel < 3; channel += 1)
                sum[channel] = (sum[channel] ?? 0) + (data[index * 4 + channel] ?? 0);
              count += 1;
            }
            return { mean: sum.map((value) => value / count), count };
          });
          return { means, shownAt };
        },
        {
          url: `http://leitura.test/${encodeURIComponent(exported.file)}`,
          time,
          width: exported.width,
          height: exported.height,
          regions: places.map((place) => ({
            region: place.region,
            mask:
              place.mask === null
                ? null
                : readFileSync(path.join(folder, place.mask)).toString("base64"),
          })),
        },
      );
      // The seek must land on the frame the Rust test reads.
      expect(
        Math.abs(measured.shownAt - time),
        `${exported.source} at ${at}: Edge shows ${measured.shownAt} s`,
      ).toBeLessThan(0.5 / exported.rate);
      places.forEach((place, index) => {
        const { mean, count } = measured.means[index] ?? { mean: [], count: 0 };
        expect(count, `${exported.source} ${place.layer}: the region is empty`).toBeGreaterThan(
          100,
        );
        const edge = mean as [number, number, number];
        const levels = Math.max(
          ...edge.map((value, channel) => Math.abs(value - (place.found[channel] ?? 0))),
        );
        const read = {
          source: exported.source,
          layer: place.layer,
          at,
          edge,
          found: place.found,
          levels,
        };
        reads.push(read);
        process.stdout.write(
          `METRIC s18a1-edge ${JSON.stringify({ ...read, shownAt: measured.shownAt })}\n`,
        );
      });
    }
  }
  writeFileSync(path.join(folder, "leitura-edge.json"), JSON.stringify(reads, null, 2));
  expect(reads.length).toBe(exports.reduce((total, exported) => total + exported.places.length, 0));
});
