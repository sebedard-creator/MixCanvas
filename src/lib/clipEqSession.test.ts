import { afterEach, beforeEach, expect, it, vi } from "vitest";
import type { ClipEqSettings, TimelineClip, TimelineSnapshot } from "../timeline/types";
import { sanitizeClipEq } from "./clipEq";
import { applyClipEqSession, ClipEqSession, finalClipEq } from "./clipEqSession";
import { UndoRedoHistory } from "./undoRedo";

const eq = (gainDb: number) => sanitizeClipEq({ gainDb });

function deferred() {
  let resolve!: (settings: ClipEqSettings) => void;
  let reject!: (error: Error) => void;
  const promise = new Promise<ClipEqSettings>((ok, fail) => { resolve = ok; reject = fail; });
  return { promise, resolve, reject };
}

function setup() {
  const save = vi.fn(async (settings: ClipEqSettings) => settings);
  const finish = vi.fn();
  const report = vi.fn();
  const session = new ClipEqSession(undefined, save, finish, report);
  return { session, save, finish, report };
}

beforeEach(() => { vi.useFakeTimers(); });
afterEach(() => { vi.useRealTimers(); });

it("flushes immediately before 200 ms, even on a double close or a late React effect", async () => {
  const { session, save, finish } = setup();
  session.schedule(eq(2));
  vi.advanceTimersByTime(199);
  expect(save).not.toHaveBeenCalled();
  const close = session.close(eq(-4.5));
  expect(save).toHaveBeenCalledWith(eq(-4.5));
  expect(finish).not.toHaveBeenCalled();
  session.schedule(eq(2));
  await Promise.all([close, session.close(eq(2))]);
  await vi.runAllTimersAsync();
  expect(save).toHaveBeenCalledTimes(1);
  expect(finish).toHaveBeenCalledExactlyOnceWith(eq(-4.5));
});

it("accepts a typed gain without waiting for blur, ignoring invalid text", () => {
  expect(finalClipEq(eq(2), "−4,5 dB")).toEqual(eq(-4.5));
  expect(finalClipEq(eq(2), "-")).toEqual(eq(2));
  expect(finalClipEq(eq(-3), null)).toEqual(eq(-3));
});

it("does not save or push history on mount, StrictMode replay, or a cancelled drag", async () => {
  const { session, save, finish } = setup();
  session.schedule(eq(0));
  session.cancelPending();
  session.schedule(eq(0));
  await vi.advanceTimersByTimeAsync(250);
  session.schedule(eq(2));
  session.schedule(eq(0));
  await session.close(eq(0));
  await vi.runAllTimersAsync();
  expect(save).not.toHaveBeenCalled();
  expect(finish).toHaveBeenCalledExactlyOnceWith(null);
});

it("lets the last live write finish without sending it again on close", async () => {
  const { session, save, finish } = setup();
  const slow = deferred();
  save.mockReturnValueOnce(slow.promise);
  session.schedule(eq(3));
  vi.advanceTimersByTime(200);
  const closing = session.close(eq(3));
  expect(finish).not.toHaveBeenCalled();
  slow.resolve(eq(3));
  await closing;
  expect(save).toHaveBeenCalledTimes(1);
  expect(finish).toHaveBeenCalledExactlyOnceWith(eq(3));
});

it("serializes slow commands and skips superseded intermediate values", async () => {
  const { session, save, finish } = setup();
  const slow = deferred();
  const last = deferred();
  save.mockReturnValueOnce(slow.promise).mockReturnValueOnce(last.promise);
  for (const value of [1, 2, 3]) {
    session.schedule(eq(value));
    vi.advanceTimersByTime(250);
  }
  const closing = session.close(eq(4));
  expect(save).toHaveBeenCalledExactlyOnceWith(eq(1));
  slow.resolve(eq(1));
  await vi.runAllTimersAsync();
  expect(save.mock.calls).toEqual([[eq(1)], [eq(4)]]);
  expect(finish).not.toHaveBeenCalled();
  last.resolve(eq(4));
  await closing;
  expect(finish).toHaveBeenCalledExactlyOnceWith(eq(4));
});

it("continues previewing while open and leaves Undo alone on return to the original EQ", async () => {
  const { session, save, finish } = setup();
  const slow = deferred();
  save.mockReturnValueOnce(slow.promise);
  for (const value of [1, 2, 3]) {
    session.schedule(eq(value));
    vi.advanceTimersByTime(250);
  }
  slow.resolve(eq(1));
  await vi.runAllTimersAsync();
  expect(save.mock.calls).toEqual([[eq(1)], [eq(3)]]);
  await session.close(eq(0));
  expect(save).toHaveBeenLastCalledWith(eq(0));
  expect(finish).toHaveBeenCalledExactlyOnceWith(null);
});

it("keeps a rejected last edit open, then allows one explicit retry", async () => {
  const { session, save, finish, report } = setup();
  const slow = deferred();
  save.mockReturnValueOnce(slow.promise);
  session.schedule(eq(5));
  vi.advanceTimersByTime(200);
  const closing = session.close(eq(5));
  const error = new Error("Database busy");
  slow.reject(error);
  await closing;
  expect(finish).not.toHaveBeenCalled();
  expect(report).toHaveBeenCalledExactlyOnceWith(error);
  expect(save).toHaveBeenCalledTimes(1);
  await session.close(eq(5));
  expect(save).toHaveBeenCalledTimes(2);
  expect(finish).toHaveBeenCalledExactlyOnceWith(eq(5));
});

it("still sends the final settings if a stale preview fails", async () => {
  const { session, save, finish, report } = setup();
  const slow = deferred();
  save.mockReturnValueOnce(slow.promise);
  session.schedule(eq(-1));
  vi.advanceTimersByTime(200);
  const closing = session.close(eq(-6));
  slow.reject(new Error("Busy"));
  await closing;
  expect(report).not.toHaveBeenCalled();
  expect(save.mock.calls).toEqual([[eq(-1)], [eq(-6)]]);
  expect(finish).toHaveBeenCalledExactlyOnceWith(eq(-6));
});

it("discard drops only unsaved changes, retaining the last accepted edit", async () => {
  const { session, save, finish, report } = setup();
  session.schedule(eq(-1));
  await vi.advanceTimersByTimeAsync(200);
  save.mockRejectedValueOnce(new Error("Busy"));
  await session.close(eq(-6));
  expect(report).toHaveBeenCalledOnce();
  expect(finish).not.toHaveBeenCalled();
  await session.close(null);
  expect(finish).toHaveBeenCalledExactlyOnceWith(eq(-1));
  expect(save).toHaveBeenCalledTimes(2);
});

it("reopens with the accepted EQ and undoes the whole session in one step", async () => {
  const original = { id: 7, libraryTrackId: 12, fileName: "tone.wav" } as TimelineClip;
  const other = { id: 8, libraryTrackId: 12 } as TimelineClip;
  const history = new UndoRedoHistory<TimelineSnapshot>();
  // A background refresh delivered an intermediate EQ and a new waveform.
  const refreshed = { ...original, eqSettings: eq(2), waveform: { leftMax: [0.75] } };
  let current = { clips: [refreshed, other] } as TimelineSnapshot;
  const session = new ClipEqSession(original.eqSettings, async (settings) => settings, (changed) => {
    const next = applyClipEqSession(current, original, changed)!;
    history.push(next.previous);
    current = next.snapshot;
  }, vi.fn());
  session.schedule(eq(2));
  await vi.advanceTimersByTimeAsync(200);
  session.schedule(eq(4));
  await vi.advanceTimersByTimeAsync(200);
  await session.close(eq(-4.5));
  expect(current.clips[0].eqSettings).toEqual(eq(-4.5));
  expect(current.clips[1]).toBe(other);
  const undone = history.undo(current)!;
  expect(undone.clips[0].eqSettings).toBeUndefined();
  expect(undone.clips[0].waveform).toBe(refreshed.waveform);
  expect(history.canUndo).toBe(false);
  expect(history.redo(undone)).toEqual(current);
});
