import { create } from "zustand";

import type { SafeAreaPlatform } from "@/features/captions/SafeAreas";
import type { ExportOptions } from "@/lib/types";

export const SECTIONS = [
  "home",
  "projects",
  "media",
  "templates",
  "recipes",
  "history",
  "settings",
] as const;

export type Section = (typeof SECTIONS)[number];

/** Tools of the panel on the right. */
export const TOOLS = [
  "cuts",
  "text",
  "captions",
  "audio",
  "effects",
  "tracks",
  "image",
  "brand",
  "review",
] as const;

export type Tool = (typeof TOOLS)[number];

interface UiState {
  section: Section;
  setSection: (section: Section) => void;
  tool: Tool;
  setTool: (tool: Tool) => void;
  /** The platform whose safe area is shaded over the player, if any. */
  safeArea: SafeAreaPlatform | null;
  /** The player shows the whole source with the window over it. */
  wholeFrame: boolean;
  setWholeFrame: (wholeFrame: boolean) => void;
  setSafeArea: (platform: SafeAreaPlatform | null) => void;
  /** The preview plays the voice as recorded instead of treated. */
  audioBypass: boolean;
  setAudioBypass: (bypass: boolean) => void;
  /** How the next export is made; kept between sessions. */
  exportOptions: ExportOptions;
  setExportOptions: (options: ExportOptions) => void;
}

const EXPORT_OPTIONS_KEY = "pareceredit.exportOptions";

export const DEFAULT_EXPORT_OPTIONS: ExportOptions = {
  preset: "original",
  frameRate: null,
  quality: null,
  bitrateKbps: null,
};

function savedExportOptions(): ExportOptions {
  try {
    const text = globalThis.localStorage?.getItem(EXPORT_OPTIONS_KEY);
    if (text === null || text === undefined) return DEFAULT_EXPORT_OPTIONS;
    return { ...DEFAULT_EXPORT_OPTIONS, ...(JSON.parse(text) as Partial<ExportOptions>) };
  } catch {
    // Unreadable: the defaults, and the next choice writes it again.
    return DEFAULT_EXPORT_OPTIONS;
  }
}

/** Interface-only state. Project data lives in the Rust core. */
export const useUiStore = create<UiState>((set) => ({
  section: "home",
  setSection: (section) => set({ section }),
  tool: "cuts",
  setTool: (tool) => set({ tool }),
  safeArea: null,
  setSafeArea: (safeArea) => set({ safeArea }),
  wholeFrame: false,
  setWholeFrame: (wholeFrame) => set({ wholeFrame }),
  audioBypass: false,
  setAudioBypass: (audioBypass) => set({ audioBypass }),
  exportOptions: savedExportOptions(),
  setExportOptions: (exportOptions) => {
    globalThis.localStorage?.setItem(EXPORT_OPTIONS_KEY, JSON.stringify(exportOptions));
    set({ exportOptions });
  },
}));
