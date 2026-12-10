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
  | { type: "scene"; json: string | null; width: number; height: number }
  | { type: "frame"; atUs: number | null }
  /** One picture of `json` at `atUs`, answered as a bitmap. */
  | { type: "snapshot"; id: string; json: string; width: number; height: number; atUs: number };

export type EngineReply =
  | { type: "ready" }
  | { type: "error"; message: string }
  /** A frame was handled: `changed` says whether the canvas was redrawn. */
  | { type: "frame"; atUs: number | null; changed: boolean; visible: boolean }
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
const queue: EngineRequest[] = [];
let ready = false;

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
  if (request.type !== "frame") return;
  if (!hasScene || request.atUs === null) {
    const changed = visible;
    if (visible) context.clearRect(0, 0, size.width, size.height);
    visible = false;
    scope.postMessage({ type: "frame", atUs: request.atUs, changed, visible });
    return;
  }
  const answer = engine.ae_render_at(BigInt(request.atUs));
  const changed = answer !== 2;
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
  scope.postMessage({ type: "frame", atUs: request.atUs, changed, visible });
}

scope.onmessage = (event) => {
  const request = event.data;
  if (request.type === "init") {
    start(request)
      .then(() => {
        ready = true;
        scope.postMessage({ type: "ready" });
        for (const waiting of queue.splice(0)) handle(waiting);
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
  try {
    handle(request);
  } catch (error) {
    scope.postMessage({ type: "error", message: String(error) });
  }
};
