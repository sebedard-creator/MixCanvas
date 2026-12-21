type Seek = (beat: number) => Promise<void>;
type Position = Pick<PointerEvent, "pointerId" | "clientX">;
type Target = Pick<HTMLElement, "getBoundingClientRect" | "setPointerCapture" | "hasPointerCapture" | "releasePointerCapture">;

/** One seek in flight. A new gesture or timeline click supersedes any unsent position. */
export class TimelineNavigator {
  private drag: {
    target: Target;
    pointerId: number;
    beatAt: (x: number) => number;
    seek: Seek;
    lastSent?: number;
  } | null = null;
  private frame: number | null = null;
  private pending: { beat: number; seek: Seek } | null = null;
  private sending = false;

  start(event: Position & { button: number; currentTarget: Target }, totalBeats: number, seek: Seek) {
    if (event.button !== 0 || this.drag) return false;
    const { currentTarget: target, pointerId, clientX } = event;
    const { left, width } = target.getBoundingClientRect();
    if (width <= 0) return false;
    try {
      target.setPointerCapture(pointerId);
    } catch {
      // The pointer may already have gone away before the event was handled.
      return false;
    }
    const beatAt = (x: number) => Math.max(0, Math.min(1, (x - left) / width)) * totalBeats;
    this.drag = { target, pointerId, beatAt, seek };
    window.addEventListener("blur", this.cancel);
    this.pending = { beat: beatAt(clientX), seek };
    this.flush();
    return true;
  }

  move = (event: Position & { buttons: number }) => {
    const drag = this.drag;
    if (!drag || event.pointerId !== drag.pointerId) return;
    if (!(event.buttons & 1)) return this.cancel();
    this.pending = { beat: drag.beatAt(event.clientX), seek: drag.seek };
    if (this.frame === null) {
      this.frame = window.requestAnimationFrame(() => {
        this.frame = null;
        this.flush();
      });
    }
  };

  release = (event: Position) => {
    const drag = this.drag;
    if (!drag || event.pointerId !== drag.pointerId) return;
    const beat = drag.beatAt(event.clientX);
    this.cancel();
    if (beat !== drag.lastSent) {
      this.pending = { beat, seek: drag.seek };
      this.flush();
    }
  };

  interrupt = (event: Pick<PointerEvent, "pointerId">) => {
    if (event.pointerId === this.drag?.pointerId) this.cancel();
  };

  cancel = () => {
    const drag = this.drag;
    this.drag = null;
    this.pending = null;
    if (this.frame !== null) window.cancelAnimationFrame(this.frame);
    this.frame = null;
    if (!drag) return;
    window.removeEventListener("blur", this.cancel);
    if (drag.target.hasPointerCapture(drag.pointerId)) {
      drag.target.releasePointerCapture(drag.pointerId);
    }
  };

  click(beat: number, seek: Seek) {
    this.cancel();
    this.pending = { beat, seek };
    this.flush();
  }

  private flush() {
    if (this.sending || this.frame !== null || !this.pending) return;
    const { beat, seek } = this.pending;
    this.pending = null;
    if (this.drag?.lastSent === beat) return;
    if (this.drag) this.drag.lastSent = beat;
    this.sending = true;
    // App reports transport errors; always free the slot for the latest position.
    const done = () => {
      this.sending = false;
      this.flush();
    };
    void seek(beat).then(done, done);
  }
}
