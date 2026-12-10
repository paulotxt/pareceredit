import { beforeEach, describe, expect, it } from "vitest";

import { makeAsset, makeProject, makeTask } from "@/test/fixtures";

import { lastTaskOf, proxyTaskOf, useAppStore } from "./app";

const state = () => useAppStore.getState();

describe("app store", () => {
  beforeEach(() => useAppStore.setState(useAppStore.getInitialState(), true));

  it("starts without an answer from the backend", () => {
    expect(state().project).toBeUndefined();
  });

  it("opens a project: keeps its data, selects the first asset and drops old tasks", () => {
    state().upsertTask(makeTask({ id: 7 }));
    state().setProject(makeProject([makeAsset({ id: 3 }), makeAsset({ id: 4 })]));
    expect(state().project).toEqual({
      id: "p1",
      name: "Meu projeto",
      path: "C:\\projetos\\meu.autoedit",
    });
    expect(state().assets.map((asset) => asset.id)).toEqual([3, 4]);
    expect(state().selectedAssetId).toBe(3);
    expect(state().tasks).toEqual({});
  });

  it("closes a project", () => {
    state().setProject(makeProject([makeAsset()]));
    state().setProject(null);
    expect(state().project).toBeNull();
    expect(state().assets).toEqual([]);
    expect(state().selectedAssetId).toBeNull();
  });

  it("adds a new asset, replaces a known one and keeps the selection", () => {
    state().setProject(makeProject());
    state().upsertAsset(makeAsset({ id: 1 }));
    expect(state().selectedAssetId).toBe(1);
    state().upsertAsset(makeAsset({ id: 2 }));
    state().upsertAsset(makeAsset({ id: 1, proxyUrl: "stream://localhost/proxy/1" }));
    expect(state().assets.map((asset) => asset.id)).toEqual([1, 2]);
    expect(state().assets[0]?.proxyUrl).toBe("stream://localhost/proxy/1");
    expect(state().selectedAssetId).toBe(1);
  });

  it("tracks tasks by id", () => {
    state().setTasks([makeTask({ id: 1 }), makeTask({ id: 2 })]);
    state().upsertTask(makeTask({ id: 2, status: "succeeded" }));
    expect(state().tasks[2]?.status).toBe("succeeded");
    state().dismissTask(1);
    expect(Object.keys(state().tasks)).toEqual(["2"]);
  });

  it("gives each notice its own id and removes only the dismissed one", () => {
    state().notify({ kind: "error", code: "io", detail: "a" });
    state().notify({ kind: "error", code: "io", detail: "b" });
    const [first, second] = state().notices;
    expect(first?.id).not.toBe(second?.id);
    state().dismissNotice(first?.id ?? -1);
    expect(state().notices).toEqual([second]);
  });
});

describe("proxyTaskOf", () => {
  it("finds only the queued or running proxy task of that file", () => {
    const tasks = {
      1: makeTask({ id: 1, status: "succeeded" }),
      2: makeTask({ id: 2, kind: "export" }),
      3: makeTask({ id: 3, subject: "outro.mp4" }),
      4: makeTask({ id: 4, status: "queued" }),
    };
    expect(proxyTaskOf(tasks, "entrevista.mp4")?.id).toBe(4);
    expect(proxyTaskOf(tasks, "ausente.mp4")).toBeNull();
  });
});

describe("lastTaskOf", () => {
  it("finds the newest task of that kind and file, whatever became of it", () => {
    const tasks = {
      9: makeTask({ id: 9, kind: "analysis", status: "succeeded" }),
      12: makeTask({ id: 12, kind: "analysis", status: "failed" }),
      // Newer, but of another kind or of another file.
      20: makeTask({ id: 20, kind: "proxy" }),
      21: makeTask({ id: 21, kind: "analysis", subject: "outro.mp4" }),
    };
    expect(lastTaskOf(tasks, "analysis", "entrevista.mp4")?.id).toBe(12);
    expect(lastTaskOf(tasks, "export", "entrevista.mp4")).toBeNull();
    expect(lastTaskOf({}, "analysis", "entrevista.mp4")).toBeNull();
  });
});
