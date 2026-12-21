import type { LibraryTrack } from "../library/types";

type Track = Pick<LibraryTrack, "id" | "filePath">;
export type GridOperation = "tap" | "snap";

/**
 * One owner per resource: the grid fields, or the editor's paused preview.
 * A fresh ticket is a generation even if the same file is opened again.
 * Abandoning a request releases its UI immediately, not when IPC settles.
 */
export class BeatgridRequests<Kind extends GridOperation | "preview"> {
  private current: { id: number; filePath: string; kind: Kind } | null = null;

  constructor(private readonly setPending: (kind: Kind | null) => void) {}

  cancel() {
    if (!this.current) return;
    this.current = null;
    this.setPending(null);
  }

  async run<T>(
    track: Track,
    kind: Kind,
    read: (source: Track, isCurrent: () => boolean) => Promise<T>,
    apply: (result: T) => void,
    fail: (error: unknown) => void,
  ) {
    const ticket = { id: track.id, filePath: track.filePath, kind };
    this.current = ticket;
    this.setPending(kind);
    const isCurrent = () => this.current === ticket;
    try {
      const result = await read(ticket, isCurrent);
      if (isCurrent()) apply(result);
    } catch (error) {
      if (isCurrent()) fail(error);
    } finally {
      if (isCurrent()) this.cancel();
    }
  }
}

/** A load can be abandoned before the preview or the transport read returns. */
export function loadGridPreview<P, T>(
  requests: BeatgridRequests<"preview">,
  track: Track,
  load: (path: string) => Promise<P>,
  readTransport: () => Promise<T>,
  showPreview: (preview: P) => void,
  publishTransport: (transport: T) => void,
  fail: (error: unknown) => void,
) {
  return requests.run(track, "preview", async ({ filePath }, isCurrent) => {
    const snapshot = await load(filePath);
    if (!isCurrent()) return null;
    showPreview(snapshot);
    return readTransport();
  }, (transport) => {
    if (transport !== null) publishTransport(transport);
  }, fail);
}
