import { Check, FileAudio, Pin, Play, Plus, Sparkles, Trash2, X } from "lucide-react";
import { useEffect, useMemo, useRef, useState, type FormEvent } from "react";
import { useTranslation } from "react-i18next";

import i18n from "@/i18n";

import { Button } from "@/components/ui/button";
import {
  addEffect,
  deleteEffect,
  fetchSoundLibrary,
  importSound,
  pickSoundFile,
  replaceEffectSound,
  reportFailure,
  reportMediaError,
  setEffectEnabled,
  setEffectState,
  setEffectVolume,
  suggestEffects,
} from "@/lib/backend";
import { cn } from "@/lib/cn";
import { fileStem, formatPrecise } from "@/lib/format";
import type { AssetView, EffectView, SoundView } from "@/lib/types";
import { useAppStore } from "@/store/app";
import { playhead } from "@/store/playhead";

export const MODES = ["automatic", "suggestions", "manual"] as const;
export const INTENSITIES = ["low", "medium", "high"] as const;
export const CATEGORIES = [
  "whoosh",
  "impact",
  "pop",
  "click",
  "glitch",
  "riser",
  "bass_hit",
  "transition",
  "cinematic",
  "ambient",
] as const;

/** Volumes offered for one effect, in dB relative to the library. */
export const VOLUMES = [-40, -30, -24, -18, -14, -12, -9, -6, -3, 0, 3, 6] as const;

const FIELD = "h-7 w-full rounded-sm border border-border bg-background px-1 text-xs";

/** The name of a sound: the user's for an imported one, category and variant otherwise. */
export function soundLabel(id: string, library: readonly SoundView[]): string {
  const sound = library.find((item) => item.id === id);
  if (sound?.imported === true && sound.name !== "") return sound.name;
  const match = /^(.+)-(\d+)$/.exec(id);
  const key = `effects.category.${match?.[1] ?? ""}`;
  if (match === null || !i18n.exists(key)) return id;
  return i18n.t("effects.soundName", { category: i18n.t(key as never), variant: match[2] });
}

/** The nearest volume of [`VOLUMES`], for the selector. */
export function nearestVolume(volumeDb: number): number {
  return VOLUMES.reduce((best, value) =>
    Math.abs(value - volumeDb) < Math.abs(best - volumeDb) ? value : best,
  );
}

/**
 * Plays one sound at a time, for listening in the panel. A failure is shown
 * once: a file that cannot be read both fails the play and fires `error`.
 */
function useListen(): (url: string, offsetMs?: number) => void {
  const current = useRef<HTMLAudioElement | null>(null);
  useEffect(() => () => current.current?.pause(), []);
  return (url, offsetMs = 0) => {
    current.current?.pause();
    if (typeof Audio === "undefined") return;
    const audio = new Audio(url);
    audio.currentTime = offsetMs / 1000;
    let shown = false;
    const once = (show: () => void): void => {
      if (shown) return;
      shown = true;
      show();
    };
    audio.addEventListener("error", () => once(() => reportMediaError(audio)));
    current.current = audio;
    audio.play().catch((error: unknown) => {
      // Stopped by the next sound: not a failure.
      if (error instanceof DOMException && error.name === "AbortError") return;
      const detail = error instanceof Error ? `${error.name}: ${error.message}` : String(error);
      once(() => reportFailure("playback", `${url}: ${detail}`));
    });
  };
}

function EffectRow({
  asset,
  effect,
  library,
  onSeek,
  onListen,
}: {
  asset: AssetView;
  effect: EffectView;
  library: readonly SoundView[];
  onSeek: (seconds: number) => void;
  onListen: (url: string, offsetMs?: number) => void;
}) {
  const { t } = useTranslation();
  const label = soundLabel(effect.sound, library);
  const cause = effect.cause === null ? "manual" : effect.cause;
  const suggested = effect.state === "suggested";
  return (
    <li
      data-state={effect.state}
      className={cn(
        "flex flex-col gap-1 rounded-md border p-2 text-xs",
        suggested ? "border-warning/60" : "border-border",
        !effect.enabled && "opacity-60",
      )}
    >
      <div className="flex items-center gap-2">
        <button
          type="button"
          className="font-mono tabular-nums text-muted hover:text-foreground"
          title={t("effects.seek")}
          onClick={() => onSeek(effect.sourceMs / 1000)}
        >
          {formatPrecise(effect.startMs)}
        </button>
        <span className="min-w-0 flex-1 truncate">{label}</span>
        <span className="text-muted">{t(`effects.cause.${cause}` as never)}</span>
      </div>
      {effect.missing && (
        <p role="alert" className="text-danger">
          {t("effects.missing", { sound: effect.sound })}
        </p>
      )}
      <div className="flex flex-wrap items-center gap-1">
        <Button
          size="icon"
          variant="ghost"
          className="size-6"
          disabled={effect.url === null}
          aria-label={t("effects.listen", { sound: label })}
          title={t("effects.listen", { sound: label })}
          onClick={() => {
            if (effect.url !== null) onListen(effect.url, effect.trimStartMs);
          }}
        >
          <Play aria-hidden />
        </Button>
        {suggested ? (
          <>
            <Button
              size="sm"
              variant="ghost"
              onClick={() => void setEffectState(asset.id, effect.id, "accepted")}
            >
              <Check aria-hidden />
              {t("effects.accept")}
            </Button>
            <Button
              size="sm"
              variant="ghost"
              onClick={() => void setEffectState(asset.id, effect.id, "rejected")}
            >
              <X aria-hidden />
              {t("effects.refuse")}
            </Button>
          </>
        ) : (
          <>
            {effect.state === "accepted" && !effect.manual && (
              <Button
                size="sm"
                variant="ghost"
                title={t("effects.keepHint")}
                onClick={() => void setEffectState(asset.id, effect.id, "accepted")}
              >
                <Pin aria-hidden />
                {t("effects.keep")}
              </Button>
            )}
            <label className="flex items-center gap-1">
              <input
                type="checkbox"
                checked={effect.enabled}
                onChange={(event) =>
                  void setEffectEnabled(asset.id, effect.id, event.currentTarget.checked)
                }
              />
              {t("effects.enabled")}
            </label>
          </>
        )}
        <Button
          size="icon"
          variant="ghost"
          className="ml-auto size-6"
          aria-label={t("effects.delete", { sound: label })}
          title={t("effects.delete", { sound: label })}
          onClick={() => void deleteEffect(asset.id, effect.id)}
        >
          <Trash2 aria-hidden />
        </Button>
      </div>
      <div className="grid grid-cols-2 gap-1">
        <label className="flex flex-col gap-0.5">
          <span className="text-muted">{t("effects.sound")}</span>
          <select
            className={FIELD}
            value={effect.sound}
            onChange={(event) =>
              void replaceEffectSound(asset.id, effect.id, event.currentTarget.value)
            }
          >
            {!library.some((sound) => sound.id === effect.sound) && (
              <option value={effect.sound}>{label}</option>
            )}
            {library.map((sound) => (
              <option key={sound.id} value={sound.id}>
                {soundLabel(sound.id, library)}
              </option>
            ))}
          </select>
        </label>
        <label className="flex flex-col gap-0.5">
          <span className="text-muted">{t("effects.volume")}</span>
          <select
            className={FIELD}
            value={nearestVolume(effect.volumeDb ?? 0)}
            onChange={(event) =>
              void setEffectVolume(asset.id, effect.id, Number(event.currentTarget.value))
            }
          >
            {VOLUMES.map((volume) => (
              <option key={volume} value={volume}>
                {t("effects.decibels", { value: volume > 0 ? `+${volume}` : volume })}
              </option>
            ))}
          </select>
        </label>
      </div>
    </li>
  );
}

/** Brings a sound of the user's into the library, with its license. */
function ImportForm({ onDone }: { onDone: (sound: SoundView | null) => void }) {
  const { t } = useTranslation();
  const [path, setPath] = useState<string | null>(null);
  const [name, setName] = useState("");
  const [category, setCategory] = useState<string>("impact");
  const [license, setLicense] = useState("");
  const [busy, setBusy] = useState(false);
  const submit = (event: FormEvent): void => {
    event.preventDefault();
    if (path === null || license.trim() === "") return;
    setBusy(true);
    void importSound(path, name, category, license).then((sound) => {
      setBusy(false);
      if (sound !== null) onDone(sound);
    });
  };
  return (
    <form
      aria-label={t("effects.import.title")}
      onSubmit={submit}
      className="flex flex-col gap-2 rounded-md border border-border p-2 text-xs"
    >
      <Button
        type="button"
        size="sm"
        variant="ghost"
        onClick={() =>
          void pickSoundFile().then((chosen) => {
            if (chosen === null) return;
            setPath(chosen);
            if (name === "") setName(fileStem(chosen));
          })
        }
      >
        <FileAudio aria-hidden />
        {path === null ? t("effects.import.pick") : fileStem(path)}
      </Button>
      <label className="flex flex-col gap-0.5">
        <span className="text-muted">{t("effects.import.name")}</span>
        <input
          className={FIELD}
          value={name}
          maxLength={200}
          onChange={(event) => setName(event.currentTarget.value)}
        />
      </label>
      <label className="flex flex-col gap-0.5">
        <span className="text-muted">{t("effects.import.category")}</span>
        <select
          className={FIELD}
          value={category}
          onChange={(event) => setCategory(event.currentTarget.value)}
        >
          {CATEGORIES.map((item) => (
            <option key={item} value={item}>
              {t(`effects.category.${item}`)}
            </option>
          ))}
        </select>
      </label>
      <label className="flex flex-col gap-0.5">
        <span className="text-muted">{t("effects.import.license")}</span>
        <input
          className={FIELD}
          value={license}
          maxLength={200}
          required
          placeholder={t("effects.import.licenseHint")}
          onChange={(event) => setLicense(event.currentTarget.value)}
        />
      </label>
      <div className="flex gap-1">
        <Button
          type="submit"
          size="sm"
          variant="primary"
          disabled={busy || path === null || license.trim() === ""}
        >
          {t("effects.import.submit")}
        </Button>
        <Button type="button" size="sm" variant="ghost" onClick={() => onDone(null)}>
          {t("effects.import.cancel")}
        </Button>
      </div>
    </form>
  );
}

/** The library: every sound by category, to listen to and to place at the playhead. */
function Library({
  asset,
  library,
  onImported,
  onListen,
}: {
  asset: AssetView;
  library: readonly SoundView[] | null;
  onImported: (sound: SoundView) => void;
  onListen: (url: string) => void;
}) {
  const { t } = useTranslation();
  const [category, setCategory] = useState<string>("all");
  const [importing, setImporting] = useState(false);
  const shown = (library ?? []).filter(
    (sound) => category === "all" || sound.category === category,
  );
  return (
    <section aria-labelledby="effects-library" className="flex flex-col gap-2">
      <div className="flex items-center justify-between gap-2">
        <h3 id="effects-library" className="text-xs font-semibold">
          {t("effects.library.title")}
        </h3>
        <select
          aria-label={t("effects.library.category")}
          className={cn(FIELD, "w-auto")}
          value={category}
          onChange={(event) => setCategory(event.currentTarget.value)}
        >
          <option value="all">{t("effects.library.all")}</option>
          {CATEGORIES.map((item) => (
            <option key={item} value={item}>
              {t(`effects.category.${item}`)}
            </option>
          ))}
        </select>
      </div>
      {library === null ? (
        <p role="status" className="text-xs text-muted">
          {t("effects.library.loading")}
        </p>
      ) : (
        <ul
          aria-label={t("effects.library.list")}
          className="flex max-h-48 flex-col overflow-y-auto"
        >
          {shown.map((sound) => {
            const label = soundLabel(sound.id, library);
            return (
              <li key={sound.id} className="flex items-center gap-1 text-xs">
                <Button
                  size="icon"
                  variant="ghost"
                  className="size-6"
                  aria-label={t("effects.listen", { sound: label })}
                  title={t("effects.listen", { sound: label })}
                  onClick={() => onListen(sound.url)}
                >
                  <Play aria-hidden />
                </Button>
                <span className="min-w-0 flex-1 truncate" title={sound.license ?? undefined}>
                  {label}
                </span>
                <span className="font-mono text-muted">{formatPrecise(sound.durationMs)}</span>
                <Button
                  size="icon"
                  variant="ghost"
                  className="size-6"
                  aria-label={t("effects.library.add", { sound: label })}
                  title={t("effects.library.add", { sound: label })}
                  onClick={() =>
                    void addEffect(asset.id, { atMs: playhead.seconds * 1000 }, sound.id)
                  }
                >
                  <Plus aria-hidden />
                </Button>
              </li>
            );
          })}
        </ul>
      )}
      {importing ? (
        <ImportForm
          onDone={(sound) => {
            setImporting(false);
            if (sound !== null) onImported(sound);
          }}
        />
      ) : (
        <Button size="sm" variant="ghost" onClick={() => setImporting(true)}>
          <FileAudio aria-hidden />
          {t("effects.import.open")}
        </Button>
      )}
    </section>
  );
}

/**
 * The sound effects of one asset ([SOUND EFFECTS], docs/SPRINTS.md, Sprint
 * 7): the engine with its mode and intensity, the effects of the edit, and
 * the library to listen to, place and import sounds.
 */
export function EffectsPanel({
  asset,
  onSeek,
}: {
  asset: AssetView;
  onSeek: (seconds: number) => void;
}) {
  const { t } = useTranslation();
  const effects = useAppStore((state) =>
    state.effects?.assetId === asset.id ? state.effects : null,
  );
  const [library, setLibrary] = useState<SoundView[] | null>(null);
  const [mode, setMode] = useState<string | null>(null);
  const [intensity, setIntensity] = useState<string | null>(null);
  const [running, setRunning] = useState(false);
  const listen = useListen();

  useEffect(() => {
    let cancelled = false;
    void fetchSoundLibrary().then((sounds) => {
      if (!cancelled) setLibrary(sounds ?? []);
    });
    return () => {
      cancelled = true;
    };
  }, []);

  const chosenMode = mode ?? effects?.mode ?? "suggestions";
  const chosenIntensity = intensity ?? effects?.intensity ?? "medium";
  const list = useMemo(() => effects?.effects ?? [], [effects]);
  const pending = list.filter((effect) => effect.state === "suggested").length;
  // What the manual mode takes away: suggestions the user has not changed
  // (a changed one is pinned and waits for an answer).
  const removable = list.filter((effect) => effect.state === "suggested" && !effect.manual).length;
  const accepted = list.filter((effect) => effect.state === "accepted").length;
  const run = (): void => {
    setRunning(true);
    void suggestEffects(asset.id, chosenMode, chosenIntensity).finally(() => setRunning(false));
  };

  return (
    <section aria-labelledby="effects-title" className="flex flex-col gap-3">
      <div className="flex items-baseline justify-between gap-2">
        <h2 id="effects-title" className="text-sm font-semibold">
          {t("effects.title")}
        </h2>
        <span role="status" className="text-xs text-muted">
          {effects === null
            ? t("effects.loading")
            : t("effects.count", { accepted, pending, count: list.length })}
        </span>
      </div>
      <div className="grid grid-cols-2 gap-2 text-xs">
        <label className="flex flex-col gap-0.5">
          <span className="text-muted">{t("effects.mode.label")}</span>
          <select
            className={FIELD}
            value={chosenMode}
            onChange={(event) => setMode(event.currentTarget.value)}
          >
            {MODES.map((item) => (
              <option key={item} value={item}>
                {t(`effects.mode.${item}`)}
              </option>
            ))}
          </select>
        </label>
        <label className="flex flex-col gap-0.5">
          <span className="text-muted">{t("effects.intensity.label")}</span>
          <select
            className={FIELD}
            value={chosenIntensity}
            disabled={chosenMode === "manual"}
            onChange={(event) => setIntensity(event.currentTarget.value)}
          >
            {INTENSITIES.map((item) => (
              <option key={item} value={item}>
                {t(`effects.intensity.${item}`)}
              </option>
            ))}
          </select>
        </label>
      </div>
      <p className="text-xs text-muted">{t(`effects.mode.${chosenMode}Hint` as never)}</p>
      {(chosenMode !== "manual" || removable > 0) && (
        <Button
          variant={list.length === 0 ? "primary" : "ghost"}
          disabled={running || asset.missing}
          onClick={run}
        >
          <Sparkles aria-hidden />
          {chosenMode === "manual" ? t("effects.clearPending") : t("effects.run")}
        </Button>
      )}
      {effects !== null && effects.marks.length > 0 && (
        <p className="text-xs text-muted">{t("effects.marks", { count: effects.marks.length })}</p>
      )}
      {list.length === 0 ? (
        effects !== null && <p className="text-xs text-muted">{t("effects.empty")}</p>
      ) : (
        <ul aria-label={t("effects.list")} className="flex flex-col gap-1">
          {list.map((effect) => (
            <EffectRow
              key={effect.id}
              asset={asset}
              effect={effect}
              library={library ?? []}
              onSeek={onSeek}
              onListen={listen}
            />
          ))}
        </ul>
      )}
      <Library
        asset={asset}
        library={library}
        onImported={(sound) => setLibrary((current) => [...(current ?? []), sound])}
        onListen={listen}
      />
    </section>
  );
}
