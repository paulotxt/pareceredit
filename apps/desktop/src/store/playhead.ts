/**
 * Where the player is, in seconds of the original media. Written by the
 * player on every presented frame and read by the timeline in its own
 * animation frame: neither goes through React.
 */
export const playhead = { seconds: 0 };
