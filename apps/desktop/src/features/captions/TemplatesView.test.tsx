import { render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import "@/i18n";
import { fetchCaptionTemplates, reportError } from "@/lib/backend";

import { TemplatesView } from "./TemplatesView";

vi.mock("@/lib/backend");

describe("TemplatesView", () => {
  it("says so when the templates cannot be read, instead of loading for ever", async () => {
    const error = { code: "io", detail: "disk" };
    vi.mocked(fetchCaptionTemplates).mockRejectedValue(error);
    render(<TemplatesView asset={null} />);
    expect(await screen.findByText("Não foi possível ler os templates de legenda.")).toBeVisible();
    expect(reportError).toHaveBeenCalledWith(error);
  });
});
