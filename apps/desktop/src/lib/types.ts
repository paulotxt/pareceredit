/**
 * Types of the data that arrives from the Rust side. The generated bindings
 * describe each type twice (as sent and as received by Rust); the interface
 * only ever receives them, so it uses the "as sent" shape.
 */
import type {
  AppEvent_Serialize,
  AssetView_Serialize,
  EditView_Serialize,
  OperationView_Serialize,
  ProjectView_Serialize,
  TaskView_Serialize,
} from "@/bindings";

export type AppEvent = AppEvent_Serialize;
export type AssetView = AssetView_Serialize;
export type EditView = EditView_Serialize;
export type OperationView = OperationView_Serialize;
export type ProjectView = ProjectView_Serialize;
export type TaskView = TaskView_Serialize;
export type {
  CommandError,
  CustomCutsView,
  CutsRequest,
  HistoryEntryView,
  IntensityView,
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
