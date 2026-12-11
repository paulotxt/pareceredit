import type { AssetView } from "@/lib/types";
import { activeTaskOf, useAppStore } from "@/store/app";

/**
 * State of a module as its button shows it (docs/ESPECIFICACAO.md §11):
 * not analysed, analysing, suggestions ready or applied, plus "ready" for the
 * cuts (analysed, nothing suggested yet) and "off" for the voice chain,
 * which makes no suggestions.
 */
export type ModuleState = "notAnalysed" | "analysing" | "ready" | "suggestions" | "applied" | "off";

/** The modules with a state: cuts, subtitles, audio and sound effects. */
export type StatefulTool = "cuts" | "captions" | "audio" | "effects";

/** The state of each module for `asset`, from what the app already holds. */
export function useModuleStates(asset: AssetView): Record<StatefulTool, ModuleState> {
  const edits = useAppStore((state) => (state.edits?.assetId === asset.id ? state.edits : null));
  const transcript = useAppStore((state) =>
    state.transcript?.assetId === asset.id ? state.transcript : null,
  );
  const captions = useAppStore((state) =>
    state.captions?.assetId === asset.id ? state.captions : null,
  );
  const audio = useAppStore((state) => (state.audio?.assetId === asset.id ? state.audio : null));
  const effects = useAppStore((state) =>
    state.effects?.assetId === asset.id ? state.effects : null,
  );
  const analysing = useAppStore(
    (state) => activeTaskOf(state.tasks, "analysis", asset.fileName) !== null,
  );
  const transcribing = useAppStore(
    (state) => activeTaskOf(state.tasks, "transcription", asset.fileName) !== null,
  );
  const rendering = useAppStore(
    (state) => activeTaskOf(state.tasks, "voicePreview", asset.fileName) !== null,
  );

  const cuts = (edits?.operations ?? []).filter((operation) => operation.kind === "cut");
  const cutsState: ModuleState = !asset.analysed
    ? analysing
      ? "analysing"
      : "notAnalysed"
    : cuts.some((operation) => operation.state === "suggested")
      ? "suggestions"
      : cuts.some((operation) => operation.state === "accepted")
        ? "applied"
        : "ready";
  const captionsState: ModuleState = transcribing
    ? "analysing"
    : captions?.template !== null && captions?.template !== undefined
      ? "applied"
      : (transcript?.words.length ?? 0) > 0
        ? "suggestions"
        : "notAnalysed";
  const audioState: ModuleState = rendering
    ? "analysing"
    : audio?.chain !== null && audio?.chain !== undefined
      ? "applied"
      : "off";
  const effectsList = effects?.effects ?? [];
  const effectsState: ModuleState = !asset.analysed
    ? analysing
      ? "analysing"
      : "notAnalysed"
    : effectsList.some((effect) => effect.state === "suggested")
      ? "suggestions"
      : effectsList.some((effect) => effect.state === "accepted")
        ? "applied"
        : "ready";
  return { cuts: cutsState, captions: captionsState, audio: audioState, effects: effectsState };
}
