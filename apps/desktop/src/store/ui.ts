import { create } from "zustand";

import type { SafeAreaPlatform } from "@/features/captions/SafeAreas";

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
export const TOOLS = ["cuts", "text", "captions", "review"] as const;

export type Tool = (typeof TOOLS)[number];

interface UiState {
  section: Section;
  setSection: (section: Section) => void;
  tool: Tool;
  setTool: (tool: Tool) => void;
  /** The platform whose safe area is shaded over the player, if any. */
  safeArea: SafeAreaPlatform | null;
  setSafeArea: (platform: SafeAreaPlatform | null) => void;
}

/** Interface-only state. Project data lives in the Rust core. */
export const useUiStore = create<UiState>((set) => ({
  section: "home",
  setSection: (section) => set({ section }),
  tool: "cuts",
  setTool: (tool) => set({ tool }),
  safeArea: null,
  setSafeArea: (safeArea) => set({ safeArea }),
}));
