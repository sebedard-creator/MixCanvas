import { describe, expect, it } from "vitest";
import { UNDO_HISTORY_LIMIT, UndoRedoHistory } from "./undoRedo";

describe("UndoRedoHistory", () => {
  it("keeps a committed restore undoable when only playback failed", async () => {
    const history = new UndoRedoHistory<string>();
    history.push("audible");
    const result = await history.restore("undo", "muted", async (snapshot) => ({
      snapshot, playbackError: "Missing audio", transport: { status: "paused" },
    }));
    expect(result?.snapshot).toBe("audible");
    expect(result?.playbackError).toBe("Missing audio");
    expect(history.redo("audible")).toBe("muted");
    expect(history.undo("muted")).toBe("audible");
  });

  it("does not spend an Undo or Redo step on a rejected restore", async () => {
    const history = new UndoRedoHistory<string>();
    history.push("A");
    const fail = async () => { throw new Error("restore refused"); };
    await expect(history.restore("undo", "B", fail)).rejects.toThrow("restore refused");
    expect([history.undoCount, history.redoCount]).toEqual([1, 0]);
    expect(await history.restore("undo", "B", async (state) => {
      expect([history.undoCount, history.redoCount]).toEqual([1, 0]);
      return state;
    })).toBe("A");
    await expect(history.restore("redo", "A", fail)).rejects.toThrow("restore refused");
    expect([history.undoCount, history.redoCount]).toEqual([0, 1]);
    expect(await history.restore("redo", "A", async (state) => state)).toBe("B");
  });

  it("previews removal without changing history, then keeps each uninterrupted branch", () => {
    const history = new UndoRedoHistory<string>();
    for (const state of ["start", "song-B", "mix1", "now", "mix2", "song-B-later"]) {
      history.push(state);
    }
    history.undo("last");
    history.undo("song-B-later");
    history.undo("mix2");
    const refersToB = (state: string) => state.startsWith("song-B");
    const discarded = history.affectedBy(refersToB);
    expect(discarded).toEqual(["song-B", "start", "song-B-later", "last"]);
    expect([history.undoCount, history.redoCount]).toEqual([3, 3]);
    expect(history.invalidate(refersToB)).toEqual(discarded);
    expect(history.invalidate(() => false)).toEqual([]);
    expect([...history.entries()]).toEqual(["mix1", "mix2"]);
    expect(history.undo("now")).toBe("mix1");
    expect(history.undo("mix1")).toBeNull();
    expect(history.redo("mix1")).toBe("now");
    expect(history.redo("now")).toBe("mix2");
    expect(history.redo("mix2")).toBeNull();
  });

  it("reports only discarded states when the limit is reached or a new branch is started", () => {
    const history = new UndoRedoHistory<string>(2);
    expect(history.push("A")).toEqual([]);
    history.push("B");
    expect(history.push("C")).toEqual(["A"]);
    expect(history.undo("D")).toBe("C");
    expect([...history.entries()]).toEqual(["B", "D"]);
    expect(history.push("C")).toEqual(["D"]);
    expect([...history.entries()]).toEqual(["C", "B"]);
  });

  it("restores the state recorded before an edit, then replays it", () => {
    const history = new UndoRedoHistory<string>();
    expect(history.canUndo).toBe(false);
    expect(history.undo("A")).toBeNull();

    history.push("A");
    expect(history.canUndo).toBe(true);

    expect(history.undo("B")).toBe("A");
    expect(history.canUndo).toBe(false);
    expect(history.canRedo).toBe(true);

    expect(history.redo("A")).toBe("B");
    expect(history.canRedo).toBe(false);
    expect(history.canUndo).toBe(true);
  });

  it("walks back several steps without repeating the state it left", () => {
    const history = new UndoRedoHistory<string>();
    history.push("A");
    history.push("B");
    history.push("C");

    expect(history.undo("D")).toBe("C");
    expect(history.undo("C")).toBe("B");
    expect(history.undo("B")).toBe("A");
    expect(history.undo("A")).toBeNull();

    expect(history.redoCount).toBe(3);
    expect(history.redo("A")).toBe("B");
    expect(history.redo("B")).toBe("C");
    expect(history.redo("C")).toBe("D");
  });

  it("drops the redo branch as soon as a new edit is recorded", () => {
    const history = new UndoRedoHistory<string>();
    history.push("A");
    history.undo("B");
    expect(history.canRedo).toBe(true);

    history.push("A");
    expect(history.canRedo).toBe(false);
    expect(history.redo("X")).toBeNull();
  });

  it("keeps at most the configured number of steps", () => {
    const history = new UndoRedoHistory<number>();
    for (let index = 0; index < UNDO_HISTORY_LIMIT + 25; index += 1) {
      history.push(index);
    }
    expect(history.undoCount).toBe(UNDO_HISTORY_LIMIT);
    // The oldest steps are the ones dropped: the newest push is undone first.
    expect(history.undo(-1)).toBe(UNDO_HISTORY_LIMIT + 24);
  });

  /* Ce que l'application en fait : retirer les waveforms des clips avant de
     les empiler. Le crochet doit valoir aux **trois** entrées, sinon la moitié
     des états gardés resteraient lourds sans que rien ne le signale. */
  it("keeps only what the store hook returns, at every entrance", () => {
    const seen: string[] = [];
    const history = new UndoRedoHistory<{ tag: string; heavy: number[] | null }>(
      50,
      (state) => {
        seen.push(state.tag);
        return { ...state, heavy: null };
      },
    );

    history.push({ tag: "pushed", heavy: [1, 2, 3] });
    // `undo` bascule l'état courant vers la pile redo : deuxième entrée.
    const undone = history.undo({ tag: "undone", heavy: [4, 5, 6] });
    // `redo` le rebascule vers la pile undo : troisième entrée.
    const redone = history.redo({ tag: "redone", heavy: [7, 8, 9] });

    expect(undone).toEqual({ tag: "pushed", heavy: null });
    expect(redone).toEqual({ tag: "undone", heavy: null });
    expect(seen).toEqual(["pushed", "undone", "redone"]);
  });

  it("leaves states untouched when no hook is given", () => {
    const history = new UndoRedoHistory<{ heavy: number[] }>();
    const state = { heavy: [1, 2, 3] };
    history.push(state);
    expect(history.undo({ heavy: [] })).toBe(state);
  });

  it("clears both branches", () => {
    const history = new UndoRedoHistory<string>();
    history.push("A");
    history.undo("B");
    history.clear();
    expect(history.canUndo).toBe(false);
    expect(history.canRedo).toBe(false);
  });
});
