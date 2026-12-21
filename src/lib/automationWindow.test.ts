import { describe, expect, it } from "vitest";

import { indexAutomation, nodesAcross, visibleBeatRange } from "./automationWindow";
import { minimumTimelineZoom, timelineContentLayout, timelineOriginPx, VIEW_RENDER_STEP_PX } from "./timelineZoom";

const nodes = [0, 4, 8, 12, 16, 20, 24].map((beat) => ({ beat }));

describe("indexAutomation", () => {
  it("groups references without changing the manual controls, source order or equal-beat edges", () => {
    const source = Object.freeze([4, null, 4, 0, 4, null, 0].map((drawGroupId, id) =>
      Object.freeze({ drawGroupId, id, beat: [12, 30, 6, 18, 6, 20, 2][id] })));
    const index = indexAutomation(source);
    expect(index.manual.map((point) => point.id)).toEqual([1, 5]);
    expect(index.byDraw.get(4)?.map((point) => point.id)).toEqual([2, 4, 0]);
    expect(index.byDraw.get(0)?.[0]).toBe(source[6]);
    expect(index.byDraw.get(0)?.[1]).toBe(source[3]);
    const edited = indexAutomation(source.filter((point) => point.drawGroupId !== 4));
    expect(edited.byDraw.has(4)).toBe(false);
    expect(edited.manual).toEqual(index.manual);
  });
});

describe("nodesAcross", () => {
  it("keeps the same side of coincident nodes and a zero-width window", () => {
    const points = [0, 4, 4, 8, 8, 12].map((beat, id) => ({ beat, id }));
    expect(nodesAcross(points, 4, 8)).toEqual([points[2], points[3]]);
    expect(nodesAcross(points, 4, 4)).toEqual([points[2]]);
    expect(nodesAcross(points, 5, 5)).toEqual([points[2], points[3]]);
  });
  it("keeps one node on each side of the window", () => {
    const kept = nodesAcross(nodes, 9, 15);

    // 8 et 16 sont hors champ, mais ce sont eux qui donnent la pente des
    // segments qui entrent et qui sortent : les couper deplacerait la ligne.
    expect(kept.map((node) => node.beat)).toEqual([8, 12, 16]);
  });

  it("gives back everything when the window covers the whole mix", () => {
    expect(nodesAcross(nodes, -100, 100)).toBe(nodes);
  });

  it("keeps the neighbour alone when the window sits past the last node", () => {
    expect(nodesAcross(nodes, 40, 60).map((node) => node.beat)).toEqual([24]);
  });

  it("keeps the neighbour alone when the window sits before the first node", () => {
    expect(nodesAcross(nodes, -20, -10).map((node) => node.beat)).toEqual([0]);
  });

  it("has nothing to cut from an empty curve", () => {
    expect(nodesAcross([], 0, 10)).toEqual([]);
  });

  it("refuses to cut on a window it cannot trust", () => {
    // Une largeur nulle ou un zoom pas encore mesure ne doit pas faire
    // disparaitre la courbe : mieux vaut tout tracer que tracer faux.
    expect(nodesAcross(nodes, Number.NaN, 10)).toBe(nodes);
    expect(nodesAcross(nodes, 20, 5)).toBe(nodes);
  });

  it("still spans the window when a node sits exactly on each edge", () => {
    const kept = nodesAcross(nodes, 8, 16);
    expect(kept[0].beat).toBeLessThanOrEqual(8);
    expect(kept[kept.length - 1].beat).toBeGreaterThanOrEqual(16);
  });
});

describe("visibleBeatRange", () => {
  it("retains Draw groups at both ends when all 1,000 beats fit the viewport", () => {
    const zoom = minimumTimelineZoom(1_000, 1_000);
    const draws = [{ startBeat: 50, endBeat: 90 }, { startBeat: 910, endBeat: 950 }];
    for (const position of [100, 500, 900]) {
      const layout = timelineContentLayout(position, zoom, 1_000 * zoom, 1_000);
      const fromPx = -timelineOriginPx(layout);
      const { fromBeat, toBeat } = visibleBeatRange(fromPx, zoom, 1_000, VIEW_RENDER_STEP_PX);
      expect(draws.filter(d => d.endBeat >= fromBeat && d.startBeat <= toBeat)).toEqual(draws);
      expect(nodesAcross(nodes, fromBeat, toBeat)).toBe(nodes);
    }
  });

  it("centres the window on the view and adds the margin", () => {
    const layout = timelineContentLayout(100, 10, 4_000, 900);
    const { fromBeat, toBeat } = visibleBeatRange(-timelineOriginPx(layout), 10, 900, 200);

    // 450 px de demi-fenetre plus 200 px de marge, a dix pixels le beat.
    expect(fromBeat).toBeCloseTo(100 - 65, 6);
    expect(toBeat).toBeCloseTo(100 + 65, 6);
  });

  it("gives up rather than guess before the panel has been measured", () => {
    const { fromBeat, toBeat } = visibleBeatRange(100, 0, 0, 200);
    expect(fromBeat).toBe(Number.NEGATIVE_INFINITY);
    expect(toBeat).toBe(Number.POSITIVE_INFINITY);
  });
});
