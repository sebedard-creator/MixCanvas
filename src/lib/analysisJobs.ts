import { ANALYSIS_ALGORITHM_VERSION, type AnalysisProgress, type LibraryTrack } from "../library/types";

export function needsAnalysisUpgrade(
  track: Pick<LibraryTrack, "isMissing" | "analysisVersion" | "lastAttemptVersion">,
) {
  return !track.isMissing &&
    Math.max(track.analysisVersion, track.lastAttemptVersion) < ANALYSIS_ALGORITHM_VERSION;
}

// A queued event can outlive its batch or even the whole project.
export function applyAnalysisProgress(
  tracks: LibraryTrack[], activeId: string | null, { requestId, track }: AnalysisProgress,
) {
  if (activeId !== requestId) return tracks;
  return tracks.map((existing) =>
    existing.id === track.id && existing.filePath === track.filePath ? track : existing,
  );
}
