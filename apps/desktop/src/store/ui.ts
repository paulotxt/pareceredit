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

interface UiState {
  section: Section;
  setSection: (section: Section) => void;
}

/** Interface-only state. Project data lives in the Rust core. */
export const useUiStore = create<UiState>((set) => ({
  section: "home",
  setSection: (section) => set({ section }),
}));
