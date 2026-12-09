import { fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, describe, expect, it } from "vitest";

import ptBR from "@/i18n/locales/pt-BR.json";
import { useUiStore } from "@/store/ui";

import { AppShell } from "./AppShell";

describe("AppShell", () => {
  beforeEach(() => useUiStore.setState({ section: "home" }));

  it("renders the base layout with texts from i18n", () => {
    render(<AppShell />);
    expect(screen.getByRole("navigation", { name: ptBR.nav.label })).toBeInTheDocument();
    expect(screen.getByRole("heading", { level: 1, name: ptBR.sections.home.title })).toBeVisible();
    expect(screen.getByRole("complementary", { name: ptBR.panel.label })).toBeInTheDocument();
    expect(screen.getByText(ptBR.timeline.empty)).toBeInTheDocument();
  });

  it("switches the section when a sidebar item is clicked", () => {
    render(<AppShell />);
    fireEvent.click(screen.getByRole("button", { name: ptBR.nav.projects }));
    expect(
      screen.getByRole("heading", { level: 1, name: ptBR.sections.projects.title }),
    ).toBeVisible();
    expect(screen.getByRole("button", { name: ptBR.nav.projects })).toHaveAttribute(
      "aria-current",
      "page",
    );
  });
});
