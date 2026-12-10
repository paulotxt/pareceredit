import { fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import i18n from "@/i18n";
import ptBR from "@/i18n/locales/pt-BR.json";
import { prepareAsset } from "@/lib/backend";
import { useAppStore } from "@/store/app";
import { makeAsset, makeTask } from "@/test/fixtures";

import { ProxyWaiting } from "./ProxyWaiting";

vi.mock("@/lib/backend");

const retry = () => screen.queryByRole("button", { name: ptBR.player.makeProxy });

describe("ProxyWaiting", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    useAppStore.setState(useAppStore.getInitialState(), true);
  });

  it("only waits while a task is making the proxy, queued or running", () => {
    useAppStore.getState().upsertTask(makeTask({ kind: "proxy", status: "queued" }));
    render(<ProxyWaiting asset={makeAsset()} />);
    expect(screen.getByText(ptBR.player.waitingProxy)).toBeVisible();
    expect(retry()).not.toBeInTheDocument();
  });

  it("offers to make the proxy when no task is doing it", () => {
    // Cancelled, and an analysis of the same file running: neither is a proxy on its way.
    useAppStore.getState().upsertTask(makeTask({ id: 1, kind: "proxy", status: "cancelled" }));
    useAppStore.getState().upsertTask(makeTask({ id: 2, kind: "analysis" }));
    render(<ProxyWaiting asset={makeAsset({ id: 4 })} />);
    expect(screen.getByText(ptBR.player.noProxy)).toBeVisible();
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
    fireEvent.click(retry() as HTMLElement);
    expect(prepareAsset).toHaveBeenCalledExactlyOnceWith(4);
  });

  it("says that the proxy failed and why", () => {
    useAppStore
      .getState()
      .upsertTask(makeTask({ kind: "proxy", status: "failed", error: "no encoder" }));
    render(<ProxyWaiting asset={makeAsset()} />);
    expect(screen.getByRole("alert")).toHaveTextContent(ptBR.player.proxyFailed);
    expect(screen.getByText(i18n.t("errors.detail", { detail: "no encoder" }))).toBeVisible();
    expect(retry()).toBeEnabled();
  });

  it("offers nothing when the original file is gone", () => {
    render(<ProxyWaiting asset={makeAsset({ missing: true })} />);
    expect(screen.getByText(ptBR.media.missing)).toBeVisible();
    expect(retry()).not.toBeInTheDocument();
  });
});
