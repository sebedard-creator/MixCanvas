import { expect, it } from "vitest";
import { ANALYSIS_ALGORITHM_VERSION as version } from "../library/types";
import { applyAnalysisProgress, needsAnalysisUpgrade } from "./analysisJobs";
import { track } from "./libraryTrack.fixture";

it("retries an interrupted upgrade, not a completed failure at this version", () => {
  const older = track(1, { analysisVersion: version - 1, lastAttemptVersion: version - 1 });
  expect(needsAnalysisUpgrade(older)).toBe(true);
  expect(needsAnalysisUpgrade({ ...older, lastAttemptVersion: version })).toBe(false);
  expect(needsAnalysisUpgrade({ ...older, analysisVersion: version })).toBe(false);
  expect(needsAnalysisUpgrade({ ...older, isMissing: true })).toBe(false);
});

it("rejects late analysis events after completion, project changes or ID reuse", () => {
  const tracks = [track(1), track(2)];
  const event = { requestId: "batch", done: 1, total: 2, track: track(1, { bpm: 124 }) };
  expect(applyAnalysisProgress(tracks, null, event)).toBe(tracks);
  expect(applyAnalysisProgress(tracks, "new batch", event)).toBe(tracks);
  const replaced = [track(1, { filePath: "new.wav" })];
  expect(applyAnalysisProgress(replaced, "batch", event)).toEqual(replaced);
  expect(applyAnalysisProgress([], "batch", event)).toEqual([]);
  expect(applyAnalysisProgress(tracks, "batch", event)).toEqual([event.track, tracks[1]]);
});
