import { FolderOpen, Trash2 } from "lucide-react";
import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";

import { Button } from "@/components/ui/button";
import type { FolderKind } from "@/bindings";
import {
  clearCache,
  fetchPreferences,
  openAppFolder,
  pickFolder,
  setCacheLimit,
  setFfmpegFolder,
  setPreferredEncoder,
} from "@/lib/backend";
import type { PreferencesView } from "@/lib/types";

/** Limits offered for the cache, in GB (the default is 20). */
export const CACHE_LIMITS = [5, 10, 20, 50, 100, 200];
const FOLDERS: FolderKind[] = ["config", "cache", "models", "logs"];

/** Folders, cache, FFmpeg and encoder: the settings that are not models. */
export function PreferencesSettings() {
  const { t, i18n } = useTranslation();
  const [view, setView] = useState<PreferencesView | null>(null);
  const [loading, setLoading] = useState(true);
  const [confirming, setConfirming] = useState(false);

  useEffect(() => {
    let alive = true;
    void fetchPreferences().then((loaded) => {
      if (!alive) return;
      setView(loaded);
      setLoading(false);
    });
    return () => {
      alive = false;
    };
  }, []);

  const apply = async (change: Promise<PreferencesView | null>): Promise<void> => {
    const next = await change;
    if (next !== null) setView(next);
  };

  if (view === null) {
    return (
      <p role="status" className="text-sm text-muted">
        {loading ? t("settings.loading") : t("settings.failed")}
      </p>
    );
  }
  const limits = CACHE_LIMITS.includes(view.cache.limitGb)
    ? CACHE_LIMITS
    : [...CACHE_LIMITS, view.cache.limitGb].sort((a, b) => a - b);
  const usedGb = (view.cache.usedMb / 1024).toLocaleString(i18n.language, {
    maximumFractionDigits: 1,
  });

  return (
    <>
      {view.damagedCopies.length > 0 && (
        <div
          role="alert"
          className="flex flex-col gap-1 rounded-md border border-border p-3 text-sm"
        >
          <p>{t("settings.damaged.message")}</p>
          <ul className="select-text text-xs text-muted">
            {view.damagedCopies.map((copy) => (
              <li key={copy}>{copy}</li>
            ))}
          </ul>
          <p className="text-xs text-muted">{t("settings.damaged.hint")}</p>
        </div>
      )}
      <section aria-labelledby="folders-title" className="flex flex-col gap-3">
        <h2 id="folders-title" className="text-sm font-semibold">
          {t("settings.folders.title")}
        </h2>
        <ul className="flex flex-col gap-2">
          {FOLDERS.map((kind) => (
            <li key={kind} className="flex items-center justify-between gap-2 text-sm">
              <span className="flex min-w-0 flex-col">
                <span>{t(`settings.folders.${kind}`)}</span>
                <span
                  className="select-text truncate text-xs text-muted"
                  title={view.folders[kind]}
                >
                  {view.folders[kind]}
                </span>
              </span>
              <Button
                size="sm"
                variant="ghost"
                aria-label={t("settings.folders.open", { folder: t(`settings.folders.${kind}`) })}
                onClick={() => void openAppFolder(kind)}
              >
                <FolderOpen aria-hidden />
              </Button>
            </li>
          ))}
        </ul>
      </section>

      <section aria-labelledby="cache-title" className="flex flex-col gap-3">
        <h2 id="cache-title" className="text-sm font-semibold">
          {t("settings.cache.title")}
        </h2>
        <p className="text-sm text-muted">{t("settings.cache.description")}</p>
        <p role="status" className="text-sm">
          {t("settings.cache.used", { size: usedGb, count: view.cache.files })}
        </p>
        <label className="flex items-center gap-2 text-sm">
          {t("settings.cache.limit")}
          <select
            className="rounded-md border border-border bg-surface px-2 py-1"
            value={view.cache.limitGb}
            onChange={(event) => void apply(setCacheLimit(Number(event.target.value)))}
          >
            {limits.map((gb) => (
              <option key={gb} value={gb}>
                {t("settings.cache.gb", { count: gb })}
              </option>
            ))}
          </select>
        </label>
        <div className="flex flex-wrap items-center gap-2">
          {confirming ? (
            <>
              <Button
                size="sm"
                variant="primary"
                onClick={() => {
                  setConfirming(false);
                  void apply(clearCache());
                }}
              >
                {t("settings.cache.confirm")}
              </Button>
              <Button size="sm" variant="ghost" onClick={() => setConfirming(false)}>
                {t("settings.cache.keep")}
              </Button>
            </>
          ) : (
            <Button size="sm" onClick={() => setConfirming(true)}>
              <Trash2 aria-hidden />
              {t("settings.cache.clear")}
            </Button>
          )}
        </div>
      </section>

      <section aria-labelledby="ffmpeg-title" className="flex flex-col gap-3">
        <h2 id="ffmpeg-title" className="text-sm font-semibold">
          {t("settings.ffmpeg.title")}
        </h2>
        <p role="status" className="text-sm">
          {t(`settings.ffmpeg.origin.${view.ffmpeg.origin}`)}
          {view.ffmpeg.version === null
            ? ` ${t("settings.ffmpeg.notRunning")}`
            : ` (${view.ffmpeg.version})`}
        </p>
        {view.ffmpeg.skipped !== null && (
          <p className="text-sm text-danger">
            {t("settings.ffmpeg.skipped", { detail: view.ffmpeg.skipped })}
          </p>
        )}
        {view.ffmpeg.folder !== null && (
          <p className="select-text break-words text-xs text-muted">
            {t("settings.ffmpeg.chosen", { folder: view.ffmpeg.folder })}
          </p>
        )}
        {view.ffmpeg.restartNeeded && (
          <p className="text-sm text-accent">{t("settings.ffmpeg.restart")}</p>
        )}
        <div className="flex flex-wrap gap-2">
          <Button
            size="sm"
            onClick={() =>
              void pickFolder().then((folder) => {
                if (folder !== null) void apply(setFfmpegFolder(folder));
              })
            }
          >
            <FolderOpen aria-hidden />
            {t("settings.ffmpeg.choose")}
          </Button>
          {view.ffmpeg.folder !== null && (
            <Button size="sm" variant="ghost" onClick={() => void apply(setFfmpegFolder(null))}>
              {t("settings.ffmpeg.reset")}
            </Button>
          )}
        </div>
      </section>

      <section aria-labelledby="encoder-title" className="flex flex-col gap-3">
        <h2 id="encoder-title" className="text-sm font-semibold">
          {t("settings.encoder.title")}
        </h2>
        <label className="flex items-center gap-2 text-sm">
          {t("settings.encoder.label")}
          <select
            className="rounded-md border border-border bg-surface px-2 py-1"
            value={view.preferredEncoder ?? ""}
            onChange={(event) =>
              void apply(setPreferredEncoder(event.target.value === "" ? null : event.target.value))
            }
          >
            <option value="">{t("settings.encoder.auto")}</option>
            {view.encoders.map((encoder) => (
              <option key={encoder.name} value={encoder.name}>
                {t(encoder.hardware ? "settings.encoder.hardware" : "settings.encoder.software", {
                  name: encoder.name,
                })}
              </option>
            ))}
          </select>
        </label>
        {view.encoders.length === 0 && (
          <p className="text-sm text-danger">{t("settings.encoder.none")}</p>
        )}
      </section>
    </>
  );
}
