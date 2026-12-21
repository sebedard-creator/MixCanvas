import { describe, expect, it, vi } from "vitest";
import { BeatgridRequests, loadGridPreview, type GridOperation } from "./beatgridRequests";
import { appendDownbeatTap, estimateGridFromDownbeatTaps } from "./downbeatTap";
import { track } from "./libraryTrack.fixture";

function delayed<T>() {
  let resolve!: (value: T) => void;
  let reject!: (error: Error) => void;
  const promise = new Promise<T>((ok, fail) => { resolve = ok; reject = fail; });
  return { promise, resolve, reject };
}

const song = track(7, { bpm: 115, firstBeatMs: 300 });

describe.each([1, 0.5])("Beatgrid Editor at %s×", (speed) => {
  it("keeps Clear effective even before the first Tap 1 returns", async () => {
    const pending = vi.fn();
    const fields = new BeatgridRequests<GridOperation>(pending);
    const read = delayed<number>();
    const apply = vi.fn();
    const fail = vi.fn();
    const tap = fields.run(song, "tap", () => read.promise, apply, fail);
    fields.cancel();
    expect(pending.mock.calls).toEqual([["tap"], [null]]);
    read.resolve(2_000 * speed);
    await tap;
    expect(apply).not.toHaveBeenCalled();
    expect(fail).not.toHaveBeenCalled();
    expect(pending).toHaveBeenCalledTimes(2);
  });

  it("keeps the saved BPM and downbeat after Snap → Clear", async () => {
    const fields = new BeatgridRequests<GridOperation>(vi.fn());
    let taps: number[] = [];
    // Simulate the preview engine: at half speed four seconds elapse per
    // bar but its source clock still advances by only two seconds.
    const barMs = 2_000 / speed;
    for (let bar = 0; bar < 4; bar++) {
      await fields.run(song, "tap", async () => 500 + bar * barMs * speed, (time) => {
        taps = appendDownbeatTap(taps, time);
      }, vi.fn());
    }
    const estimate = estimateGridFromDownbeatTaps(taps)!;
    expect(estimate).toMatchObject({ bpm: 120, firstBeatMs: 500 });
    let grid = { bpm: estimate.bpm, firstBeatMs: estimate.firstBeatMs };
    const read = delayed<typeof grid>();
    const snap = fields.run(song, "snap", () => read.promise, (value) => { grid = value; }, vi.fn());
    fields.cancel();
    taps = [];
    grid = { bpm: song.bpm!, firstBeatMs: song.firstBeatMs! };
    read.resolve({ bpm: 119.98, firstBeatMs: 480 });
    await snap;
    expect(grid).toEqual({ bpm: 115, firstBeatMs: 300 });
    expect(taps).toEqual([]);
  });

  it("releases the preview on close without needing another load", async () => {
    const pending = vi.fn();
    const previews = new BeatgridRequests<"preview">(pending);
    const read = delayed<{ playbackSpeed: number }>();
    const show = vi.fn();
    const transport = vi.fn();
    const fail = vi.fn();
    const load = loadGridPreview(previews, song, () => read.promise, transport, show, vi.fn(), fail);
    previews.cancel();
    expect(pending.mock.calls).toEqual([["preview"], [null]]);
    read.resolve({ playbackSpeed: speed });
    await load;
    expect(show).not.toHaveBeenCalled();
    expect(transport).not.toHaveBeenCalled();
    expect(fail).not.toHaveBeenCalled();
  });

  it("ignores the pending transport reply after closing an already loaded preview", async () => {
    const pending = vi.fn();
    const previews = new BeatgridRequests<"preview">(pending);
    const transport = delayed<string>();
    const show = vi.fn();
    const publish = vi.fn();
    const load = loadGridPreview(
      previews, song, async (path) => ({ path, speed }), () => transport.promise, show, publish, vi.fn(),
    );
    await Promise.resolve();
    expect(show).toHaveBeenCalledExactlyOnceWith({ path: song.filePath, speed });
    previews.cancel();
    transport.resolve("paused");
    await load;
    expect(publish).not.toHaveBeenCalled();
    expect(pending.mock.calls).toEqual([["preview"], [null]]);
  });
});

it("a superseded Snap error cannot interrupt a newer tap or clear its busy state", async () => {
  const pending = vi.fn();
  const fields = new BeatgridRequests<GridOperation>(pending);
  const old = delayed<number>();
  const latest = delayed<number>();
  const apply = vi.fn();
  const fail = vi.fn();
  const snap = fields.run(song, "snap", () => old.promise, apply, fail);
  const tap = fields.run(song, "tap", () => latest.promise, apply, fail);
  old.reject(new Error("Outdated"));
  await snap;
  expect(pending.mock.calls).toEqual([["snap"], ["tap"]]);
  expect(fail).not.toHaveBeenCalled();
  latest.resolve(8_000);
  await tap;
  expect(apply).toHaveBeenCalledExactlyOnceWith(8_000);
  expect(pending).toHaveBeenLastCalledWith(null);
});

it.each([song, track(9), track(song.id, { filePath: "replacement.wav" })])(
  "opening $filePath protects the new preview from the previous one",
  async (next) => {
    const pending = vi.fn();
    const previews = new BeatgridRequests<"preview">(pending);
    const old = delayed<string>();
    const current = delayed<string>();
    const show = vi.fn();
    const publish = vi.fn();
    const fail = vi.fn();
    const first = loadGridPreview(previews, song, () => old.promise, async () => 1, show, publish, fail);
    previews.cancel();
    const second = loadGridPreview(previews, next, () => current.promise, async () => 2, show, publish, fail);
    current.resolve("new");
    await second;
    old.resolve("old");
    await first;
    expect(show).toHaveBeenCalledExactlyOnceWith("new");
    expect(publish).toHaveBeenCalledExactlyOnceWith(2);
    expect(fail).not.toHaveBeenCalled();
    expect(pending.mock.calls).toEqual([["preview"], [null], ["preview"], [null]]);
  },
);

it("reports a current failure once and releases the editor for a retry", async () => {
  const pending = vi.fn();
  const fields = new BeatgridRequests<GridOperation>(pending);
  const apply = vi.fn();
  const fail = vi.fn();
  const error = new Error("Cannot read the file");
  await fields.run(song, "snap", async () => { throw error; }, apply, fail);
  expect(fail).toHaveBeenCalledExactlyOnceWith(error);
  expect(pending).toHaveBeenLastCalledWith(null);
  await fields.run(song, "snap", async ({ id }) => id, apply, fail);
  expect(apply).toHaveBeenCalledExactlyOnceWith(song.id);
});

it("a late preview failure cannot release the next track's pending load", async () => {
  const pending = vi.fn();
  const previews = new BeatgridRequests<"preview">(pending);
  const old = delayed<string>();
  const current = delayed<string>();
  const fail = vi.fn();
  const show = vi.fn();
  const load = vi.fn().mockReturnValueOnce(old.promise).mockReturnValueOnce(current.promise);
  const previous = loadGridPreview(previews, song, load, vi.fn(), show, vi.fn(), fail);
  previews.cancel();
  const next = loadGridPreview(previews, track(8), load, async () => 1, show, vi.fn(), fail);
  old.reject(new Error("Cannot load"));
  await previous;
  expect(pending.mock.calls).toEqual([["preview"], [null], ["preview"]]);
  expect(fail).not.toHaveBeenCalled();
  current.resolve("ready");
  await next;
  expect(load.mock.calls).toEqual([[song.filePath], ["8.mp3"]]);
  expect(show).toHaveBeenCalledExactlyOnceWith("ready");
  expect(pending).toHaveBeenLastCalledWith(null);
});
