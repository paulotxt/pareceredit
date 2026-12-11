import { beforeEach, describe, expect, it, vi } from "vitest";

import "@/i18n";
import { commands } from "@/bindings";
import { useAppStore } from "@/store/app";

import { playMedia, reportError } from "./backend";

vi.mock("@/bindings", () => ({
  commands: { logWebviewError: vi.fn(() => Promise.resolve()) },
}));

function lastNotice() {
  return useAppStore.getState().notices.at(-1);
}

describe("errors of the interface", () => {
  beforeEach(() => {
    vi.spyOn(console, "error").mockImplementation(() => {});
    Object.assign(window, { __TAURI_INTERNALS__: {} });
  });

  it("shows a command error without logging it again", () => {
    reportError({ code: "io", detail: "disco cheio" });
    expect(lastNotice()).toMatchObject({ kind: "error", code: "io", detail: "disco cheio" });
    expect(commands.logWebviewError).not.toHaveBeenCalled();
  });

  it("shows and logs a failure of the interface", () => {
    reportError(new TypeError("x is undefined"));
    expect(lastNotice()).toMatchObject({ code: "unexpected", detail: "TypeError: x is undefined" });
    expect(commands.logWebviewError).toHaveBeenCalledWith("unexpected: TypeError: x is undefined");
  });

  it("ignores a play cut short by a pause, but not a refused one", async () => {
    const before = useAppStore.getState().notices.length;
    const aborted = { play: () => Promise.reject(new DOMException("paused", "AbortError")) };
    playMedia(aborted as unknown as HTMLMediaElement);
    await Promise.resolve();
    await Promise.resolve();
    expect(useAppStore.getState().notices).toHaveLength(before);

    const refused = {
      play: () => Promise.reject(new DOMException("no codec", "NotSupportedError")),
    };
    playMedia(refused as unknown as HTMLMediaElement);
    await vi.waitFor(() => expect(lastNotice()).toMatchObject({ code: "playback" }));
  });
});
