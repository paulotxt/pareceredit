import { readFileSync } from "node:fs";

import { expect, test, type Page } from "@playwright/test";

import { openWithTreatedVoice } from "./treated-voice";

const PT = JSON.parse(
  readFileSync(new URL("../src/i18n/locales/pt-BR.json", import.meta.url), "utf8"),
) as { player: { marks: { ready: string; incomplete: string } } };

async function seekTo(page: Page, seconds: number): Promise<void> {
  await page.evaluate(async (seconds) => {
    const video = document.querySelector("video");
    if (video === null) throw new Error("no video");
    await new Promise<void>((resolve) => {
      video.addEventListener("seeked", () => resolve(), { once: true });
      video.currentTime = seconds;
    });
  }, seconds);
}

const video = (page: Page) =>
  page.evaluate(() => {
    const element = document.querySelector("video");
    if (element === null) throw new Error("no video");
    return { time: element.currentTime, paused: element.paused, rate: element.playbackRate };
  });

/** I and O mark a stretch of the media, Delete cuts it (docs/ESPECIFICACAO.md §11). */
test("I, O and Delete cut the stretch between the marks", async ({ page }) => {
  await openWithTreatedVoice(page, 6);
  await expect(page.locator("video")).toBeVisible({ timeout: 20_000 });

  // Delete without marks does nothing.
  await page.keyboard.press("Delete");
  await seekTo(page, 1);
  await page.keyboard.press("i");
  await expect(page.getByText(PT.player.marks.incomplete)).toBeVisible();
  await seekTo(page, 2.5);
  await page.keyboard.press("o");
  await expect(page.getByText(PT.player.marks.ready)).toBeVisible();
  await page.keyboard.press("Delete");
  await expect(page.getByText(PT.player.marks.ready)).toBeHidden();

  const cuts = await page.evaluate(() =>
    (window as unknown as { __calls: { command: string; args: unknown }[] }).__calls.filter(
      (call) => call.command === "cut_range",
    ),
  );
  expect(cuts).toEqual([
    { command: "cut_range", args: { assetId: 1, startMs: 1000, endMs: 2500 } },
  ]);

  // An out mark before the in mark starts the stretch again; Escape clears.
  await page.keyboard.press("o");
  await seekTo(page, 1);
  await page.keyboard.press("o");
  await expect(page.getByText(PT.player.marks.incomplete)).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(page.getByText(PT.player.marks.incomplete)).toBeHidden();
});

/** J, K and L shuttle: faster with each press, backwards with J. */
test("J, K and L play forwards faster, stop, and play backwards", async ({ page }) => {
  await openWithTreatedVoice(page, 6);
  await expect(page.locator("video")).toBeVisible({ timeout: 20_000 });

  await page.keyboard.press("l");
  await expect.poll(async () => (await video(page)).paused).toBe(false);
  await page.keyboard.press("l");
  expect((await video(page)).rate).toBe(2);
  await page.keyboard.press("k");
  expect(await video(page)).toMatchObject({ paused: true, rate: 1 });

  await seekTo(page, 4);
  await page.keyboard.press("j");
  await expect.poll(async () => (await video(page)).time, { timeout: 5_000 }).toBeLessThan(3.5);
  expect((await video(page)).paused).toBe(true);
  await page.keyboard.press("k");
  const stopped = (await video(page)).time;
  await page.waitForTimeout(300);
  expect((await video(page)).time).toBeCloseTo(stopped, 2);
});
