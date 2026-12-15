/**
 * The S9-A3 measurement of the preview colour (ADR 0020, item 24): the
 * real renderer of the player, `ColourRenderer`, run on frames that the
 * Rust side exported and decoded. The page fetches the frames and the
 * tables itself and returns only the numbers.
 */
import { ColourRenderer, type Interpolation } from "@/features/frame/colourGl";

async function bytes(url: string): Promise<ArrayBuffer> {
  const response = await fetch(url);
  if (!response.ok) throw new Error(`${url}: HTTP ${response.status}`);
  return response.arrayBuffer();
}

/**
 * Mean absolute difference in % of 255, and the 99th percentile and the
 * largest of the per-pixel difference (the largest of its three channels).
 */
export function compare(
  a: Uint8Array,
  b: Uint8Array,
): { meanPct: number; p99: number; max: number; bias: [number, number, number] } {
  if (a.length !== b.length) throw new Error(`${a.length} bytes against ${b.length}`);
  let sum = 0;
  const signed = [0, 0, 0];
  const histogram = new Array<number>(256).fill(0);
  for (let index = 0; index < a.length; index += 3) {
    let largest = 0;
    for (let channel = 0; channel < 3; channel += 1) {
      const delta = (a[index + channel] ?? 0) - (b[index + channel] ?? 0);
      signed[channel] = (signed[channel] ?? 0) + delta;
      const difference = Math.abs(delta);
      sum += difference;
      largest = Math.max(largest, difference);
    }
    histogram[largest] = (histogram[largest] ?? 0) + 1;
  }
  const pixels = a.length / 3;
  let seen = 0;
  let p99 = 0;
  let max = 0;
  for (let value = 255; value >= 0; value -= 1) {
    if ((histogram[value] ?? 0) > 0) {
      max = value;
      break;
    }
  }
  for (let value = 0; value < 256; value += 1) {
    seen += histogram[value] ?? 0;
    if (seen >= pixels * 0.99) {
      p99 = value;
      break;
    }
  }
  const bias = signed.map((value) => value / pixels) as [number, number, number];
  return { meanPct: (sum / a.length / 255) * 100, p99, max, bias };
}

export function exposeColourProbe(): void {
  const canvas = document.createElement("canvas");
  const renderer = new ColourRenderer(canvas);
  Object.assign(window, {
    __colourProbe: {
      /** Loads the table at `url` (`size`³ points). */
      async table(url: string, size: number): Promise<void> {
        renderer.setTable(new Float32Array(await bytes(url)), size);
      },
      /**
       * The shader on the `rgb24` picture at `input`, against the one at
       * `expected`, both `width`×`height`.
       */
      async compare(
        input: string,
        expected: string,
        width: number,
        height: number,
        interpolation: Interpolation = "trilinear",
      ): Promise<{ meanPct: number; p99: number; max: number; bias: [number, number, number] }> {
        const [source, target] = await Promise.all([bytes(input), bytes(expected)]);
        renderer.setInterpolation(interpolation);
        renderer.drawRgb(new Uint8Array(source), width, height);
        const shown = renderer.readRgb();
        renderer.setInterpolation("trilinear");
        return compare(shown, new Uint8Array(target));
      },
      /**
       * Diagnostic: the frame the webview's `<video>` shows at `seconds` of
       * the file at `url`, against the `rgb24` frame FFmpeg decoded.
       */
      async video(
        url: string,
        seconds: number,
        expected: string,
        width: number,
        height: number,
      ): Promise<{ meanPct: number; p99: number; max: number; bias: [number, number, number] }> {
        const video = document.createElement("video");
        video.crossOrigin = "anonymous";
        video.muted = true;
        video.preload = "auto";
        // As a blob: a server without byte ranges would not let it seek.
        const blob = URL.createObjectURL(new Blob([await bytes(url)], { type: "video/mp4" }));
        video.src = blob;
        // In the page, so that it presents its frames.
        video.style.position = "fixed";
        video.style.left = "0";
        video.style.top = "0";
        video.style.width = "64px";
        document.body.append(video);
        await new Promise<void>((resolve, reject) => {
          video.addEventListener("loadeddata", () => resolve(), { once: true });
          video.addEventListener("error", () => reject(new Error(`${url}: cannot play`)), {
            once: true,
          });
        });
        // The frame is read once it is presented, not when the seek ends.
        const presented = new Promise<void>((resolve) => {
          video.requestVideoFrameCallback(() => resolve());
        });
        video.currentTime = seconds;
        await presented;
        const copy = document.createElement("canvas");
        copy.width = width;
        copy.height = height;
        const context = copy.getContext("2d");
        if (context === null) throw new Error("no 2D canvas");
        context.drawImage(video, 0, 0, width, height);
        video.remove();
        URL.revokeObjectURL(blob);
        const rgba = context.getImageData(0, 0, width, height).data;
        const rgb = new Uint8Array(width * height * 3);
        for (let index = 0; index < width * height; index += 1) {
          rgb[index * 3] = rgba[index * 4] ?? 0;
          rgb[index * 3 + 1] = rgba[index * 4 + 1] ?? 0;
          rgb[index * 3 + 2] = rgba[index * 4 + 2] ?? 0;
        }
        return compare(rgb, new Uint8Array(await bytes(expected)));
      },
    },
  });
}
