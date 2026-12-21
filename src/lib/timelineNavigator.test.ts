import { afterEach, expect, it, vi } from "vitest";
import { TimelineNavigator } from "./timelineNavigator";

function setup() {
  const frames = new Map<number, () => void>();
  let next = 0;
  const win = Object.assign(new EventTarget(), {
    requestAnimationFrame(callback: () => void) {
      frames.set(++next, callback);
      return next;
    },
    cancelAnimationFrame(id: number) { frames.delete(id); },
  });
  vi.stubGlobal("window", win);
  const frame = () => {
    const callbacks = [...frames.values()];
    frames.clear();
    callbacks.forEach((callback) => callback());
  };
  let captured: number | null = null;
  const target = {
    getBoundingClientRect: () => ({ left: 10, width: 100 } as DOMRect),
    setPointerCapture: (id: number) => { captured = id; },
    hasPointerCapture: (id: number) => captured === id,
    releasePointerCapture: () => { captured = null; },
  };
  const nav = new TimelineNavigator();
  const seek = vi.fn(async (_beat: number) => {});
  const start = (clientX: number, pointerId = 1, button = 0) =>
    nav.start({ clientX, pointerId, button, currentTarget: target }, 100, seek);
  const move = (clientX: number, pointerId = 1, buttons = 1) =>
    nav.move({ clientX, pointerId, buttons });
  const up = (clientX: number, pointerId = 1) => nav.release({ clientX, pointerId });
  const beats = () => seek.mock.calls.map(([beat]) => beat);
  const delay = () => {
    let finish!: () => void;
    seek.mockImplementationOnce(() => new Promise<void>((resolve) => { finish = resolve; }));
    return () => finish();
  };
  return { nav, win, frame, frames, target, seek, start, move, up, beats, delay };
}

afterEach(() => vi.unstubAllGlobals());

it("seeks on press, coalesces moves, and uses the release coordinate before the next frame", async () => {
  const { start, move, up, beats, frame, frames, target, nav } = setup();
  start(20);
  expect(target.hasPointerCapture(1)).toBe(true);
  expect(beats()).toEqual([10]);
  await Promise.resolve();
  for (let x = 21; x <= 60; x++) move(x);
  expect(frames.size).toBe(1);
  frame();
  expect(beats()).toEqual([10, 50]);
  await Promise.resolve();
  move(80);
  up(85);
  nav.interrupt({ pointerId: 1 }); // implicit lostpointercapture after pointerup
  expect(target.hasPointerCapture(1)).toBe(false);
  expect(frames.size).toBe(0);
  move(95);
  frame();
  expect(beats()).toEqual([10, 50, 75]);
});

it("keeps only the final position behind a slow seek, even if capture is then lost", async () => {
  const { nav, start, move, up, frame, beats, delay } = setup();
  const finish = delay();
  start(-5);
  move(40);
  frame();
  move(70);
  frame();
  up(150);
  nav.interrupt({ pointerId: 1 });
  expect(beats()).toEqual([0]);
  finish();
  await Promise.resolve();
  expect(beats()).toEqual([0, 100]);
});

it("a newer timeline click wins over an unsent release", async () => {
  const { nav, start, up, seek, delay, beats } = setup();
  const finish = delay();
  start(20);
  up(60);
  nav.click(75, seek);
  finish();
  await Promise.resolve();
  expect(beats()).toEqual([10, 75]);
});

it("drains the latest move after a slow seek without repeating it on release", async () => {
  const { start, move, up, frame, delay, beats } = setup();
  const finish = delay();
  start(20);
  move(35);
  frame();
  move(85);
  frame();
  expect(beats()).toEqual([10]);
  finish();
  await Promise.resolve();
  expect(beats()).toEqual([10, 75]);
  up(85);
  await Promise.resolve();
  expect(beats()).toEqual([10, 75]);
});

it("discards an unsent release if the panel unmounts before IPC returns", async () => {
  const { nav, start, up, delay, beats } = setup();
  const finish = delay();
  start(20);
  up(60);
  nav.cancel();
  finish();
  await Promise.resolve();
  expect(beats()).toEqual([10]);
});

it.each(["blur", "cancel", "lost capture", "no button", "unmount"])(
  "clears queued moves on %s, ignores the returning mouse and accepts a new click",
  async (reason) => {
    const { nav, win, start, move, up, frame, frames, target, delay, beats } = setup();
    const finish = delay();
    start(20);
    move(50);
    frame();
    move(80);
    if (reason === "blur") win.dispatchEvent(new Event("blur"));
    if (reason === "cancel") nav.interrupt({ pointerId: 1 });
    if (reason === "lost capture") {
      target.releasePointerCapture();
      nav.interrupt({ pointerId: 1 });
    }
    if (reason === "no button") move(90, 1, 0);
    if (reason === "unmount") nav.cancel();
    expect(target.hasPointerCapture(1)).toBe(false);
    expect(frames.size).toBe(0);
    move(100);
    up(100);
    frame();
    finish();
    await Promise.resolve();
    expect(beats()).toEqual([10]);
    start(35);
    up(35);
    await Promise.resolve();
    expect(beats()).toEqual([10, 25]);
  },
);

it("ignores other buttons and pointers, including a second pointer's release", async () => {
  const { nav, start, move, up, frame, target, beats } = setup();
  expect(start(85, 1, 2)).toBe(false);
  start(35);
  await Promise.resolve();
  expect(start(90, 2)).toBe(false);
  move(90, 2);
  up(90, 2);
  nav.interrupt({ pointerId: 2 });
  frame();
  expect(target.hasPointerCapture(1)).toBe(true);
  up(60);
  expect(beats()).toEqual([25, 50]);
});
