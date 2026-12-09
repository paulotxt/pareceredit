/**
 * Measures how the player went over a cut list, from the frames the video
 * element presented (docs/adr/0004-previa-com-pulos.md).
 */

/** A kept piece of the source, in seconds of source time. */
export interface Piece {
  start: number;
  end: number;
}

/** A frame the video element presented. */
export interface ShownFrame {
  /** Time of the frame in the media, in seconds. */
  mediaTime: number;
  /** When the frame was due on screen, in milliseconds. */
  displayTime: number;
}

/** What happened at one jump between two kept pieces. */
export interface MeasuredJump {
  /**
   * How late (positive) or early (negative) playback resumed, in frames:
   * from the last frame of a piece to the second frame shown after it,
   * minus the two frames that takes when nothing is cut.
   */
  delayFrames: number;
  /** Time in the media of that second frame, in seconds. */
  resumedTime: number;
}

/** The stretches between the pieces: what the player has to jump over. */
export function cutsBetween(pieces: readonly Piece[]): Piece[] {
  return pieces.slice(1).map((piece, index) => ({
    start: pieces[index]?.end ?? piece.start,
    end: piece.start,
  }));
}

/**
 * One measurement per jump, in the order of `pieces`. `shown` holds every
 * frame presented while the pieces played, in order. A frame of a cut that
 * got to the screen, or a kept frame that was skipped, shows up as a wrong
 * `resumedTime`. Jumps the playback never reached are left out.
 */
export function measureJumps(
  pieces: readonly Piece[],
  shown: readonly ShownFrame[],
  frameRate: number,
): MeasuredJump[] {
  const index = (frame: ShownFrame): number => Math.round(frame.mediaTime * frameRate);
  const jumps: MeasuredJump[] = [];
  let from = 0;
  for (const piece of pieces.slice(0, -1)) {
    const lastOfPiece = Math.round(piece.end * frameRate) - 1;
    // The last frame presented that still belongs to this piece.
    let last = -1;
    for (let at = from; at < shown.length; at += 1) {
      const frame = shown[at];
      if (frame === undefined || index(frame) > lastOfPiece) break;
      last = at;
    }
    // No frame of the piece was shown: count from the frame before it.
    if (last < 0) last = from - 1;
    const before = shown[last];
    const resumed = shown[last + 2];
    if (before === undefined || resumed === undefined) break;
    jumps.push({
      delayFrames: ((resumed.displayTime - before.displayTime) / 1000) * frameRate - 2,
      resumedTime: resumed.mediaTime,
    });
    from = last + 1;
  }
  return jumps;
}
