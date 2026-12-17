/**
 * Where the player is, in seconds of the original media. Written by the
 * player on every presented frame and read by the timeline in its own
 * animation frame: neither goes through React.
 */
export const playhead = { seconds: 0 };

/**
 * Where the playhead of the sequence of several videos is, in microseconds
 * of the sequence. Written by the sequence timeline and, until the player
 * of the sequence exists, followed from the player of the selected video.
 */
export const sequencePlayhead = { us: 0 };
