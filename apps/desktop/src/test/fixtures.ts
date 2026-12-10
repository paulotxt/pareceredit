import type { AssetView, ProjectView, TaskView } from "@/lib/types";

/** A plain 720p asset whose proxy is not ready; `overrides` change what a test cares about. */
export function makeAsset(overrides: Partial<AssetView> = {}): AssetView {
  return {
    id: 1,
    fileName: "entrevista.mp4",
    originalPath: "C:\\vídeos\\ação e vídeos\\entrevista.mp4",
    missing: false,
    sizeKib: 2048,
    durationMs: 15_000,
    container: "mp4",
    videoCodec: "h264",
    width: 1280,
    height: 720,
    frameRate: [30, 1],
    audio: [{ codec: "aac", sampleRate: 48_000, channels: 2, language: null }],
    voiceTrack: 0,
    voiceChoice: "detected",
    vfr: false,
    hdr: null,
    rotation: 0,
    mixedSampleRates: false,
    inOnedrive: false,
    proxyUrl: null,
    proxyFrameRate: null,
    sprite: null,
    analysed: false,
    ...overrides,
  };
}

export function makeTask(overrides: Partial<TaskView> = {}): TaskView {
  return {
    id: 1,
    kind: "proxy",
    subject: "entrevista.mp4",
    status: "running",
    error: null,
    progress: 0.4,
    stage: "encoding",
    elapsedMs: 5000,
    etaMs: 65_000,
    ...overrides,
  };
}

export function makeProject(assets: AssetView[] = []): ProjectView {
  return { id: "p1", name: "Meu projeto", path: "C:\\projetos\\meu.autoedit", assets };
}
