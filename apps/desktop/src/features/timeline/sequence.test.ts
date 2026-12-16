import { describe, expect, it } from "vitest";

import type { SequenceView } from "../../bindings";
import answerKey from "./sequence.fixture.json";
import {
  clipIndexAt,
  mirrorDuration,
  seamsOf,
  sequenceOf,
  toSequence,
  toSource,
  type Sequence,
} from "./sequence";

interface Case {
  videos: { assetId: number; durationUs: number; cuts: [number, number][] }[];
  clips: {
    id: number;
    assetId: number;
    startUs: number;
    endUs: number;
    atUs: number;
    durationUs: number;
  }[];
  durationUs: number;
  points: {
    atUs: number;
    point: { index: number; assetId: number; sourceUs: number } | null;
  }[];
}

const cases = answerKey as unknown as Case[];

function load(item: Case): Sequence {
  const view: SequenceView = {
    revision: 1,
    clips: item.clips,
    durationUs: item.durationUs,
    videos: item.videos.map((video) => ({
      assetId: video.assetId,
      durationUs: video.durationUs,
      cuts: video.cuts.map(([startUs, endUs]) => ({ startUs, endUs })),
    })),
    undo: null,
    redo: null,
  };
  return sequenceOf(view);
}

describe("the sequence mirror against the answer key of Rust", () => {
  it("has the cases the Rust test wrote", () => {
    expect(cases.length).toBe(24);
    expect(cases.reduce((sum, item) => sum + item.points.length, 0)).toBeGreaterThan(1000);
  });

  it("finds the length Rust gives every clip, to the microsecond", () => {
    let clips = 0;
    for (const item of cases) {
      const sequence = load(item);
      sequence.clips.forEach((clip, index) => {
        expect(mirrorDuration(sequence, index)).toBe(clip.durationUs);
        clips += 1;
      });
    }
    expect(clips).toBeGreaterThan(100);
  });

  it("maps every sampled sequence instant to the instant Rust shows there", () => {
    for (const item of cases) {
      const sequence = load(item);
      for (const { atUs, point } of item.points) {
        expect(toSource(sequence, atUs)).toEqual(point);
      }
    }
  });

  it("goes back from every sampled instant to the same place", () => {
    let checked = 0;
    for (const item of cases) {
      const sequence = load(item);
      for (const { atUs, point } of item.points) {
        if (point === null) continue;
        const clip = sequence.clips[point.index];
        // A clip of no length shows nothing; the point is in another clip.
        expect(clip?.durationUs).toBeGreaterThan(0);
        expect(toSequence(sequence, point.index, point.sourceUs)).toBe(atUs);
        checked += 1;
      }
    }
    expect(checked).toBeGreaterThan(1000);
  });

  it("control: a mirror whose clips sit 1 ms late is caught", () => {
    let caught = 0;
    let eligible = 0;
    for (const item of cases) {
      const sequence = load(item);
      const late: Sequence = {
        ...sequence,
        clips: sequence.clips.map((clip) => ({ ...clip, atUs: clip.atUs + 1000 })),
      };
      for (const { atUs, point } of item.points) {
        if (point === null) continue;
        eligible += 1;
        const shifted = toSource(late, atUs);
        if (shifted?.sourceUs !== point.sourceUs || shifted.index !== point.index) caught += 1;
      }
    }
    expect(eligible).toBeGreaterThan(1000);
    expect(caught).toBe(eligible);
  });

  it("puts a seam where every cut inside a clip was closed, none at the clip edges", () => {
    for (const item of cases) {
      const sequence = load(item);
      const seams = seamsOf(sequence);
      for (const seam of seams) {
        const index = clipIndexAt(sequence, seam);
        const clip = sequence.clips[index];
        expect(clip).toBeDefined();
        if (clip === undefined) continue;
        expect(seam).toBeGreaterThan(clip.atUs);
        // Just before and at the seam, the video jumps over a cut.
        const before = toSource(sequence, seam - 1);
        const after = toSource(sequence, seam);
        expect(before?.index).toBe(index);
        expect(after?.index).toBe(index);
        expect((after?.sourceUs ?? 0) - (before?.sourceUs ?? 0)).toBeGreaterThan(1);
      }
    }
  });
});
