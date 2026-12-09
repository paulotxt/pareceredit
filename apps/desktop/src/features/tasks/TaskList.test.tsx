import { fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import i18n from "@/i18n";
import ptBR from "@/i18n/locales/pt-BR.json";
import { cancelTask } from "@/lib/backend";
import { useAppStore } from "@/store/app";
import { makeTask } from "@/test/fixtures";

import { TaskList } from "./TaskList";

vi.mock("@/lib/backend");

describe("TaskList", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    useAppStore.setState(useAppStore.getInitialState(), true);
  });

  it("says so when there is nothing to show", () => {
    render(<TaskList />);
    expect(screen.getByText(ptBR.tasks.empty)).toBeVisible();
  });

  it("shows progress, stage and times of a running task and cancels it", () => {
    useAppStore.getState().setTasks([makeTask({ id: 9 })]);
    render(<TaskList />);

    expect(
      screen.getByText(i18n.t("tasks.kind.proxy", { subject: "entrevista.mp4" })),
    ).toBeVisible();
    expect(screen.getByRole("progressbar", { name: ptBR.tasks.progress })).toHaveAttribute(
      "aria-valuenow",
      "40",
    );
    expect(
      screen.getByText(
        [
          ptBR.tasks.status.running,
          ptBR.tasks.stage.encoding,
          i18n.t("tasks.elapsed", { time: "0:05" }),
          i18n.t("tasks.remaining", { time: "1:05" }),
        ].join(" · "),
      ),
    ).toBeVisible();

    fireEvent.click(screen.getByRole("button", { name: ptBR.tasks.cancel }));
    expect(cancelTask).toHaveBeenCalledExactlyOnceWith(9);
    // The row stays until the Rust side reports the cancellation.
    expect(useAppStore.getState().tasks[9]).toBeDefined();
  });

  it("shows a stage it has no text for as sent", () => {
    useAppStore.getState().setTasks([makeTask({ stage: "muxing", etaMs: null })]);
    render(<TaskList />);
    expect(screen.getByText(/ · muxing · /)).toBeVisible();
  });

  it("shows why a task failed and lets the user dismiss it", () => {
    useAppStore
      .getState()
      .setTasks([makeTask({ id: 3, kind: "export", status: "failed", error: "disk full" })]);
    render(<TaskList />);

    expect(screen.getByText(ptBR.tasks.status.failed)).toBeVisible();
    expect(screen.getByText(i18n.t("errors.detail", { detail: "disk full" }))).toBeVisible();
    expect(screen.queryByRole("progressbar")).not.toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: ptBR.tasks.dismiss }));
    expect(cancelTask).not.toHaveBeenCalled();
    expect(screen.getByText(ptBR.tasks.empty)).toBeVisible();
  });

  it("lists the newest task first", () => {
    useAppStore
      .getState()
      .setTasks([makeTask({ id: 1, subject: "a.mp4" }), makeTask({ id: 2, subject: "b.mp4" })]);
    render(<TaskList />);
    const rows = screen.getAllByRole("listitem");
    expect(rows[0]).toHaveTextContent("b.mp4");
    expect(rows[1]).toHaveTextContent("a.mp4");
  });
});
