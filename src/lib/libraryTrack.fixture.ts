import type { LibraryTrack } from "../library/types";

export function track(id: number, overrides: Partial<LibraryTrack> = {}): LibraryTrack {
  return {
    id,
    filePath: `${id}.mp3`,
    fileName: `${id}.mp3`,
    artist: null,
    title: null,
    durationMs: 0,
    sampleRate: 44_100,
    channels: 2,
    bpm: null,
    analyzedBpm: null,
    bpmConfidence: null,
    firstBeatMs: null,
    analyzedFirstBeatMs: null,
    beatCount: 0,
    isCorrected: false,
    analysisStatus: "analyzed",
    analysisError: null,
    analysisVersion: 1,
    lastAttemptVersion: 1,
    isMissing: false,
    tempoMatchingEnabled: true,
    ...overrides,
  };
}
