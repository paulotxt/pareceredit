/**
 * Types of the data that arrives from the Rust side. The generated bindings
 * describe each type twice (as sent and as received by Rust); the interface
 * only ever receives them, so it uses the "as sent" shape.
 */
import type {
  AppEvent_Serialize,
  AudioChainView_Deserialize,
  AudioChainView_Serialize,
  AudioView_Serialize,
  BatchFileView_Serialize,
  ExportOptionsView_Deserialize,
  RecipeView_Deserialize,
  RecipeView_Serialize,
  RecipesView_Serialize,
  VoicePreviewView_Serialize,
  AssetView_Serialize,
  BlockEditView_Deserialize,
  CaptionBlockView_Serialize,
  CaptionsView_Serialize,
  EditView_Serialize,
  EffectView_Serialize,
  EffectsView_Serialize,
  SoundView_Serialize,
  FontView_Serialize,
  ModelsView_Serialize,
  PreferencesView_Serialize,
  UpdateView_Serialize,
  OperationView_Serialize,
  ProjectView_Serialize,
  ReplaceOutcome_Serialize,
  SequencePreviewView_Serialize,
  SequenceView_Serialize,
  TaskView_Serialize,
  TranscriptView_Serialize,
  WordView_Serialize,
} from "@/bindings";

export type AppEvent = AppEvent_Serialize;
export type AssetView = AssetView_Serialize;
export type EditView = EditView_Serialize;
export type SequenceView = SequenceView_Serialize;
export type SequencePreviewView = SequencePreviewView_Serialize;
export type OperationView = OperationView_Serialize;
export type ProjectView = ProjectView_Serialize;
export type TaskView = TaskView_Serialize;
export type TranscriptView = TranscriptView_Serialize;
export type WordView = WordView_Serialize;
export type ModelsView = ModelsView_Serialize;
export type PreferencesView = PreferencesView_Serialize;
export type UpdateView = UpdateView_Serialize;
export type ReplaceOutcome = ReplaceOutcome_Serialize;
export type CaptionsView = CaptionsView_Serialize;
export type CaptionBlockView = CaptionBlockView_Serialize;
export type FontView = FontView_Serialize;
export type EffectsView = EffectsView_Serialize;
export type EffectView = EffectView_Serialize;
export type { MarkView } from "@/bindings";
export type SoundView = SoundView_Serialize;
/** Sent to Rust, so the "as received" shape. */
export type BlockEditView = BlockEditView_Deserialize;
export type AudioView = AudioView_Serialize;
export type AudioChainView = AudioChainView_Serialize;
export type VoicePreviewView = VoicePreviewView_Serialize;
export type RecipeView = RecipeView_Serialize;
export type RecipesView = RecipesView_Serialize;
export type BatchFileView = BatchFileView_Serialize;
/** Sent to Rust. */
export type AudioChainInput = AudioChainView_Deserialize;
export type ExportOptions = ExportOptionsView_Deserialize;
export type RecipeInput = RecipeView_Deserialize;
export type {
  CommandError,
  CustomCutsView,
  CutsRequest,
  HistoryEntryView,
  IntensityView,
  ModelView,
  OperationStateView,
  WaveformWindow,
  ErrorCode,
  ImportIssue,
  ImportIssueKind,
  ImportOutcome,
  RecentProject,
  TaskKind,
  TaskStatus,
} from "@/bindings";
