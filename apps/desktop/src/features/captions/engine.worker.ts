// Runs the subtitle engine (WebAssembly) off the main thread. It draws the
// frames of the preview on a canvas handed over by the page
// (OffscreenCanvas), or answers single pictures (the template gallery).

/** The exports of crates/ae-subtitles/src/wasm.rs used here. */
interface EngineExports {
  memory: WebAssembly.Memory;
  ae_alloc: (len: number) => number;
  ae_new_engine: () => void;
  ae_add_font: (pointer: number, len: number) => void;
  ae_resize: (width: number, height: number) => void;
  ae_set_scene: (pointer: number, len: number) => number;
  ae_render_at: (atUs: bigint) => number;
  ae_canvas_pixels: () => number;
}

export type EngineRequest =
  | { type: "init"; canvas: OffscreenCanvas | null; wasmUrl: string; fontUrls: string[] }
  /**
   * The scene to draw from now on. `tag` names it: the reply that confirms
   * it, and every frame drawn with it, carry the same tag.
   */
  | { type: "scene"; json: string | null; width: number; height: number; tag: number }
  | { type: "frame"; atUs: number | null }
  /** One picture of `json` at `atUs`, answered as a bitmap. */
  | { type: "snapshot"; id: string; json: string; width: number; height: number; atUs: number }
  /** The pixels the canvas shows now (measurements of the probes). */
  | { type: "capture" };

export type EngineReply =
  | { type: "ready" }
  | { type: "error"; message: string }
  /** The scene `tag` is set: the frames asked for from now on use it. */
  | { type: "scene"; tag: number }
  /**
   * A frame was handled: `changed` says whether the canvas was redrawn and
   * `renderMs` how long that took; `tag` names the scene it was drawn with.
   */
  | {
      type: "frame";
      atUs: number | null;
      tag: number;
      changed: boolean;
      visible: boolean;
      renderMs: number;
    }
  /** RGBA of the part of the canvas that is not transparent, and the frame it shows. */
  | {
      type: "capture";
      atUs: number | null;
      x: number;
      y: number;
      width: number;
      height: number;
      pixels: ArrayBuffer;
    }
  | { type: "snapshot"; id: string; bitmap: ImageBitmap };

interface WorkerScope {
  onmessage: ((event: MessageEvent<EngineRequest>) => void) | null;
  postMessage: (message: EngineReply, transfer?: Transferable[]) => void;
}

const scope = self as unknown as WorkerScope;
let engine: EngineExports | null = null;
let context: OffscreenCanvasRenderingContext2D | null = null;
let size = { width: 0, height: 0 };
let hasScene = false;
let visible = false;
/** Output time of what the canvas shows. */
let shownAtUs: number | null = null;
/** The tag of the scene set last. */
let sceneTag = 0;
const queue: EngineRequest[] = [];
let ready = false;
/**
 * The frame asked for last and not drawn yet. Frames asked for while one is
 * drawn are not queued: only the newest is drawn, so a slow frame never
 * makes the layer fall behind the video.
 */
let pendingFrame: Extract<EngineRequest, { type: "frame" }> | null = null;

function give(bytes: Uint8Array): [number, number] {
  if (engine === null) throw new Error("engine not started");
  const pointer = engine.ae_alloc(bytes.length);
  new Uint8Array(engine.memory.buffer, pointer, bytes.length).set(bytes);
  return [pointer, bytes.length];
}

/** Compiles the module; from its bytes when the server does not say `application/wasm`. */
async function compile(url: string): Promise<WebAssembly.Module> {
  const response = await fetch(url);
  if (!response.ok) throw new Error(`subtitle engine ${url}: ${response.status}`);
  if (response.headers.get("content-type")?.startsWith("application/wasm") === true) {
    return WebAssembly.compileStreaming(response);
  }
  return WebAssembly.compile(await response.arrayBuffer());
}

async function start(request: Extract<EngineRequest, { type: "init" }>): Promise<void> {
  const [module, ...fonts] = await Promise.all([
    compile(request.wasmUrl),
    ...request.fontUrls.map(async (url) => {
      const response = await fetch(url);
      if (!response.ok) throw new Error(`font ${url}: ${response.status}`);
      return new Uint8Array(await response.arrayBuffer());
    }),
  ]);
  const instance = await WebAssembly.instantiate(module as WebAssembly.Module, {});
  engine = instance.exports as unknown as EngineExports;
  engine.ae_new_engine();
  for (const font of fonts as Uint8Array[]) engine.ae_add_font(...give(font));
  if (request.canvas !== null) {
    context = request.canvas.getContext("2d");
    if (context === null) throw new Error("no 2d context on the subtitle canvas");
  }
}

/** Draws one picture apart from the preview, which then draws its next frame anew. */
function snapshot(request: Extract<EngineRequest, { type: "snapshot" }>): void {
  if (engine === null) return;
  engine.ae_resize(request.width, request.height);
  const status = engine.ae_set_scene(...give(new TextEncoder().encode(request.json)));
  if (status !== 0) throw new Error(`the subtitle scene was refused (${status})`);
  const picture = new OffscreenCanvas(request.width, request.height);
  const paint = picture.getContext("2d");
  if (paint === null) throw new Error("no 2d context for the snapshot");
  if (engine.ae_render_at(BigInt(request.atUs)) === 1) {
    const pixels = new Uint8ClampedArray(
      engine.memory.buffer,
      engine.ae_canvas_pixels(),
      request.width * request.height * 4,
    );
    paint.putImageData(new ImageData(pixels, request.width, request.height), 0, 0);
  }
  const bitmap = picture.transferToImageBitmap();
  scope.postMessage({ type: "snapshot", id: request.id, bitmap }, [bitmap]);
  hasScene = false;
}

function handle(request: EngineRequest): void {
  if (request.type === "snapshot") {
    snapshot(request);
    return;
  }
  if (engine === null || context === null) return;
  if (request.type === "scene") {
    sceneTag = request.tag;
    shownAtUs = null;
    size = { width: request.width, height: request.height };
    context.canvas.width = request.width;
    context.canvas.height = request.height;
    engine.ae_resize(request.width, request.height);
    hasScene = false;
    visible = false;
    if (request.json !== null) {
      const status = engine.ae_set_scene(...give(new TextEncoder().encode(request.json)));
      if (status !== 0) throw new Error(`the subtitle scene was refused (${status})`);
      hasScene = true;
    }
    return;
  }
  if (request.type === "capture") {
    capture();
    return;
  }
  if (request.type !== "frame") return;
  const started = performance.now();
  let changed: boolean;
  if (!hasScene || request.atUs === null) {
    changed = visible;
    if (visible) context.clearRect(0, 0, size.width, size.height);
    visible = false;
  } else {
    const answer = engine.ae_render_at(BigInt(request.atUs));
    changed = answer !== 2;
    if (answer === 1) {
      // The view is made after the render: memory may have grown during it.
      const pixels = new Uint8ClampedArray(
        engine.memory.buffer,
        engine.ae_canvas_pixels(),
        size.width * size.height * 4,
      );
      context.putImageData(new ImageData(pixels, size.width, size.height), 0, 0);
      visible = true;
    } else if (answer === 0) {
      context.clearRect(0, 0, size.width, size.height);
      visible = false;
    }
  }
  shownAtUs = request.atUs;
  scope.postMessage({
    type: "frame",
    atUs: request.atUs,
    tag: sceneTag,
    changed,
    visible,
    renderMs: performance.now() - started,
  });
}

/** Sends the pixels the canvas shows, cropped to what is not transparent. */
function capture(): void {
  if (context === null) return;
  const all = context.getImageData(0, 0, size.width, size.height).data;
  let [left, top, right, bottom] = [size.width, size.height, -1, -1];
  for (let y = 0; y < size.height; y += 1) {
    for (let x = 0; x < size.width; x += 1) {
      if ((all[(y * size.width + x) * 4 + 3] ?? 0) === 0) continue;
      left = Math.min(left, x);
      right = Math.max(right, x);
      top = Math.min(top, y);
      bottom = Math.max(bottom, y);
    }
  }
  const width = Math.max(0, right - left + 1);
  const height = Math.max(0, bottom - top + 1);
  const pixels = new Uint8ClampedArray(width * height * 4);
  for (let row = 0; row < height; row += 1) {
    const from = ((top + row) * size.width + left) * 4;
    pixels.set(all.subarray(from, from + width * 4), row * width * 4);
  }
  scope.postMessage(
    { type: "capture", atUs: shownAtUs, x: left, y: top, width, height, pixels: pixels.buffer },
    [pixels.buffer],
  );
}

function run(request: EngineRequest): void {
  try {
    handle(request);
  } catch (error) {
    scope.postMessage({ type: "error", message: String(error) });
  }
  // A refused scene is confirmed too: the error says what went wrong, and
  // nothing waiting on the scene hangs.
  if (request.type === "scene") scope.postMessage({ type: "scene", tag: request.tag });
}

function drawPending(): void {
  const frame = pendingFrame;
  pendingFrame = null;
  if (frame !== null) run(frame);
}

scope.onmessage = (event) => {
  const request = event.data;
  if (request.type === "init") {
    start(request)
      .then(() => {
        ready = true;
        scope.postMessage({ type: "ready" });
        for (const waiting of queue.splice(0)) run(waiting);
      })
      .catch((error: unknown) => {
        scope.postMessage({ type: "error", message: String(error) });
      });
    return;
  }
  if (!ready) {
    // Only the last frame asked for matters.
    if (request.type === "frame") {
      const last = queue.findIndex((waiting) => waiting.type === "frame");
      if (last >= 0) queue.splice(last, 1);
    }
    queue.push(request);
    return;
  }
  if (request.type === "frame") {
    // Drawn after the messages already waiting, so a newer frame replaces it.
    if (pendingFrame === null) setTimeout(drawPending, 0);
    pendingFrame = request;
    return;
  }
  // A capture shows the newest frame; a new scene makes older frames moot.
  if (request.type === "capture") drawPending();
  else if (request.type === "scene") pendingFrame = null;
  run(request);
};
