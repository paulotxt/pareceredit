import { expect, test } from "@playwright/test";

test("the web build shows the base layout in Portuguese", async ({ page }) => {
  await page.goto("/");
  await expect(page.getByRole("navigation", { name: "Navegação principal" })).toBeVisible();
  await page.getByRole("button", { name: "Projetos" }).click();
  await expect(page.getByRole("heading", { level: 1, name: "Projetos" })).toBeVisible();
});
