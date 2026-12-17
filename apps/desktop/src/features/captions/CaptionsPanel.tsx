import { Captions, CaptionsOff } from "lucide-react";
import { useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { useTranslation } from "react-i18next";

import { Button } from "@/components/ui/button";
import {
  disableCaptions,
  fetchCaptionTemplates,
  reportError,
  setCaptionTemplate,
  transcribeAsset,
} from "@/lib/backend";
import { cn } from "@/lib/cn";
import type { AssetView } from "@/lib/types";
import { activeTaskOf, useAppStore, useSequenceOnScreen } from "@/store/app";
import { useUiStore } from "@/store/ui";

import { BlockList } from "./BlockList";
import { FontsSection } from "./FontsSection";
import { SAFE_AREA_PLATFORMS, type SafeAreaPlatform } from "./SafeAreas";
import { AnimationEditor, StyleEditor } from "./StyleEditor";
import { TemplateGallery } from "./TemplateGallery";
import { BUILTIN_FAMILIES, parseTemplate, type Template } from "./template";

/** State of the module, as the [LEGENDAS] button shows it. */
type Phase = "noAudio" | "notTranscribed" | "transcribing" | "ready" | "applied";

/** A style change reaches the project when the slider stops for this long. */
const SETTLE_MS = 350;

/**
 * The templates that ship with the app, read once: `null` while they are
 * read, and `failed` when they could not be (the error is reported).
 */
export function useCaptionTemplatesState(): { templates: string[] | null; failed: boolean } {
  const [state, setState] = useState<{ templates: string[] | null; failed: boolean }>({
    templates: null,
    failed: false,
  });
  useEffect(() => {
    let cancelled = false;
    fetchCaptionTemplates()
      .then((list) => {
        if (!cancelled) setState({ templates: list, failed: false });
      })
      .catch((error: unknown) => {
        reportError(error);
        if (!cancelled) setState({ templates: null, failed: true });
      });
    return () => {
      cancelled = true;
    };
  }, []);
  return state;
}

/** The templates that ship with the app; `null` until they are read. */
export function useCaptionTemplates(): string[] | null {
  return useCaptionTemplatesState().templates;
}

function Section({ title, children }: { title: string; children: ReactNode }) {
  return (
    <section className="flex flex-col gap-2">
      <h3 className="text-xs font-semibold text-muted uppercase">{title}</h3>
      {children}
    </section>
  );
}

/** The subtitles module: its button with states, the templates, the style and the blocks. */
export function CaptionsPanel({
  asset,
  onSeek,
}: {
  asset: AssetView;
  onSeek: (seconds: number) => void;
}) {
  const { t } = useTranslation();
  const captions = useAppStore((state) =>
    state.captions?.assetId === asset.id ? state.captions : null,
  );
  const transcript = useAppStore((state) =>
    state.transcript?.assetId === asset.id ? state.transcript : null,
  );
  const transcribing = useAppStore((state) =>
    activeTaskOf(state.tasks, "transcription", asset.fileName),
  );
  const fonts = useAppStore((state) => state.fonts);
  const safeArea = useUiStore((state) => state.safeArea);
  const setSafeArea = useUiStore((state) => state.setSafeArea);
  // The safe areas are drawn over the player of one video only.
  const inSequence = useSequenceOnScreen();
  const templates = useCaptionTemplates();

  const storedJson = captions?.template ?? null;
  const stored = useMemo(
    () => (storedJson !== null ? parseTemplate(storedJson) : null),
    [storedJson],
  );
  // What the user is changing, until it reaches the project.
  const [draft, setDraft] = useState<Template | null>(null);
  const pending = useRef<Template | null>(null);
  const template = draft ?? stored;
  useEffect(() => {
    if (draft === null) return;
    pending.current = draft;
    const timer = setTimeout(() => {
      void setCaptionTemplate(asset.id, JSON.stringify(draft)).finally(() => {
        // A newer change waits for its own turn.
        if (pending.current === draft) setDraft(null);
      });
    }, SETTLE_MS);
    return () => clearTimeout(timer);
  }, [draft, asset.id]);

  const words = transcript?.words.length ?? 0;
  const phase: Phase =
    asset.audio.length === 0
      ? "noAudio"
      : transcribing !== null
        ? "transcribing"
        : stored !== null
          ? "applied"
          : words > 0
            ? "ready"
            : "notTranscribed";

  const families = useMemo(() => {
    const imported = fonts.flatMap((font) => font.faces.map((face) => face.family));
    return [...new Set([...BUILTIN_FAMILIES, ...imported])];
  }, [fonts]);

  const stateText = {
    noAudio: t("captions.state.noAudio"),
    notTranscribed: t("captions.state.notTranscribed"),
    transcribing: t("captions.state.transcribing", {
      percent: Math.round((transcribing?.progress ?? 0) * 100),
    }),
    ready: t("captions.state.ready"),
    applied: t("captions.state.applied", { count: captions?.blocks.length ?? 0 }),
  }[phase];

  const turnOn = (): void => {
    const first = templates?.[0];
    if (first !== undefined) void setCaptionTemplate(asset.id, first);
  };

  return (
    <section aria-labelledby="captions-title" className="flex flex-col gap-4">
      <div className="flex flex-col gap-2">
        <div className="flex items-baseline justify-between gap-2">
          <h2 id="captions-title" className="text-sm font-semibold">
            {t("captions.title")}
          </h2>
          <span
            role="status"
            className={cn(
              "text-xs",
              phase === "applied" && "text-success",
              phase === "ready" && "text-warning",
              phase !== "applied" && phase !== "ready" && "text-muted",
            )}
          >
            {stateText}
          </span>
        </div>
        {phase === "applied" ? (
          <Button variant="ghost" size="sm" onClick={() => void disableCaptions(asset.id)}>
            <CaptionsOff aria-hidden />
            {t("captions.button.off")}
          </Button>
        ) : (
          <Button
            variant="primary"
            size="sm"
            disabled={
              phase === "noAudio" ||
              phase === "transcribing" ||
              (phase === "ready" && templates === null)
            }
            aria-label={`${t("captions.button.label")}: ${
              phase === "notTranscribed" ? t("captions.button.transcribe") : t("captions.button.on")
            }`}
            onClick={() => {
              if (phase === "notTranscribed") void transcribeAsset(asset.id);
              else if (phase === "ready") turnOn();
            }}
          >
            <Captions aria-hidden />
            {phase === "notTranscribed" ? t("captions.button.transcribe") : t("captions.button.on")}
          </Button>
        )}
      </div>

      {templates !== null && captions !== null && (
        <Section title={t("captions.gallery.title")}>
          <TemplateGallery
            templates={templates}
            current={template?.id ?? null}
            width={captions.width}
            height={captions.height}
            onPick={(json) => void setCaptionTemplate(asset.id, json)}
          />
        </Section>
      )}

      {template !== null && (
        <>
          <Section title={t("captions.style.title")}>
            <StyleEditor
              style={template.style}
              families={families}
              onChange={(style) => setDraft({ ...template, style })}
            />
            <AnimationEditor
              animation={template.animation}
              onChange={(animation) => setDraft({ ...template, animation })}
            />
          </Section>
          <Section title={t("captions.safeArea.title")}>
            <select
              aria-label={t("captions.safeArea.title")}
              value={safeArea ?? "none"}
              disabled={inSequence}
              title={inSequence ? t("player.sequence.previewOnly") : undefined}
              onChange={(event) =>
                setSafeArea(
                  event.target.value === "none" ? null : (event.target.value as SafeAreaPlatform),
                )
              }
              className="h-7 rounded-sm border border-border bg-background px-1 text-xs"
            >
              <option value="none">{t("captions.safeArea.none")}</option>
              {SAFE_AREA_PLATFORMS.map((platform) => (
                <option key={platform} value={platform}>
                  {t(`captions.safeArea.${platform}`)}
                </option>
              ))}
            </select>
            {inSequence && <p className="text-xs text-muted">{t("player.sequence.previewOnly")}</p>}
          </Section>
          <Section title={t("captions.blocks.title")}>
            <BlockList
              assetId={asset.id}
              blocks={captions?.blocks ?? []}
              templateStyle={template.style}
              onSeek={onSeek}
            />
          </Section>
        </>
      )}

      <Section title={t("captions.fonts.title")}>
        <FontsSection />
      </Section>
    </section>
  );
}
