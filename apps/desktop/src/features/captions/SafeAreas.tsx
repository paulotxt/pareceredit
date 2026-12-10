import { useTranslation } from "react-i18next";

export const SAFE_AREA_PLATFORMS = ["tiktok", "reels", "shorts"] as const;
export type SafeAreaPlatform = (typeof SAFE_AREA_PLATFORMS)[number];

/**
 * Margins covered by each app's own buttons and text on a 9:16 video, as
 * fractions of the frame: top, right, bottom, left. Approximate values
 * from the platforms' creator guidance (docs/adr/0014); a guide for the
 * eye, not a rule the engine applies.
 */
export const SAFE_AREAS: Record<SafeAreaPlatform, [number, number, number, number]> = {
  tiktok: [160 / 1920, 140 / 1080, 440 / 1920, 60 / 1080],
  reels: [250 / 1920, 120 / 1080, 420 / 1920, 60 / 1080],
  shorts: [200 / 1920, 190 / 1080, 380 / 1920, 60 / 1080],
};

const percent = (value: number): string => `${(value * 100).toFixed(3)}%`;

/** The parts of the frame each platform covers, shaded over the player. */
export function SafeAreas({ platform }: { platform: SafeAreaPlatform }) {
  const { t } = useTranslation();
  const [top, right, bottom, left] = SAFE_AREAS[platform];
  const shade = "absolute bg-black/45";
  return (
    <div
      role="img"
      aria-label={t("captions.safeArea.label", { platform: t(`captions.safeArea.${platform}`) })}
      className="pointer-events-none absolute inset-0"
    >
      <div className={shade} style={{ left: 0, right: 0, top: 0, height: percent(top) }} />
      <div className={shade} style={{ left: 0, right: 0, bottom: 0, height: percent(bottom) }} />
      <div
        className={shade}
        style={{ left: 0, width: percent(left), top: percent(top), bottom: percent(bottom) }}
      />
      <div
        className={shade}
        style={{ right: 0, width: percent(right), top: percent(top), bottom: percent(bottom) }}
      />
      <div
        className="absolute border border-dashed border-accent"
        style={{
          left: percent(left),
          right: percent(right),
          top: percent(top),
          bottom: percent(bottom),
        }}
      />
    </div>
  );
}
