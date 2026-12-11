import { describe, expect, it, vi } from "vitest";

import type { EffectView, EffectsView } from "@/lib/types";

import {
  audibleEffects,
  dueEffects,
  EffectsPreview,
  fetchWhole,
  type AudioOut,
  type PreviewEffect,
} from "./preview";

vi.mock("@/lib/backend");

function effect(overrides: Partial<EffectView>): EffectView {
  return {
    id: 1,
    state: "accepted",
    manual: false,
    sound: "pop-1",
    startMs: 1000,
    sourceMs: 2000,
    lengthMs: 600,
    trimStartMs: 0,
    offsetMs: 0,
    volumeDb: -6,
    enabled: true,
    missing: false,
    cause: "scene",
    wordId: null,
    url: "http://sfx/pop-1",
    ...overrides,
  };
}

function view(effects: EffectView[]): EffectsView {
  return {
    assetId: 1,
    revision: 1,
    effects,
    marks: [],
    mode: "suggestions",
    intensity: "medium",
  };
}

const at = (start: number): PreviewEffect => ({
  id: start,
  start,
  url: "u",
  offset: 0,
  length: 0.5,
  gain: 1,
});

describe("audibleEffects", () => {
  it("keeps what the export plays, in source seconds", () => {
    const list = audibleEffects(
      view([
        effect({ id: 1, sourceMs: 3000 }),
        effect({ id: 2, state: "suggested" }),
        effect({ id: 3, enabled: false }),
        effect({ id: 4, missing: true, url: null }),
        effect({ id: 5, sourceMs: 1500, volumeDb: 0, trimStartMs: 100 }),
      ]),
    );
    expect(list.map((item) => item.id)).toEqual([5, 1]);
    expect(list[0]).toMatchObject({ start: 1.5, offset: 0.1, gain: 1 });
    expect(list[1]?.gain).toBeCloseTo(0.501, 3);
  });
});

describe("dueEffects", () => {
  const effects = [at(1), at(2), at(3)];
  it("starts what began since the last frame", () => {
    expect(dueEffects(effects, 0.98, 1.02).map((item) => item.start)).toEqual([1]);
    expect(dueEffects(effects, 1.02, 1.06)).toEqual([]);
  });
  it("after a jump or a start, catches only what began a moment ago", () => {
    // A jump over a cut from 1.2 s to 2.05 s: the effect at 2 s, not the one at 1 s.
    expect(dueEffects(effects, 1.2, 2.05).map((item) => item.start)).toEqual([2]);
    expect(dueEffects(effects, null, 2.5)).toEqual([]);
    // Backwards: a seek.
    expect(dueEffects(effects, 3.2, 1.04).map((item) => item.start)).toEqual([1]);
  });
});

describe("EffectsPreview", () => {
  function fakeOut() {
    const started: { offset: number; length: number; gain: number }[] = [];
    const stopped = vi.fn();
    const out: AudioOut = {
      currentTime: 0,
      destination: {} as AudioNode,
      decodeAudioData: () => Promise.resolve({} as AudioBuffer),
      createGain: () => ({ gain: { value: 1 }, connect: vi.fn() }) as unknown as GainNode,
      createBufferSource: () => {
        const source = {
          buffer: null,
          connect: vi.fn(),
          stop: stopped,
          onended: null,
          start: (_when: number, offset: number, length: number) => {
            started.push({ offset, length, gain: 0 });
          },
        };
        return source as unknown as AudioBufferSourceNode;
      },
      resume: () => Promise.resolve(),
      close: () => Promise.resolve(),
    };
    return { out, started, stopped };
  }

  it("plays an effect when the frames reach it, late by what was missed", async () => {
    const { out, started, stopped } = fakeOut();
    const preview = new EffectsPreview(
      () => out,
      () => Promise.resolve(new ArrayBuffer(8)),
    );
    preview.setEffects([at(1)]);
    preview.frame(1.0);
    preview.setPlaying(true);
    preview.frame(0.96);
    preview.frame(1.0);
    await vi.waitFor(() => expect(started).toHaveLength(1));
    expect(started[0]?.offset).toBeCloseTo(0, 6);
    expect(started[0]?.length).toBeCloseTo(0.5, 6);
    preview.setPlaying(false);
    expect(stopped).toHaveBeenCalled();
  });

  it("shows a sound that cannot be read once, and tries it again on the next play", async () => {
    const { out, started } = fakeOut();
    const report = vi.fn();
    let attempts = 0;
    const load = (): Promise<ArrayBuffer> => {
      attempts += 1;
      return attempts <= 2
        ? Promise.reject(new Error("HTTP 413"))
        : Promise.resolve(new ArrayBuffer(8));
    };
    const preview = new EffectsPreview(() => out, load, report);
    // The sound is fetched ahead, and fails.
    preview.setEffects([at(1)]);
    await vi.waitFor(() => expect(report).toHaveBeenCalledOnce());
    expect(report.mock.calls[0]?.[0]).toContain("HTTP 413");
    // Played: fetched again, fails again, not shown twice.
    preview.setPlaying(true);
    preview.frame(0.98);
    preview.frame(1.0);
    await vi.waitFor(() => expect(attempts).toBe(2));
    // Let the second failure settle.
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(report).toHaveBeenCalledOnce();
    // The third time it can be read: it plays.
    preview.setPlaying(false);
    preview.setPlaying(true);
    preview.frame(0.98);
    preview.frame(1.0);
    await vi.waitFor(() => expect(started).toHaveLength(1));
  });

  it("shows a sound that cannot start", async () => {
    const { out } = fakeOut();
    out.createBufferSource = () => {
      throw new Error("no output");
    };
    const report = vi.fn();
    const preview = new EffectsPreview(
      () => out,
      () => Promise.resolve(new ArrayBuffer(8)),
      report,
    );
    preview.setEffects([at(1)]);
    preview.setPlaying(true);
    preview.frame(0.98);
    preview.frame(1.0);
    await vi.waitFor(() => expect(report).toHaveBeenCalledOnce());
    expect(report.mock.calls[0]?.[0]).toContain("no output");
  });

  it("is silent where there is no Web Audio", () => {
    const preview = new EffectsPreview(() => null);
    preview.setEffects([at(1)]);
    preview.setPlaying(true);
    expect(() => preview.frame(1)).not.toThrow();
  });
});

describe("fetchWhole", () => {
  it("joins the ranges of a file larger than one answer", async () => {
    const file = Uint8Array.from({ length: 10 }, (_, index) => index);
    const asked: string[] = [];
    const get = (_url: string, init: RequestInit): Promise<Response> => {
      const range = (init.headers as Record<string, string>).Range ?? "";
      asked.push(range);
      const first = Number(/bytes=(\d+)-/.exec(range)?.[1]);
      const part = file.slice(first, first + 4);
      return Promise.resolve(
        new Response(part, {
          status: 206,
          headers: { "Content-Range": `bytes ${first}-${first + part.length - 1}/10` },
        }),
      );
    };
    const whole = new Uint8Array(await fetchWhole("u", get));
    expect(Array.from(whole)).toEqual(Array.from(file));
    expect(asked).toEqual(["bytes=0-", "bytes=4-", "bytes=8-"]);
  });

  it("takes a plain answer as the whole file and reports a refusal", async () => {
    const ok = () => Promise.resolve(new Response(new Uint8Array([1, 2, 3])));
    expect(new Uint8Array(await fetchWhole("u", ok))).toEqual(new Uint8Array([1, 2, 3]));
    const refused = () => Promise.resolve(new Response(null, { status: 413 }));
    await expect(fetchWhole("u", refused)).rejects.toThrow("413");
  });
});
