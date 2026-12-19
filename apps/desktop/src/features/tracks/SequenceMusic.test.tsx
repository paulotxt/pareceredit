import { render, screen } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import type { SequencePreviewView_Serialize as SequencePreviewView } from "@/bindings";
import { loadSequenceTracks } from "@/lib/backend";
import { useAppStore } from "@/store/app";

import { SequenceMusic } from "./SequenceMusic";
import type { SequenceTracks } from "./types";

vi.mock("@/lib/backend");

const tracks: SequenceTracks = {
  revision: 2,
  overlays: [],
  music: [
    {
      id: 7,
      startMs: 0,
      endMs: 30_000,
      trimMs: 0,
      fileMs: 120_000,
      volumeDb: -12,
      fadeInMs: 0,
      fadeOutMs: 0,
      ducked: true,
      name: "trilha ação.mp3",
      path: "C:\\músicas\\trilha ação.mp3",
      missing: false,
      url: "http://music/7",
      beatsMs: [],
      bpm: null,
    },
  ],
  ducking: { enabled: true, depthDb: 15, attackMs: 250, releaseMs: 500 },
  regions: [],
  inOnedrive: false,
};

/** The backend puts what it reads in the store, as the real one does. */
function reads(answer: SequenceTracks): void {
  vi.mocked(loadSequenceTracks).mockImplementation(() => {
    useAppStore.getState().setSequenceTracks(answer);
    return Promise.resolve(answer);
  });
}

function preview(notAnalysed: string[]): SequencePreviewView {
  return {
    revision: 2,
    width: 1280,
    height: 720,
    frameRate: [30, 1],
    clips: [],
    music: [],
    regions: [],
    notAnalysed,
    overlays: [],
  };
}

describe("SequenceMusic", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    useAppStore.setState(useAppStore.getInitialState(), true);
    reads(tracks);
  });

  it("names the videos whose speech is not analysed, under whose clips the music does not go down", async () => {
    useAppStore.getState().setSequencePreview(preview(["fala ação.mp4", "entrevista.mov"]));
    render(<SequenceMusic />);
    expect(await screen.findByRole("status")).toHaveTextContent(
      "A música não abaixa sob os clipes destes vídeos, que ainda não têm a análise de voz: fala ação.mp4, entrevista.mov.",
    );
  });

  it("says nothing when every video is analysed, or when there is no music", async () => {
    useAppStore.getState().setSequencePreview(preview([]));
    const { unmount } = render(<SequenceMusic />);
    expect(await screen.findByText("trilha ação.mp3")).toBeInTheDocument();
    expect(screen.queryByRole("status")).toBeNull();
    unmount();
    useAppStore.getState().setSequenceTracks(null);
    reads({ ...tracks, music: [] });
    useAppStore.getState().setSequencePreview(preview(["fala ação.mp4"]));
    render(<SequenceMusic />);
    expect(await screen.findByText(/Nenhuma música na sequência/)).toBeInTheDocument();
    expect(screen.queryByRole("status")).toBeNull();
  });
});
