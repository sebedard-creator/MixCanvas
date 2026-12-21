import type { ClipEqSettings, TimelineClip, TimelineSnapshot } from "../timeline/types";
import { parseClipEqGainDb, sanitizeClipEq } from "./clipEq";

export function finalClipEq(settings: ClipEqSettings, gainDraft: string | null): ClipEqSettings {
  const gain = gainDraft === null ? null : parseClipEqGainDb(gainDraft);
  return sanitizeClipEq({ ...settings, gainDb: gain ?? settings.gainDb });
}

function sameEq(a: ClipEqSettings, b: ClipEqSettings): boolean {
  // Both sides have been normalized, including fields missing from old projects.
  return (Object.keys(a) as (keyof ClipEqSettings)[]).every((key) => a[key] === b[key]);
}

export function applyClipEqSession(current: TimelineSnapshot, opened: TimelineClip, changed: ClipEqSettings | null) {
  const clip = current.clips.find((c) => c.id === opened.id && c.libraryTrackId === opened.libraryTrackId);
  if (!clip || (!changed && sameEq(sanitizeClipEq(clip.eqSettings), sanitizeClipEq(opened.eqSettings)))) {
    return null;
  }
  const withEq = (eqSettings: ClipEqSettings | undefined) => ({
    ...current,
    clips: current.clips.map((c) => c === clip ? { ...c, eqSettings } : c),
  });
  const previous = withEq(opened.eqSettings);
  return { previous, snapshot: changed ? withEq(changed) : previous };
}

/** One modal, one outstanding command, at most one pending replacement. */
export class ClipEqSession {
  private readonly initial: ClipEqSettings;
  private saved: ClipEqSettings;
  private timer?: ReturnType<typeof setTimeout>;
  private active?: { settings: ClipEqSettings; done: Promise<void> };
  private pending?: ClipEqSettings;
  private closing = false;

  constructor(
    original: ClipEqSettings | undefined,
    private readonly save: (settings: ClipEqSettings) => Promise<ClipEqSettings>,
    private readonly finish: (changed: ClipEqSettings | null) => void,
    private readonly report: (error: unknown) => void,
  ) {
    this.initial = this.saved = sanitizeClipEq(original);
  }

  cancelPending() {
    clearTimeout(this.timer);
    this.pending = undefined;
  }

  schedule(settings: ClipEqSettings) {
    if (this.closing) return;
    this.cancelPending();
    const next = sanitizeClipEq(settings);
    if (sameEq(next, this.active?.settings ?? this.saved)) return;
    this.timer = setTimeout(() => {
      if (this.active) this.pending = next;
      else this.preview(next);
    }, 200);
  }

  private write(settings: ClipEqSettings): Promise<void> {
    if (sameEq(settings, this.saved)) return Promise.resolve();
    const done = this.save(settings).then((accepted) => {
      this.saved = sanitizeClipEq(accepted);
    }).finally(() => {
      this.active = undefined;
    });
    this.active = { settings, done };
    return done;
  }

  private preview(settings: ClipEqSettings) {
    void this.write(settings).catch((error) => {
      if (!this.closing && !this.pending) this.report(error);
    }).then(() => {
      if (!this.pending) return;
      const next = this.pending;
      this.pending = undefined;
      this.preview(next);
    });
  }

  // null means explicitly discard the unsaved part after a failed write.
  async close(settings: ClipEqSettings | null) {
    if (this.closing) return;
    this.closing = true;
    this.cancelPending();
    const current = this.active;
    try {
      if (current) {
        try {
          await current.done;
        } catch (error) {
          // An older, superseded failure must not drop a newer final edit.
          if (settings && sameEq(current.settings, settings)) throw error;
        }
      }
      if (settings) await this.write(settings);
      this.finish(sameEq(this.saved, this.initial) ? null : this.saved);
    } catch (error) {
      this.closing = false;
      this.report(error);
    }
  }
}
