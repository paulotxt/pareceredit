// Runs the ae-subtitles WebAssembly module in V8 (the engine of WebView2):
// renders the demo block once into a file and times repeated renders.
//
// usage: node subtitle-wasm.mjs <module.wasm> <font.ttf> <width> <height> <frames> <out.rgba>
import { readFileSync, writeFileSync } from "node:fs";
import { performance } from "node:perf_hooks";

const [wasmPath, fontPath, widthArg, heightArg, framesArg, outPath] = process.argv.slice(2);
const width = Number(widthArg);
const height = Number(heightArg);
const frames = Number(framesArg);

const module = await WebAssembly.compile(readFileSync(wasmPath));
const imports = WebAssembly.Module.imports(module);
if (imports.length > 0) {
  // The module must be self-contained: it runs without any JavaScript glue.
  console.error(`unexpected imports: ${JSON.stringify(imports)}`);
  process.exit(1);
}
const { exports: wasm } = await WebAssembly.instantiate(module, {});

const font = readFileSync(fontPath);
const fontPointer = wasm.ae_alloc(font.length);
new Uint8Array(wasm.memory.buffer, fontPointer, font.length).set(font);
wasm.ae_init(fontPointer, font.length, width, height);

const WORDS = 8;
const REFERENCE_WORD = 3;
wasm.ae_render_demo(REFERENCE_WORD);
const size = width * height * 4;
// Memory may grow during a render, so the view is created after it.
writeFileSync(outPath, new Uint8Array(wasm.memory.buffer, wasm.ae_canvas_pixels(), size));

// Warm-up: lets V8 reach its optimising tier before measuring.
for (let frame = 0; frame < 30; frame += 1) wasm.ae_render_demo(frame % WORDS);
const times = [];
for (let frame = 0; frame < frames; frame += 1) {
  const started = performance.now();
  wasm.ae_render_demo(frame % WORDS);
  times.push(performance.now() - started);
}
times.sort((a, b) => a - b);
const mean = times.reduce((sum, time) => sum + time, 0) / times.length;
const p95 = times[Math.min(times.length - 1, Math.floor(times.length * 0.95))];
console.log(JSON.stringify({ mean_ms: mean, p95_ms: p95, max_ms: times[times.length - 1] }));