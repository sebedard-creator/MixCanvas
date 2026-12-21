import type { TimelineClip } from "../timeline/types";
import type { TempoClock } from "./tempoCurve";
import { loopTurns } from "./clipTrim";
import { WAVEFORM_WINDOW_QUANTUM_PX, waveformWindow } from "./waveformWindow";

export function clipSourceBeat(clip: TimelineClip, beat: number, clock: TempoClock): number {
  if (clip.tempoMatchingEnabled !== false || !clip.bpm || !Number.isFinite(beat)) return beat;
  return clip.anchorBeat + (clock.secondsAtBeat(beat) - clock.secondsAtBeat(clip.anchorBeat)) * clip.bpm / 60;
}

export function clipProjectBeat(clip: TimelineClip, sourceBeat: number, clock: TempoClock): number {
  if (clip.tempoMatchingEnabled !== false || !clip.bpm || !Number.isFinite(sourceBeat)) return sourceBeat;
  return clock.beatAtSeconds(clock.secondsAtBeat(clip.anchorBeat) + (sourceBeat - clip.anchorBeat) * 60 / clip.bpm);
}

/** Existing trim and loop tools operate in source beats in both playback modes. */
export function sourceClip(clip: TimelineClip, clock: TempoClock): TimelineClip {
  if (clip.tempoMatchingEnabled !== false) return clip;
  return { ...clip, visualStartBeat: clipSourceBeat(clip, clip.visualStartBeat, clock), visualEndBeat: clipSourceBeat(clip, clip.visualEndBeat, clock) };
}

export function projectClip(clip: TimelineClip, clock: TempoClock): TimelineClip {
  if (clip.tempoMatchingEnabled !== false) return clip;
  return { ...clip, visualStartBeat: clipProjectBeat(clip, clip.visualStartBeat, clock), visualEndBeat: clipProjectBeat(clip, clip.visualEndBeat, clock) };
}

export function clipAtAnchor(clip: TimelineClip, anchorBeat: number, clock: TempoClock): TimelineClip {
  const source = sourceClip(clip, clock);
  const delta = anchorBeat - clip.anchorBeat;
  return projectClip({ ...source, anchorBeat, visualStartBeat: source.visualStartBeat + delta, visualEndBeat: source.visualEndBeat + delta }, clock);
}

export function minimumClipAnchor(clip: TimelineClip, clock: TempoClock): number {
  const offset = Math.max(0, clip.preRollBeats - clip.trimStartBeats + (clip.looping ? clip.loopLeadBeats : 0));
  return Math.ceil(clip.tempoMatchingEnabled === false && clip.bpm ? clock.beatAtSeconds(offset * 60 / clip.bpm) : offset);
}

export function clipLoopTurns(
  clip: TimelineClip,
  pixelsPerBeat: number,
  clock: TempoClock,
  view?: { fromPx: number; widthPx: number },
) {
  if (view && (!(view.widthPx > 0) || !(pixelsPerBeat > 0))) return [];
  const source = sourceClip(clip, clock);
  // Convert both edges independently: a FREE clip may span several tempos.
  // Two extra pixels cover rounding and the minimum one-pixel tile width.
  const margin = WAVEFORM_WINDOW_QUANTUM_PX + 2;
  const at = (px: number) => clipSourceBeat(clip, clip.visualStartBeat + px / pixelsPerBeat, clock);
  const window = view && clip.looping ? {
    fromBeat: at(view.fromPx - margin),
    toBeat: at(view.fromPx + view.widthPx + margin),
  } : undefined;
  const turns = loopTurns(source, pixelsPerBeat, window).map((turn) => {
    const projectStartBeat = clipProjectBeat(clip, turn.sourceStartBeat, clock);
    const projectEndBeat = clipProjectBeat(clip, turn.sourceEndBeat, clock);
    if (clip.tempoMatchingEnabled !== false) return { ...turn, projectStartBeat, projectEndBeat };
    const left = Math.round((projectStartBeat - clip.visualStartBeat) * pixelsPerBeat);
    const right = Math.round((projectEndBeat - clip.visualStartBeat) * pixelsPerBeat);
    return { ...turn, projectStartBeat, projectEndBeat, offsetPx: left, widthPx: Math.max(1, right - left) };
  });
  return view ? turns.filter((turn) =>
    waveformWindow(turn.widthPx, view.fromPx - turn.offsetPx, view.widthPx) !== null
  ) : turns;
}
