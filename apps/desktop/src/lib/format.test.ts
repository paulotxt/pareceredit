import { describe, expect, it } from "vitest";

import {
  fileName,
  fileStem,
  formatBytes,
  formatDuration,
  formatFps,
  formatPrecise,
  formatTimecode,
  framesPerSecond,
} from "./format";

describe("format", () => {
  it("formats precise times with tenths", () => {
    expect(formatPrecise(0)).toBe("0:00.0");
    expect(formatPrecise(11_688)).toBe("0:11.7");
    expect(formatPrecise(59_960)).toBe("1:00.0");
    expect(formatPrecise(3_723_450)).toBe("62:03.5");
    expect(formatPrecise(-5)).toBe("0:00.0");
  });

  it("formats durations", () => {
    expect(formatDuration(0)).toBe("0:00");
    expect(formatDuration(44_333_333)).toBe("0:44");
    expect(formatDuration(3_723_000_000)).toBe("1:02:03");
    expect(formatDuration(-5)).toBe("0:00");
  });

  it("formats timecodes by frame", () => {
    expect(formatTimecode(0, 30)).toBe("00:00:00:00");
    expect(formatTimecode(1, 30)).toBe("00:00:01:00");
    expect(formatTimecode(29 / 30, 30)).toBe("00:00:00:29");
    expect(formatTimecode(3661.5, 25)).toBe("01:01:01:12");
    // A frame whose reported time is a hair under its start.
    expect(formatTimecode(0.999_99, 30)).toBe("00:00:01:00");
  });

  it("formats sizes in the given locale", () => {
    expect(formatBytes(512, "pt-BR")).toBe("512 B");
    expect(formatBytes(16_000_000, "pt-BR")).toBe("15,3 MB");
    expect(formatBytes(3 * 1024 ** 3, "en-US")).toBe("3.0 GB");
  });

  it("formats frame rates", () => {
    expect(framesPerSecond([30000, 1001])).toBeCloseTo(29.97, 2);
    expect(framesPerSecond(null)).toBeNull();
    expect(framesPerSecond([30, 0])).toBeNull();
    expect(formatFps([30000, 1001], "pt-BR")).toBe("29,97");
    expect(formatFps([25, 1], "pt-BR")).toBe("25");
  });

  it("splits paths of both kinds", () => {
    expect(fileName("C:\\vídeos\\ação e vídeos\\fala base.mp4")).toBe("fala base.mp4");
    expect(fileName("/home/ana/a.mov")).toBe("a.mov");
    expect(fileStem("C:\\p\\meu projeto.v2.autoedit")).toBe("meu projeto.v2");
    expect(fileStem("sem extensão")).toBe("sem extensão");
  });
});
