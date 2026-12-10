import { create } from "zustand";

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
export const TOOLS = ["cuts", "text", "review"] as const;

export type Tool = (typeof TOOLS)[number];

interface UiState {
  section: Section;
  setSection: (section: Section) => void;
  tool: Tool;
  setTool: (tool: Tool) => void;
}

/** Interface-only state. Project data lives in the Rust core. */
export const useUiStore = create<UiState>((set) => ({
  section: "home",
  setSection: (section) => set({ section }),
  tool: "cuts",
  setTool: (tool) => set({ tool }),
}));
