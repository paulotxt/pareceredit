/** Formatting helpers. Pure functions: no locale state, no side effects. */

const pad = (value: number, size = 2): string => String(Math.floor(value)).padStart(size, "0");

/** `1:02:03` or `2:03` for a duration in microseconds. */
export function formatDuration(micros: number): string {
  const total = Math.max(0, Math.round(micros / 1_000_000));
  const hours = Math.floor(total / 3600);
  const minutes = Math.floor((total % 3600) / 60);
  const seconds = total % 60;
  return hours > 0 ? `${hours}:${pad(minutes)}:${pad(seconds)}` : `${minutes}:${pad(seconds)}`;
}

/** `2:03.4` for a time in milliseconds: minutes, seconds and tenths, for lists of cuts. */
export function formatPrecise(millis: number): string {
  const tenths = Math.max(0, Math.round(millis / 100));
  const minutes = Math.floor(tenths / 600);
  return `${minutes}:${pad(Math.floor((tenths % 600) / 10))}.${tenths % 10}`;
}

/** `HH:MM:SS:FF` for a time in seconds at `fps` frames per second. */
export function formatTimecode(seconds: number, fps: number): string {
  const rate = Math.max(1, Math.round(fps));
  // Half a millisecond of tolerance: currentTime of a frame may sit just under it.
  const frames = Math.max(0, Math.floor(seconds * fps + 0.001 * fps * 0.5));
  const whole = Math.floor(frames / rate);
  return `${pad(whole / 3600)}:${pad((whole % 3600) / 60)}:${pad(whole % 60)}:${pad(frames % rate)}`;
}

/** Size with a binary unit, one decimal: `15,3 MB` in pt-BR. */
export function formatBytes(bytes: number, locale: string): string {
  const units = ["B", "KB", "MB", "GB", "TB"];
  let value = Math.max(0, bytes);
  let unit = 0;
  while (value >= 1024 && unit < units.length - 1) {
    value /= 1024;
    unit += 1;
  }
  const digits = unit === 0 ? 0 : 1;
  const number = value.toLocaleString(locale, {
    minimumFractionDigits: digits,
    maximumFractionDigits: digits,
  });
  return `${number} ${units[unit] ?? "B"}`;
}

/** Frames per second from `[numerator, denominator]`, with up to 3 decimals. */
export function framesPerSecond(rate: [number, number] | null): number | null {
  if (rate === null || rate[1] === 0) return null;
  return rate[0] / rate[1];
}

export function formatFps(rate: [number, number] | null, locale: string): string | null {
  const fps = framesPerSecond(rate);
  return fps === null ? null : fps.toLocaleString(locale, { maximumFractionDigits: 3 });
}

/** File name of a Windows or POSIX path. */
export function fileName(path: string): string {
  return path.split(/[\\/]/).pop() ?? path;
}

/** File name without its last extension. */
export function fileStem(path: string): string {
  const name = fileName(path);
  const dot = name.lastIndexOf(".");
  return dot > 0 ? name.slice(0, dot) : name;
}
