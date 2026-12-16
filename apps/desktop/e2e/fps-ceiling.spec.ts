import { writeFileSync } from "node:fs";

import { expect, test } from "@playwright/test";

const SECONDS = 5;
const REPORT = process.env.PARECEREDIT_CEILING_REPORT;

// The same window and scale as the timeline measures (S2-A7, S8-A3).
test.use({ viewport: { width: 1920, height: 1080 }, deviceScaleFactor: 1.5 });

/**
 * The frame-rate ceiling of this machine and browser: an empty page timed
 * with the same loop as the timeline tests (time between animation frames).
 * A timeline below 58 fps is the environment's fault only when this page is
 * below 58 too (ADR 0023, items 6 and 7). Diagnostic only: it runs in the
 * Sprint 11 regression, where it writes its report, and is skipped otherwise.
 */
test("an empty page reaches the display's frame rate", async ({ page }) => {
  test.skip(REPORT === undefined, "only the Sprint 11 regression measures the ceiling");
  await page.goto("about:blank");
  const result = await page.evaluate(async (seconds) => {
    const nextFrame = (): Promise<number> =>
      new Promise((resolve) => requestAnimationFrame(resolve));
    await new Promise((resolve) => setTimeout(resolve, 500));
    const frames: number[] = [];
    const started = performance.now();
    let previous = await nextFrame();
    while (performance.now() - started < seconds * 1000) {
      const now = await nextFrame();
      frames.push(now - previous);
      previous = now;
    }
    return {
      frames: frames.length,
      fps: (frames.length * 1000) / frames.reduce((sum, value) => sum + value, 0),
      slowFrames: frames.filter((value) => value > 25).length,
    };
  }, SECONDS);
  if (REPORT !== undefined) writeFileSync(REPORT, JSON.stringify(result));
  expect(result.frames).toBeGreaterThan(0);
});
