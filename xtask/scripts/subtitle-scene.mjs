// Renders a subtitle scene with the ae-subtitles WebAssembly module in V8
// (the engine of WebView2), through the same exports the app preview uses.
//
// usage: node subtitle-scene.mjs <module.wasm> <scene.json> <width> <height>
//            <out-dir> <font.ttf>... -- <time_us>...
// Writes <out-dir>/<time_us>.rgba for each time and prints one JSON line with
// the mean render time in milliseconds.
import { readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { performance } from "node:perf_hooks";

const args = process.argv.slice(2);
const split = args.indexOf("--");
const [wasmPath, scenePath, widthArg, heightArg, outDir, ...fonts] = args.slice(0, split);
const times = args.slice(split + 1).map((value) => BigInt(value));
const width = Number(widthArg);
const height = Number(heightArg);

const module = await WebAssembly.compile(readFileSync(wasmPath));
if (WebAssembly.Module.imports(module).length > 0) {
  console.error("the module must not import anything");
  process.exit(1);
}
const { exports: wasm } = await WebAssembly.instantiate(module, {});

function give(bytes) {
  const pointer = wasm.ae_alloc(bytes.length);
  new Uint8Array(wasm.memory.buffer, pointer, bytes.length).set(bytes);
  return pointer;
}

wasm.ae_new_engine();
for (const path of fonts) {
  const font = readFileSync(path);
  wasm.ae_add_font(give(font), font.length);
}
wasm.ae_resize(width, height);
const scene = readFileSync(scenePath);
const status = wasm.ae_set_scene(give(scene), scene.length);
if (status !== 0) {
  console.error(`the scene was refused (${status})`);
  process.exit(1);
}

const size = width * height * 4;
let total = 0;
for (const time of times) {
  const started = performance.now();
  wasm.ae_render_at(time);
  total += performance.now() - started;
  // Memory may grow during a render, so the view is created after it.
  writeFileSync(join(outDir, `${time}.rgba`), new Uint8Array(wasm.memory.buffer, wasm.ae_canvas_pixels(), size));
}
console.log(JSON.stringify({ mean_ms: total / Math.max(1, times.length) }));
