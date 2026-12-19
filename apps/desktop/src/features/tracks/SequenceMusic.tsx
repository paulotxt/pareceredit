import { Music } from "lucide-react";
import { useEffect } from "react";
import { useTranslation } from "react-i18next";

import { Button } from "@/components/ui/button";
import {
  addSequenceMusic,
  deleteSequenceMusic,
  loadSequenceTracks,
  moveSequenceMusic,
  pickMusicFile,
  setSequenceDucking,
  setSequenceMusicDucked,
  setSequenceMusicFades,
  setSequenceMusicVolume,
} from "@/lib/backend";
import { useAppStore } from "@/store/app";
import { sequencePlayhead } from "@/store/playhead";

import { DuckingFields, MusicRow, NumberField, type MusicActions } from "./fields";

/**
 * The music of the sequence and its ducking (ADR 0025, item 18): one track
 * in sequence time, going down under the speech of each clip. Shown while
 * the sequence is on screen; the export of the sequence mixes it in.
 */
const NONE: string[] = [];

export function SequenceMusic() {
  const { t } = useTranslation();
  // The same music as the lane of the timeline: the store keeps it, read
  // again after every edit of the sequence, undo and redo included.
  const tracks = useAppStore((state) => state.sequenceTracks);
  const lengthMs = useAppStore((state) => (state.sequence?.durationUs ?? 0) / 1000);
  // Read with the preview: under the clips of these videos the music does
  // not go down, in the preview as in the export (ADR 0027, item 2).
  const notAnalysed = useAppStore((state) => state.sequencePreview?.notAnalysed ?? NONE);
  useEffect(() => {
    if (useAppStore.getState().sequenceTracks === null) void loadSequenceTracks();
  }, []);

  // Each change puts its answer in the store.
  const show = (change: Promise<unknown>): void => {
    void change;
  };
  const actions: MusicActions = {
    remove: (id) => show(deleteSequenceMusic(id)),
    volume: (id, volumeDb) => show(setSequenceMusicVolume(id, volumeDb)),
    fades: (id, fadeInMs, fadeOutMs) => show(setSequenceMusicFades(id, fadeInMs, fadeOutMs)),
    ducked: (id, ducked) => show(setSequenceMusicDucked(id, ducked)),
  };
  const add = async (): Promise<void> => {
    const path = await pickMusicFile();
    if (path !== null) show(addSequenceMusic(path, sequencePlayhead.us / 1000));
  };

  return (
    <section aria-labelledby="sequence-music-title" className="flex flex-col gap-2">
      <div className="flex items-center justify-between gap-2">
        <h3 id="sequence-music-title" className="text-xs font-semibold">
          {t("tracks.sequence.title")}
        </h3>
        <Button size="sm" variant="ghost" disabled={tracks === null} onClick={() => void add()}>
          <Music aria-hidden />
          {t("tracks.music.add")}
        </Button>
      </div>
      <p className="text-xs text-muted">{t("tracks.sequence.hint")}</p>
      {tracks?.inOnedrive === true && (
        <p role="status" className="text-xs text-warning">
          {t("tracks.onedrive")}
        </p>
      )}
      {tracks !== null && tracks.music.length > 0 && notAnalysed.length > 0 && (
        <p role="status" className="text-xs text-warning">
          {t("tracks.sequence.notAnalysed", { videos: notAnalysed.join(", ") })}
        </p>
      )}
      {tracks !== null && tracks.music.length === 0 && (
        <p className="text-xs text-muted">{t("tracks.sequence.empty")}</p>
      )}
      {tracks !== null && tracks.music.length > 0 && (
        <ul aria-label={t("tracks.sequence.list")} className="flex flex-col gap-1">
          {tracks.music.map((clip) => (
            <MusicRow key={clip.id} clip={clip} actions={actions}>
              <NumberField
                label={t("tracks.sequence.start")}
                unit="ms"
                value={clip.startMs}
                min={0}
                max={Math.max(0, Math.floor(lengthMs))}
                step={100}
                onCommit={(startMs) => show(moveSequenceMusic(clip, startMs))}
              />
            </MusicRow>
          ))}
        </ul>
      )}
      {tracks !== null && (
        <section aria-labelledby="sequence-ducking-title" className="flex flex-col gap-2 text-xs">
          <h3 id="sequence-ducking-title" className="font-semibold">
            {t("tracks.sequence.ducking")}
          </h3>
          <DuckingFields
            ducking={tracks.ducking}
            onChange={(ducking) => show(setSequenceDucking(ducking))}
          />
          <p className="text-muted">{t("tracks.sequence.duckingHint")}</p>
        </section>
      )}
    </section>
  );
}
