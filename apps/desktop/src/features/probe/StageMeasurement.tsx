/**
 * The S14-A3 measurement of the colour and the framing of the preview of the
 * sequence (ADR 0027, item 12). The page is the player of the sequence the
 * app shows, fed with what the app read for a real project (the dump of the
 * project probe), in a box of the exact size of the export. For each frame
 * the test asks for, the stage seeks the clip, and the frame of the source
 * the export read, decoded without loss by FFmpeg, is drawn in place of the
 * frame of the video. The test takes the picture of the page.
 */
import { useEffect, useMemo, useRef } from "react";

import type {
  AssetView_Serialize as AssetView,
  SequencePreviewView_Serialize as SequencePreviewView,
  SequenceView_Serialize as SequenceView,
} from "@/bindings";
import { SequencePlayer, type SequencePlayerHandle } from "@/features/player/SequencePlayer";
import { sequenceOf, toSequence } from "@/features/timeline/sequence";

/** What the project probe reported with `dump` (S14-A3). */
export interface StageDump {
  sequence: SequenceView;
  assets: AssetView[];
  preview: SequencePreviewView;
}

/** What the test of S14-A3 calls on the page. */
export interface StageProbe {
  /**
   * Seeks the source instant `sourceUs` of clip `clip` and waits until the
   * stage on screen holds it, at rest; the box of the format on the page.
   */
  show: (
    clip: number,
    sourceUs: number,
  ) => Promise<{ left: number; top: number; width: number; height: number }>;
  /**
   * Draws the picture at `url` (`width` × `height` RGB) in place of the
   * frame on screen, through the colour of its clip, or the table of clip
   * `tableOf` (the control of the neighbour's LUT).
   */
  draw: (url: string, width: number, height: number, tableOf: number | null) => Promise<void>;
}

const SETTLE_MS = 10_000;

const pause = (ms: number): Promise<void> => new Promise((resolve) => setTimeout(resolve, ms));

/** The width and the height of the export, from the format of the sequence. */
function exportSize(preview: SequencePreviewView): { width: number; height: number } {
  return { width: preview.width, height: preview.height };
}

export function StageMeasurement({ dump }: { dump: StageDump }) {
  const player = useRef<SequencePlayerHandle>(null);
  const sequence = useMemo(() => sequenceOf(dump.sequence), [dump]);
  const size = exportSize(dump.preview);

  useEffect(() => {
    const handle = (): SequencePlayerHandle => {
      if (player.current === null) throw new Error("the player is not mounted");
      return player.current;
    };
    const settledOn = (clip: number): boolean => {
      const { active, tags } = handle().stages();
      const video = document.querySelector<HTMLVideoElement>(
        `[data-testid="sequence-video-${active}"]`,
      );
      return (
        tags[active].picture === clip &&
        tags[active].colour === clip &&
        video !== null &&
        !video.seeking &&
        video.readyState >= HTMLMediaElement.HAVE_CURRENT_DATA
      );
    };
    const probe: StageProbe = {
      show: async (clip, sourceUs) => {
        const at = toSequence(sequence, clip, sourceUs);
        if (at === null) throw new Error(`${sourceUs} µs is not in clip ${clip}`);
        handle().seek(at);
        await pause(100);
        const deadline = performance.now() + SETTLE_MS;
        while (!settledOn(clip)) {
          if (performance.now() > deadline) throw new Error(`clip ${clip} did not settle`);
          await pause(20);
        }
        const { active } = handle().stages();
        const stage = document.querySelector(`[data-testid="sequence-stage-${active}"]`);
        if (stage === null) throw new Error("no stage on screen");
        const box = stage.getBoundingClientRect();
        return { left: box.left, top: box.top, width: box.width, height: box.height };
      },
      draw: async (url, width, height, tableOf) => {
        const response = await fetch(url);
        if (!response.ok) throw new Error(`${url}: HTTP ${response.status}`);
        const rgb = new Uint8Array(await response.arrayBuffer());
        let table: { url: string; size: number } | null = null;
        if (tableOf !== null) {
          const frame = dump.preview.clips[tableOf]?.frame ?? null;
          // A clip without colour has the identity table.
          table =
            frame?.colourTableUrl === null || frame?.colourTableUrl === undefined
              ? null
              : { url: frame.colourTableUrl, size: frame.colourTableSize };
          if (table === null) {
            const identity = new Float32Array([
              0, 0, 0, 1, 0, 0, 0, 1, 0, 1, 1, 0, 0, 0, 1, 1, 0, 1, 0, 1, 1, 1, 1, 1,
            ]);
            table = {
              url: URL.createObjectURL(new Blob([identity])),
              size: 2,
            };
          }
        }
        await handle().drawSource(rgb, width, height, table);
        // Two animation frames: the canvas is on screen when the test reads it.
        await new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve)));
      },
    };
    Object.assign(window, { __stageProbe: probe });
  }, [sequence, dump]);

  return (
    <div style={{ width: size.width }} className="flex flex-col">
      {/* The area of the stages at the size of the export, square corners,
          on the black of the bars of the export. */}
      <style>{`body { background: #000; margin: 0; }
        [role="group"] > div:first-child { flex: none; height: ${size.height}px; border-radius: 0; }`}</style>
      <SequencePlayer
        ref={player}
        sequence={sequence}
        assets={dump.assets}
        preview={dump.preview}
      />
    </div>
  );
}
