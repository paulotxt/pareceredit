import type { Page } from "@playwright/test";

/**
 * Simulates the Rust side with one asset of `seconds` whose proxy is a video
 * recorded here from a canvas, the cuts given (in milliseconds) accepted, and
 * the voice chain on with its treated voice ready: a tone made here as a WAV
 * file. Every command invoked is kept in `window.__calls`.
 */
export async function openWithTreatedVoice(
  page: Page,
  seconds: number,
  cuts: readonly (readonly [number, number])[] = [],
): Promise<void> {
  await page.addInitScript(
    ({ seconds, cuts }) => {
      const proxy = new Promise<string>((resolve) => {
        const canvas = document.createElement("canvas");
        canvas.width = 320;
        canvas.height = 180;
        const paint = canvas.getContext("2d");
        const recorder = new MediaRecorder(canvas.captureStream(30), {
          mimeType: "video/webm;codecs=vp8",
        });
        const chunks: Blob[] = [];
        recorder.ondataavailable = (event) => chunks.push(event.data);
        recorder.onstop = () =>
          resolve(URL.createObjectURL(new Blob(chunks, { type: "video/webm" })));
        let frame = 0;
        const draw = (): void => {
          if (paint !== null) {
            paint.fillStyle = `rgb(40 ${40 + (frame % 60)} 40)`;
            paint.fillRect(0, 0, 320, 180);
          }
          frame += 1;
          if (frame < seconds * 30) setTimeout(draw, 1000 / 30);
          else recorder.stop();
        };
        recorder.start();
        draw();
      });

      // The treated voice: a 220 Hz tone, 48 kHz mono, 16 bits.
      const rate = 48_000;
      const samples = rate * seconds;
      const wav = new DataView(new ArrayBuffer(44 + samples * 2));
      const text = (offset: number, value: string): void => {
        for (let index = 0; index < value.length; index += 1)
          wav.setUint8(offset + index, value.charCodeAt(index));
      };
      text(0, "RIFF");
      wav.setUint32(4, 36 + samples * 2, true);
      text(8, "WAVE");
      text(12, "fmt ");
      wav.setUint32(16, 16, true);
      wav.setUint16(20, 1, true);
      wav.setUint16(22, 1, true);
      wav.setUint32(24, rate, true);
      wav.setUint32(28, rate * 2, true);
      wav.setUint16(32, 2, true);
      wav.setUint16(34, 16, true);
      text(36, "data");
      wav.setUint32(40, samples * 2, true);
      for (let index = 0; index < samples; index += 1) {
        wav.setInt16(
          44 + index * 2,
          Math.round(8000 * Math.sin((2 * Math.PI * 220 * index) / rate)),
          true,
        );
      }
      const voiceUrl = URL.createObjectURL(new Blob([wav.buffer], { type: "audio/wav" }));
      const points = seconds * 10;

      const asset = (proxyUrl: string) => ({
        id: 1,
        fileName: "entrevista.mp4",
        originalPath: "C:\\vídeos\\entrevista.mp4",
        missing: false,
        sizeKib: 2048,
        durationMs: seconds * 1000,
        container: "mp4",
        videoCodec: "h264",
        width: 1920,
        height: 1080,
        frameRate: [30, 1],
        audio: [{ codec: "aac", sampleRate: 48_000, channels: 1, language: null }],
        voiceTrack: 0,
        vfr: false,
        hdr: null,
        rotation: 0,
        mixedSampleRates: false,
        inOnedrive: false,
        proxyUrl,
        proxyFrameRate: [30, 1],
        sprite: null,
        analysed: true,
      });
      let nextCallback = 1;
      const answers: Record<string, () => unknown> = {
        app_info: () => ({ name: "ParecerEdit", version: "0.0.0" }),
        probe_request: () => ({ kind: "none" }),
        subscribe: () => null,
        current_project: async () => ({
          id: "p1",
          name: "Áudio",
          path: "C:\\p\\audio.autoedit",
          assets: [asset(await proxy)],
        }),
        // No sequence of several videos.
        sequence_view: () => ({
          revision: 1,
          clips: [],
          durationUs: 0,
          videos: [],
          undo: null,
          redo: null,
        }),
        tasks_snapshot: () => [],
        transcript_view: () => ({ assetId: 1, model: null, words: [] }),
        captions_view: () => ({
          assetId: 1,
          revision: 1,
          template: null,
          blocks: [],
          scene: null,
          width: 1920,
          height: 1080,
          frameRate: [30, 1],
          keptFrames: [],
        }),
        audio_view: () => ({
          assetId: 1,
          hasAudio: true,
          chain: { preset: "podcast", denoiseDb: 20, targetLufs: null },
          targetLufs: -16,
          preview: {
            url: voiceUrl,
            gainDb: 6,
            beforeLufs: -22,
            afterLufs: -16,
            before: Array.from({ length: points }, () => -22),
            after: Array.from({ length: points }, () => -16),
            stepMs: 100,
          },
          // The camera's own sound: no external recorder.
          external: null,
        }),
        caption_fonts: () => [],
        recent_projects: () => [],
        "plugin:event|listen": () => 0,
        // No format, no zoom and no colour.
        frame_view: () => ({
          sourceWidth: 1920,
          sourceHeight: 1080,
          format: null,
          facesAvailable: false,
          effectiveAspect: null,
          outputWidth: 1920,
          outputHeight: 1080,
          formatUpscale: null,
          holds: [],
          zooms: [],
          windows: [],
          colour: null,
          colourTableUrl: null,
          colourTableSize: 65,
          missingLut: null,
        }),
        // No music and no overlays; the default ducking.
        tracks_view: () => ({
          assetId: 1,
          revision: 1,
          music: [],
          overlays: [],
          ducking: { enabled: true, depthDb: 15, attackMs: 250, releaseMs: 500 },
          regions: [],
          waitingForAnalysis: false,
          inOnedrive: false,
        }),
        // No sound effects.
        effects_view: () => ({
          assetId: 1,
          revision: 1,
          effects: [],
          marks: [],
          mode: "suggestions",
          intensity: "medium",
        }),
        edit_view: () => ({
          assetId: 1,
          revision: 1,
          operations: cuts.map(([startMs, endMs], index) => ({
            id: index + 1,
            kind: "cut",
            startMs,
            endMs,
            state: "accepted",
            manual: false,
            confidence: 90,
            gainCdb: null,
          })),
          sourceDurationMs: seconds * 1000,
          outputDurationMs:
            seconds * 1000 - cuts.reduce((sum, [startMs, endMs]) => sum + endMs - startMs, 0),
          undo: null,
          redo: null,
        }),
        waveform_window: () => ({ peaksPerKilosecond: 1000, startMs: 0, peaks: [] }),
      };
      // A range cut by hand answers with the edits, like the Rust side.
      const editView = answers.edit_view;
      if (editView !== undefined) answers.cut_range = editView;
      const calls: { command: string; args: unknown }[] = [];
      Object.assign(window, { __calls: calls });
      Object.assign(window, {
        __TAURI_INTERNALS__: {
          metadata: {
            currentWindow: { label: "main" },
            currentWebview: { label: "main", windowLabel: "main" },
          },
          transformCallback: () => nextCallback++,
          unregisterCallback: () => undefined,
          invoke: (command: string, args: unknown) => {
            calls.push({ command, args });
            const answer = answers[command];
            return answer === undefined
              ? Promise.reject(new Error(`command not simulated: ${command}`))
              : Promise.resolve(answer());
          },
        },
      });
    },
    { seconds, cuts },
  );
  await page.goto("/");
}
