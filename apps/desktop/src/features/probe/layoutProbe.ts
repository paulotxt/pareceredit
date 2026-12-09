import { commands, type LayoutReport } from "@/bindings";

function label(selector: string): string {
  return document.querySelector(selector)?.getAttribute("aria-label") ?? "";
}

/** Reads the base layout from the rendered page, as a user would find it. */
export function readLayout(): LayoutReport {
  return {
    navigationLabel: label("nav"),
    navigationItems: [...document.querySelectorAll("nav button")].map(
      (button) => button.textContent ?? "",
    ),
    topbarLabel: label("header"),
    heading: document.querySelector("main h1")?.textContent ?? "",
    panelLabel: label("aside"),
    timelineLabel: label("main section[aria-label]"),
  };
}

/** Reports the layout to the Rust side once the page has been painted. */
export function reportLayout(): void {
  requestAnimationFrame(() => {
    requestAnimationFrame(() => void commands.layoutProbeReport(readLayout()));
  });
}
