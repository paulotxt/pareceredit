import { useEffect, useRef } from "react";
import { useTranslation } from "react-i18next";

import { commands, type PreviewProbeConfig, type ProbeJump } from "@/bindings";
import { CutPlayer } from "@/player/cutPlayer";

/**
 * Plays the probe cut list with the real player and reports every jump to
 * the Rust side, which stores the measurements and closes the app.
 */
export function PreviewProbe({ config }: { config: PreviewProbeConfig }) {
  const { t } = useTranslation();
  const first = useRef<HTMLVideoElement>(null);
  const second = useRef<HTMLVideoElement>(null);

  useEffect(() => {
    if (first.current === null || second.current === null) return;
    const jumps: ProbeJump[] = [];
    const player = new CutPlayer([first.current, second.current], config.mediaUrl, {
      frameRate: config.frameRate,
      // The probe runs unattended: it must not make sound.
      volume: 0,
      onJump: ({ delayFrames, resumedTime }) =>
        jumps.push({ delayFrames, resumedUs: Math.round(resumedTime * 1_000_000) }),
    });
    const segments = config.segments.map(({ startUs, endUs }) => ({
      start: startUs / 1_000_000,
      end: endUs / 1_000_000,
    }));
    void player.play(segments).then(() => commands.previewProbeReport(jumps));
    return () => player.stop();
  }, [config]);

  return (
    <div className="flex h-full flex-col items-center justify-center gap-4 p-8">
      <p className="text-sm text-muted">{t("probe.running")}</p>
      <div className="relative aspect-video w-full max-w-4xl overflow-hidden rounded-lg bg-black">
        <video ref={first} className="absolute inset-0 size-full" playsInline />
        <video ref={second} className="absolute inset-0 size-full opacity-0" playsInline />
      </div>
    </div>
  );
}
