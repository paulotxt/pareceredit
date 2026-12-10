// The files the subtitle engine needs in the webview: its WebAssembly module
// (built by scripts/build-wasm.mjs) and the fonts that ship with the app,
// the same files the export embeds (crates/ae-subtitles/src/builtin.rs).

export const ENGINE_WASM_URL = new URL("../../generated/ae_subtitles.wasm", import.meta.url).href;

export const BUILTIN_FONT_URLS: readonly string[] = [
  new URL("../../../../../assets/fonts/Poppins-Regular.ttf", import.meta.url).href,
  new URL("../../../../../assets/fonts/Poppins-SemiBold.ttf", import.meta.url).href,
  new URL("../../../../../assets/fonts/Poppins-Bold.ttf", import.meta.url).href,
  new URL("../../../../../assets/fonts/Poppins-ExtraBold.ttf", import.meta.url).href,
  new URL("../../../../../assets/fonts/Anton-Regular.ttf", import.meta.url).href,
  new URL("../../../../../assets/fonts/DMSerifDisplay-Regular.ttf", import.meta.url).href,
];
