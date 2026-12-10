import { Check, RotateCcw, Scissors, X } from "lucide-react";
import { useState, type KeyboardEvent } from "react";
import { useTranslation } from "react-i18next";

import { Button } from "@/components/ui/button";
import { acceptAllCuts, prepareAsset, setOperationState, suggestCuts } from "@/lib/backend";
import { cn } from "@/lib/cn";
import { formatDuration, formatPrecise } from "@/lib/format";
import type {
  AssetView,
  CustomCutsView,
  CutsRequest,
  IntensityView,
  OperationStateView,
  OperationView,
} from "@/lib/types";
import { activeTaskOf, lastTaskOf, useAppStore } from "@/store/app";

type Mode = IntensityView | "custom";
const MODES: Mode[] = ["soft", "balanced", "dynamic", "custom"];

/** The custom mode starts from the balanced preset. */
const CUSTOM_START: CustomCutsView = {
  minSilenceMs: 600,
  keptPauseMs: 250,
  marginBeforeMs: 90,
  marginAfterMs: 140,
  breaths: "attenuate",
  breathGainCdb: -1200,
};

const clock = (ms: number): string => formatDuration(ms * 1000);

/** Rows of the review list shown at first and added by "show more". */
const PAGE = 100;

/** State of the module, as the [CORTES] button shows it. */
type Phase =
  | "noAudio"
  | "missing"
  | "notAnalysed"
  | "failed"
  | "analysing"
  | "ready"
  | "suggestions"
  | "applied";

function NumberField({
  label,
  value,
  onChange,
}: {
  label: string;
  value: number;
  onChange: (value: number) => void;
}) {
  return (
    <label className="flex items-center justify-between gap-2 text-xs">
      <span className="text-muted">{label}</span>
      <input
        type="number"
        min={0}
        max={10_000}
        step={10}
        value={value}
        onChange={(event) => onChange(Math.max(0, Math.round(Number(event.target.value)) || 0))}
        className="h-7 w-20 rounded-sm border border-border bg-background px-2 text-right font-mono text-xs"
      />
    </label>
  );
}

function CustomFields({
  params,
  onChange,
}: {
  params: CustomCutsView;
  onChange: (params: CustomCutsView) => void;
}) {
  const { t } = useTranslation();
  const set = (patch: Partial<CustomCutsView>): void => onChange({ ...params, ...patch });
  return (
    <div className="flex flex-col gap-2 rounded-md border border-border p-2">
      <NumberField
        label={t("cuts.custom.minSilence")}
        value={params.minSilenceMs}
        onChange={(minSilenceMs) => set({ minSilenceMs })}
      />
      <NumberField
        label={t("cuts.custom.keptPause")}
        value={params.keptPauseMs}
        onChange={(keptPauseMs) => set({ keptPauseMs })}
      />
      <NumberField
        label={t("cuts.custom.marginBefore")}
        value={params.marginBeforeMs}
        onChange={(marginBeforeMs) => set({ marginBeforeMs })}
      />
      <NumberField
        label={t("cuts.custom.marginAfter")}
        value={params.marginAfterMs}
        onChange={(marginAfterMs) => set({ marginAfterMs })}
      />
      <label className="flex items-center justify-between gap-2 text-xs">
        <span className="text-muted">{t("cuts.custom.breaths")}</span>
        <select
          value={params.breaths}
          onChange={(event) => set({ breaths: event.target.value as CustomCutsView["breaths"] })}
          className="h-7 rounded-sm border border-border bg-background px-1 text-xs"
        >
          <option value="keep">{t("cuts.custom.breathKeep")}</option>
          <option value="attenuate">{t("cuts.custom.breathAttenuate")}</option>
          <option value="cut">{t("cuts.custom.breathCut")}</option>
        </select>
      </label>
      {params.breaths === "attenuate" && (
        <NumberField
          label={t("cuts.custom.breathGain")}
          value={Math.round(-params.breathGainCdb / 100)}
          onChange={(decibels) => set({ breathGainCdb: -Math.min(60, decibels) * 100 })}
        />
      )}
    </div>
  );
}

function OperationRow({
  assetId,
  operation,
  onSeek,
}: {
  assetId: number;
  operation: OperationView;
  onSeek: (seconds: number) => void;
}) {
  const { t, i18n } = useTranslation();
  const decide = (state: OperationStateView): void => {
    // Deciding again what is already decided puts it back to undecided.
    void setOperationState(assetId, operation.id, operation.state === state ? "suggested" : state);
  };
  const onKeyDown = (event: KeyboardEvent<HTMLLIElement>): void => {
    if (event.ctrlKey || event.altKey || event.metaKey) return;
    const key = event.key.toLowerCase();
    if (key === "a") decide("accepted");
    else if (key === "r") decide("rejected");
    else if (key === "arrowdown" || key === "arrowup") {
      const sibling =
        key === "arrowdown"
          ? event.currentTarget.nextElementSibling
          : event.currentTarget.previousElementSibling;
      if (sibling instanceof HTMLElement) sibling.focus();
    } else if (key === "enter") onSeek(operation.startMs / 1000);
    else return;
    event.preventDefault();
    // The player has shortcuts on some of the same keys.
    event.stopPropagation();
  };
  const seconds = ((operation.endMs - operation.startMs) / 1000).toLocaleString(i18n.language, {
    maximumFractionDigits: 2,
  });
  const details = [
    t("cuts.item.length", { seconds }),
    operation.gainCdb !== null &&
      t("cuts.item.gain_value", { db: Math.round(operation.gainCdb / 100) }),
    operation.manual && t("cuts.item.manual"),
    operation.confidence !== null && t("cuts.item.confidence", { percent: operation.confidence }),
  ].filter((part): part is string => typeof part === "string");

  return (
    <li
      tabIndex={0}
      onKeyDown={onKeyDown}
      className={cn(
        "flex items-center gap-2 rounded-md border border-border p-2",
        operation.state === "rejected" && "opacity-60",
      )}
    >
      <button
        type="button"
        className="flex min-w-0 flex-1 flex-col text-left"
        title={t("cuts.item.goTo", { time: formatPrecise(operation.startMs) })}
        onClick={() => onSeek(operation.startMs / 1000)}
      >
        <span className="text-sm">{t(`cuts.item.${operation.kind}`)}</span>
        <span className="font-mono text-xs text-muted">
          {t("cuts.item.range", {
            start: formatPrecise(operation.startMs),
            end: formatPrecise(operation.endMs),
          })}
        </span>
        <span className="text-xs text-muted">{details.join(" · ")}</span>
      </button>
      <span
        className={cn(
          "shrink-0 text-xs",
          operation.state === "accepted" && "text-success",
          operation.state === "rejected" && "text-danger",
          operation.state === "suggested" && "text-warning",
        )}
      >
        {t(`cuts.status.${operation.state}`)}
      </span>
      <Button
        variant="ghost"
        size="icon"
        className="size-7 shrink-0"
        aria-label={t("cuts.item.accept")}
        aria-pressed={operation.state === "accepted"}
        title={t("cuts.item.accept")}
        onClick={() => decide("accepted")}
      >
        <Check aria-hidden />
      </Button>
      <Button
        variant="ghost"
        size="icon"
        className="size-7 shrink-0"
        aria-label={t("cuts.item.reject")}
        aria-pressed={operation.state === "rejected"}
        title={t("cuts.item.reject")}
        onClick={() => decide("rejected")}
      >
        <X aria-hidden />
      </Button>
    </li>
  );
}

/** The cuts module: its button with states, the intensity and the review list. */
export function CutsPanel({
  asset,
  onSeek,
}: {
  asset: AssetView;
  onSeek: (seconds: number) => void;
}) {
  const { t } = useTranslation();
  const edits = useAppStore((state) => (state.edits?.assetId === asset.id ? state.edits : null));
  const analysis = useAppStore((state) => activeTaskOf(state.tasks, "analysis", asset.fileName));
  const lastAnalysis = useAppStore((state) => lastTaskOf(state.tasks, "analysis", asset.fileName));
  const [mode, setMode] = useState<Mode>("balanced");
  const [custom, setCustom] = useState<CustomCutsView>(CUSTOM_START);
  const [busy, setBusy] = useState(false);
  // A long video has thousands of cuts: the list grows on demand.
  const [shown, setShown] = useState(PAGE);

  const operations = edits?.operations ?? [];
  const undecided = operations.filter((operation) => operation.state === "suggested").length;
  const accepted = operations.some((operation) => operation.state === "accepted");
  const phase: Phase =
    asset.audio.length === 0
      ? "noAudio"
      : !asset.analysed
        ? analysis !== null
          ? "analysing"
          : // Without the original there is nothing to analyse.
            asset.missing
            ? "missing"
            : // No task is at it: it failed, was cancelled or never ran.
              lastAnalysis?.status === "failed"
              ? "failed"
              : "notAnalysed"
        : undecided > 0
          ? "suggestions"
          : accepted
            ? "applied"
            : "ready";

  const run = async (): Promise<void> => {
    const request: CutsRequest =
      mode === "custom" ? { mode: "custom", params: custom } : { mode: "preset", intensity: mode };
    setBusy(true);
    try {
      await suggestCuts(asset.id, request);
    } finally {
      setBusy(false);
    }
  };

  const buttonText = {
    noAudio: t("cuts.button.noAudio"),
    missing: t("media.missing"),
    notAnalysed: t("cuts.button.analyse"),
    failed: t("cuts.button.retry"),
    analysing: t("cuts.button.analysing", {
      percent: Math.round((analysis?.progress ?? 0) * 100),
    }),
    ready: t("cuts.button.suggest"),
    suggestions: t("cuts.button.again"),
    applied: t("cuts.button.again"),
  }[phase];
  const stateText = {
    noAudio: t("cuts.button.noAudio"),
    missing: t("cuts.state.notAnalysed"),
    notAnalysed: t("cuts.state.notAnalysed"),
    failed: t("cuts.state.failed"),
    analysing: t("cuts.state.analysing"),
    ready: t("cuts.state.ready"),
    suggestions: t("cuts.state.suggestions", { count: undecided }),
    applied: t("cuts.state.applied"),
  }[phase];
  const canRun = phase === "ready" || phase === "suggestions" || phase === "applied";
  // Nothing is analysing the sound and nothing will: the button does it.
  const canAnalyse = phase === "notAnalysed" || phase === "failed";

  return (
    <section aria-labelledby="cuts-title" className="flex flex-col gap-3">
      <div className="flex items-baseline justify-between gap-2">
        <h2 id="cuts-title" className="text-sm font-semibold">
          {t("cuts.title")}
        </h2>
        <span
          role="status"
          className={cn(
            "text-xs",
            phase === "applied" && "text-success",
            phase === "suggestions" && "text-warning",
            phase === "failed" && "text-danger",
            phase !== "applied" && phase !== "suggestions" && phase !== "failed" && "text-muted",
          )}
        >
          {stateText}
        </span>
      </div>

      <fieldset className="flex flex-col gap-2" disabled={!canRun || busy}>
        <legend className="mb-1 text-xs text-muted">{t("cuts.intensity.label")}</legend>
        <div className="grid grid-cols-2 gap-1">
          {MODES.map((option) => (
            <label
              key={option}
              title={t(`cuts.intensity.${option}Hint`)}
              className={cn(
                "flex cursor-pointer items-center justify-center rounded-md border px-2 py-1.5 text-xs transition-colors duration-150",
                mode === option
                  ? "border-accent text-foreground"
                  : "border-border text-muted hover:text-foreground",
              )}
            >
              <input
                type="radio"
                name="cut-intensity"
                value={option}
                checked={mode === option}
                onChange={() => setMode(option)}
                className="sr-only"
              />
              {t(`cuts.intensity.${option}`)}
            </label>
          ))}
        </div>
        <p className="text-xs text-muted">{t(`cuts.intensity.${mode}Hint`)}</p>
        {mode === "custom" && <CustomFields params={custom} onChange={setCustom} />}
      </fieldset>

      <div className="flex flex-col gap-2">
        <Button
          variant="primary"
          disabled={!(canRun || canAnalyse) || busy}
          aria-label={`${t("cuts.button.label")}: ${buttonText}`}
          onClick={() => void (canAnalyse ? prepareAsset(asset.id) : run())}
        >
          {phase === "applied" || phase === "suggestions" || phase === "failed" ? (
            <RotateCcw aria-hidden />
          ) : (
            <Scissors aria-hidden />
          )}
          {buttonText}
        </Button>
        {phase === "notAnalysed" && (
          <p className="text-xs text-muted">{t("cuts.notAnalysedHint")}</p>
        )}
        {phase === "failed" && (
          <p role="alert" className="select-text break-words text-xs text-muted">
            {t("cuts.failedHint")}
            {lastAnalysis !== null && lastAnalysis.error !== null && (
              <> {t("errors.detail", { detail: lastAnalysis.error })}</>
            )}
          </p>
        )}
        {undecided > 0 && (
          <Button disabled={busy} onClick={() => void acceptAllCuts(asset.id)}>
            <Check aria-hidden />
            {t("cuts.acceptAll")}
          </Button>
        )}
      </div>

      {edits !== null && edits.outputDurationMs < edits.sourceDurationMs && (
        <p className="text-xs text-muted">
          {t("cuts.summary", {
            source: clock(edits.sourceDurationMs),
            output: clock(edits.outputDurationMs),
            saved: clock(edits.sourceDurationMs - edits.outputDurationMs),
          })}
        </p>
      )}

      {operations.length === 0 ? (
        canRun && <p className="text-sm text-muted">{t("cuts.list.empty")}</p>
      ) : (
        <>
          <ul aria-label={t("cuts.list.label")} className="flex flex-col gap-1">
            {operations.slice(0, shown).map((operation) => (
              <OperationRow
                key={operation.id}
                assetId={asset.id}
                operation={operation}
                onSeek={onSeek}
              />
            ))}
          </ul>
          {operations.length > shown && (
            <Button variant="ghost" size="sm" onClick={() => setShown(shown + PAGE)}>
              {t("cuts.list.more", { count: operations.length - shown })}
            </Button>
          )}
          <p className="text-xs text-muted">{t("cuts.list.hint")}</p>
        </>
      )}
    </section>
  );
}
