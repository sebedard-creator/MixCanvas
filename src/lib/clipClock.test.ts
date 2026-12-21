import { describe, expect, it } from "vitest";
import { createTempoClock } from "./tempoCurve";
import { clipAtAnchor, clipLoopTurns, clipProjectBeat, clipSourceBeat, minimumClipAnchor, projectClip, sourceClip } from "./clipClock";
import { clipWithTrim, trimForEdge } from "./clipTrim";
import { waveformWindow } from "./waveformWindow";
import { VIEW_RENDER_STEP_PX } from "./timelineZoom";
import type { TimelineClip } from "../timeline/types";

const clip = { id: 1, anchorBeat: 16, bpm: 100, tempoMatchingEnabled: false, preRollBeats: 0,
  trimStartBeats: 0, trimEndBeats: 0, durationBeats: 8, visualStartBeat: 16, visualEndBeat: 25.6,
  looping: false, loopLeadBeats: 0, loopTailBeats: 0 } as TimelineClip;

describe("windowed loop waveforms", () => {
  const ramp = createTempoClock(92, [
    { beat: 220, bpm: 172, clipId: 2 }, { beat: 670, bpm: 85, clipId: 3 },
  ]);
  const long = {
    ...clip, anchorBeat: 0, tempoMatchingEnabled: true, looping: true,
    visualStartBeat: 0, visualEndBeat: 1024, durationBeats: 0.5, loopTailBeats: 1023.5,
  };

  it("only prepares the 39 tiles that have a waveform window in the audit case", () => {
    const turns = clipLoopTurns(long, 80, ramp, { fromPx: 40512, widthPx: 1024 });
    expect(turns).toHaveLength(39);
    expect(turns[0]).toMatchObject({ key: "turn-1006", offsetPx: 40240, sourceStartBeat: 503 });
    expect(turns.at(-1)).toMatchObject({ key: "turn-1044", offsetPx: 41760, widthPx: 40 });
    expect(clipLoopTurns(long, 80, ramp, { fromPx: 40512, widthPx: 0 })).toEqual([]);
    expect(clipLoopTurns(long, 80, ramp, { fromPx: 90000, widthPx: 1024 })).toEqual([]);
  });

  it("retains the source trims when the viewport starts or ends inside a partial turn", () => {
    const partial = {
      ...long, anchorBeat: 500, visualStartBeat: 1.75, visualEndBeat: 1002.125,
      trimStartBeats: 4, trimEndBeats: 5, loopLeadBeats: 498.25, loopTailBeats: 501.625,
    };
    const first = clipLoopTurns(partial, 80, ramp, { fromPx: -350, widthPx: 700 })[0];
    const last = clipLoopTurns(partial, 80, ramp, { fromPx: 80000, widthPx: 700 }).at(-1);
    expect(first).toMatchObject({ key: "turn--997", sourceStartBeat: 1.75, trimStartBeats: 4.25, widthPx: 20 });
    expect(last).toMatchObject({ key: "turn-1004", sourceEndBeat: 1002.125, trimEndBeats: 5.375, widthPx: 10 });
  });

  it("matches the full tiling in overview, fractional zoom, both directions and FREE mode", () => {
    for (const tempoMatchingEnabled of [true, false]) {
      const varied = projectClip({
        ...long, tempoMatchingEnabled, anchorBeat: 320, bpm: 123.456,
        visualStartBeat: 1.25, visualEndBeat: 1025.125,
        loopLeadBeats: 318.75, loopTailBeats: 703.5, durationBeats: 1.625,
      }, ramp);
      for (const ppb of [0.6, 3.75, 26.5, 95.99]) {
        const all = clipLoopTurns(varied, ppb, ramp);
        const widthPx = 1024;
        const end = (varied.visualEndBeat - varied.visualStartBeat) * ppb;
        for (const fromPx of [-512, 0, 111.25, end / 2, end - 500, end / 5, end + 256]) {
          const visible = clipLoopTurns(varied, ppb, ramp, { fromPx, widthPx });
          expect(visible).toEqual(all.filter((t) => waveformWindow(t.widthPx, fromPx - t.offsetPx, widthPx)));
          for (const delta of [-VIEW_RENDER_STEP_PX, VIEW_RENDER_STEP_PX]) {
            const wanted = all.filter((t) => t.offsetPx < fromPx + delta + widthPx
              && t.offsetPx + t.widthPx > fromPx + delta);
            const keys = new Set(visible.map((t) => t.key));
            expect(wanted.every((t) => keys.has(t.key))).toBe(true);
          }
        }
      }
    }
  });

  it("projects only nearby turns when jumping deep into a long FREE clip", () => {
    let projections = 0;
    const clock = { ...ramp, beatAtSeconds(seconds: number) {
      projections++;
      return ramp.beatAtSeconds(seconds);
    } };
    const free = projectClip({ ...long, tempoMatchingEnabled: false, bpm: 100,
      visualEndBeat: 50000, loopTailBeats: 49999.5 }, ramp);
    const fromPx = (free.visualEndBeat - 512) * 80;
    const tiles = clipLoopTurns(free, 80, clock, { fromPx, widthPx: 1024 });
    expect(tiles.length).toBeGreaterThan(30);
    expect(projections).toBeLessThan(120);
    for (const t of tiles) {
      expect(clock.secondsAtBeat(t.projectEndBeat) - clock.secondsAtBeat(t.projectStartBeat)).toBeCloseTo(0.3, 8);
      expect(clipSourceBeat(free, t.projectStartBeat, clock)).toBeCloseTo(t.sourceStartBeat, 8);
    }
  });
});

describe("native-speed clip clock", () => {
  it("round-trips the beat-stepped Rust clock across a tempo ramp", () => {
    const clock = createTempoClock(120, [{ beat: 8, bpm: 180, clipId: 2 }]);
    expect(clock.secondsAtBeat(1)).toBe(0.5);
    expect(clock.secondsAtBeat(0.5)).toBe(0.25);
    for (const beat of [-1, 0, 0.75, 4.25, 8, 20]) expect(clock.beatAtSeconds(clock.secondsAtBeat(beat))).toBeCloseTo(beat, 10);
    const end = clipProjectBeat(clip, 24, clock);
    expect(clock.secondsAtBeat(end) - clock.secondsAtBeat(16)).toBeCloseTo(4.8, 10);
    expect(clipSourceBeat(clip, end, clock)).toBeCloseTo(24, 10);
  });

  it("keeps trims and minimum anchors in source time", () => {
    const clock = createTempoClock(120, []);
    const source = sourceClip(clip, clock);
    expect(source.visualEndBeat).toBeCloseTo(24);
    const trim = trimForEdge(source, "end", clipSourceBeat(clip, 23.2, clock), { limitStartBeat: 0, limitEndBeat: Infinity });
    expect(trim.trimEndBeats).toBeCloseTo(2);
    expect(projectClip(clipWithTrim(source, trim), clock).visualEndBeat).toBeCloseTo(23.2);
    expect(minimumClipAnchor({ ...clip, preRollBeats: 2 }, clock)).toBe(3);
  });

  it("moves free audio without changing its elapsed duration and projects each loop turn", () => {
    const clock = createTempoClock(120, [{ beat: 32, bpm: 180, clipId: 2 }]);
    const original = projectClip({ ...clip, visualEndBeat: 24 }, clock);
    const moved = clipAtAnchor(original, 40, clock);
    expect(clock.secondsAtBeat(moved.visualEndBeat) - clock.secondsAtBeat(moved.visualStartBeat)).toBeCloseTo(4.8);
    const looped = projectClip({ ...clip, looping: true, loopTailBeats: 8, visualEndBeat: 32 }, clock);
    const turns = clipLoopTurns(looped, 16, clock);
    expect(turns).toHaveLength(2);
    for (const turn of turns) expect(clock.secondsAtBeat(turn.projectEndBeat) - clock.secondsAtBeat(turn.projectStartBeat)).toBeCloseTo(4.8);
  });
});
