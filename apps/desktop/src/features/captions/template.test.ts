import { describe, expect, it } from "vitest";

import "@/i18n";

import { templateLabel } from "./template";

describe("template names", () => {
  it("translates the templates that ship with the app", () => {
    expect(templateLabel({ id: "highlight", name: "Highlight" })).toBe("Destaque");
    expect(templateLabel({ id: "social-media", name: "Social Media" })).toBe("Redes sociais");
  });

  it("keeps the name of a template the user made", () => {
    expect(templateLabel({ id: "meu-estilo", name: "Meu estilo" })).toBe("Meu estilo");
  });
});
