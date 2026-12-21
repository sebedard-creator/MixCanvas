import { describe, expect, it } from "vitest";
import reference from "../../src-tauri/tests/fixtures/session-v1.json";
import type { TimelineClip } from "../timeline/types";
import { clipLoopTurns, clipProjectBeat, clipSourceBeat, projectClip } from "./clipClock";
import { createTempoClock, tempoBpmAtBeat } from "./tempoCurve";

// The native render plan uses the very same expected positions, not numbers
// exported by either implementation. Seconds accumulate one whole beat at a time.
const { initialBpm, points, clock: samples, anchor, cases } = reference.geometry;
const clock = createTempoClock(initialBpm, points.map((p, i) => ({ ...p, clipId: i + 1 })));

describe("session v1 — shared native and UI geometry", () => {
  it("matches the reference in both directions on rising and falling ramps", () => {
    expect(reference.version).toBe(1);
    for (const { beat, seconds, bpm } of samples) {
      expect(clock.secondsAtBeat(beat)).toBeCloseTo(seconds, 9);
      expect(clock.beatAtSeconds(seconds)).toBeCloseTo(beat, 9);
      expect(tempoBpmAtBeat(clock.points, Math.floor(beat))).toBeCloseTo(bpm, 9);
    }
  });

  it.each(cases)("$name: edges, source trims and waveform seams", (c) => {
    const preRollBeats = c.firstBeatMs * c.bpm / 60_000;
    const durationBeats = c.durationMs * c.bpm / 60_000 - c.trim[0] - c.trim[1];
    const start = anchor - preRollBeats + c.trim[0];
    const clip = projectClip({
      anchorBeat: anchor, bpm: c.bpm, tempoMatchingEnabled: c.matched, preRollBeats,
      trimStartBeats: c.trim[0], trimEndBeats: c.trim[1], durationBeats,
      visualStartBeat: start - c.lead, visualEndBeat: start + durationBeats + c.tail,
      looping: c.lead + c.tail > 0, loopLeadBeats: c.lead, loopTailBeats: c.tail,
    } as TimelineClip, clock);
    expect(clip.visualStartBeat).toBeCloseTo(c.turns[0].start, 9);
    expect(clip.visualEndBeat).toBeCloseTo(c.turns.at(-1)!.end, 9);

    for (const zoom of [17.25, 96]) {
      const turns = clipLoopTurns(clip, zoom, clock);
      expect(turns).toHaveLength(c.turns.length);
      turns.forEach((turn, index) => {
        const expected = c.turns[index];
        expect(turn.projectStartBeat).toBeCloseTo(expected.start, 9);
        expect(turn.projectEndBeat).toBeCloseTo(expected.end, 9);
        expect(turn.trimStartBeats).toBeCloseTo(expected.trim[0], 9);
        expect(turn.trimEndBeats).toBeCloseTo(expected.trim[1], 9);
        expect(clipSourceBeat(clip, expected.start, clock)).toBeCloseTo(turn.sourceStartBeat, 9);
        expect(clipProjectBeat(clip, turn.sourceStartBeat + turn.durationBeats, clock)).toBeCloseTo(expected.end, 9);
        if (index) expect(turn.offsetPx).toBe(turns[index - 1].offsetPx + turns[index - 1].widthPx);
      });
    }
  });
});
