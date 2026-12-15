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

/**
 * The picture through 4:2:0 and back, as the export takes it after the
 * colour: BT.709 limited range, chroma averaged over 2×2 pixels and spread
 * back bilinearly (centred samples), rounded to 8 bits on each side.
 * A diagnostic of ADR 0020, item 24: how far a preview that imitates the
 * export's chroma would come.
 */
export function chromaRoundTrip(rgb: Uint8Array, width: number, height: number): Uint8Array {
  const kr = 0.2126;
  const kb = 0.0722;
  const kg = 1 - kr - kb;
  const pixels = width * height;
  const luma = new Float64Array(pixels);
  const cb = new Float64Array(pixels);
  const cr = new Float64Array(pixels);
  for (let i = 0; i < pixels; i += 1) {
    const r = (rgb[i * 3] ?? 0) / 255;
    const g = (rgb[i * 3 + 1] ?? 0) / 255;
    const b = (rgb[i * 3 + 2] ?? 0) / 255;
    const y = kr * r + kg * g + kb * b;
    luma[i] = Math.round(16 + 219 * y);
    cb[i] = (b - y) / (2 * (1 - kb));
    cr[i] = (r - y) / (2 * (1 - kr));
  }
  const cw = Math.ceil(width / 2);
  const ch = Math.ceil(height / 2);
  const sub = (plane: Float64Array): Float64Array => {
    const out = new Float64Array(cw * ch);
    for (let y = 0; y < ch; y += 1) {
      for (let x = 0; x < cw; x += 1) {
        let sum = 0;
        let count = 0;
        for (let dy = 0; dy < 2; dy += 1) {
          for (let dx = 0; dx < 2; dx += 1) {
            const sx = Math.min(width - 1, x * 2 + dx);
            const sy = Math.min(height - 1, y * 2 + dy);
            sum += plane[sy * width + sx] ?? 0;
            count += 1;
          }
        }
        out[y * cw + x] = Math.round(128 + 224 * (sum / count));
      }
    }
    return out;
  };
  const cbSub = sub(cb);
  const crSub = sub(cr);
  const sample = (plane: Float64Array, x: number, y: number): number => {
    const fx = Math.min(cw - 1, Math.max(0, (x + 0.5) / 2 - 0.5));
    const fy = Math.min(ch - 1, Math.max(0, (y + 0.5) / 2 - 0.5));
    const x0 = Math.floor(fx);
    const y0 = Math.floor(fy);
    const x1 = Math.min(cw - 1, x0 + 1);
    const y1 = Math.min(ch - 1, y0 + 1);
    const ax = fx - x0;
    const ay = fy - y0;
    const at = (px: number, py: number): number => plane[py * cw + px] ?? 128;
    return (
      (at(x0, y0) * (1 - ax) + at(x1, y0) * ax) * (1 - ay) +
      (at(x0, y1) * (1 - ax) + at(x1, y1) * ax) * ay
    );
  };
  const out = new Uint8Array(pixels * 3);
  const clamp = (value: number): number => Math.min(255, Math.max(0, Math.round(value * 255)));
  for (let y = 0; y < height; y += 1) {
    for (let x = 0; x < width; x += 1) {
      const i = y * width + x;
      const yy = ((luma[i] ?? 16) - 16) / 219;
      const pb = (sample(cbSub, x, y) - 128) / 224;
      const pr = (sample(crSub, x, y) - 128) / 224;
      const r = yy + 2 * (1 - kr) * pr;
      const b = yy + 2 * (1 - kb) * pb;
      const g = (yy - kr * r - kb * b) / kg;
      out[i * 3] = clamp(r);
      out[i * 3 + 1] = clamp(g);
      out[i * 3 + 2] = clamp(b);
    }
  }
  return out;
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
      /** Diagnostic: as `compare`, with the shader's picture through 4:2:0 first. */
      async compareThrough420(
        input: string,
        expected: string,
        width: number,
        height: number,
      ): Promise<{ meanPct: number; p99: number; max: number; bias: [number, number, number] }> {
        const [source, target] = await Promise.all([bytes(input), bytes(expected)]);
        renderer.drawRgb(new Uint8Array(source), width, height);
        const shown = chromaRoundTrip(renderer.readRgb(), width, height);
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
