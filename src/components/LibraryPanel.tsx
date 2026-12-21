import { useEffect, useLayoutEffect, useMemo, useRef, useState, type PointerEvent as ReactPointerEvent } from "react";

import { formatDuration } from "../lib/formatDuration";
import { libraryDisplayName } from "../lib/libraryDisplayName";
import { filterLibrary } from "../lib/librarySearch";
import {
  sortLibraryTracks,
  type LibrarySort,
  type LibrarySortKey,
} from "../lib/librarySort";
import { pointerMovedEnoughToDrag } from "../lib/timelinePointerDrag";
import type { LibraryTrack } from "../library/types";
import { MiniPreview } from "./MiniPreview";
import { TransportGlyph } from "./TransportGlyph";

interface PointerDragCandidate {
  pointerId: number;
  trackId: number;
  startX: number;
  startY: number;
  dragging: boolean;
}

interface LibraryContextMenu {
  track: LibraryTrack;
  x: number;
  y: number;
}

const SORT_OPTIONS: Array<{ key: LibrarySortKey; label: string }> = [
  { key: "artist", label: "Artist" },
  { key: "title", label: "Track" },
  { key: "bpm", label: "BPM" },
  { key: "inUse", label: "In Use" },
];

interface LibraryPanelProps {
  tracks: LibraryTrack[];
  /** Le tri en cours, retenu d'une séance à l'autre. */
  sort: LibrarySort;
  onSortChange: (update: (current: LibrarySort) => LibrarySort) => void;
  libraryBusy: boolean;
  /**
   * Pourquoi les deux touches du haut sont éteintes, en une phrase.
   *
   * `libraryBusy` fond plusieurs empêchements en un seul booléen, dont la
   * lecture en cours. La touche portait « Importing… » pour tous : pendant un
   * mix, elle annonçait un import qui n'existait pas. Le libellé ne bouge plus,
   * et la raison — la vraie — passe par l'infobulle.
   */
  libraryBusyReason: string | null;
  analysisBusy: boolean;
  timelineAddBusy: boolean;
  /** Le rang de chaque morceau dans l'ordre où la timeline le fait entendre. */
  timelineTrackOrder: ReadonlyMap<number, number>;
  previewDisabled: boolean;
  previewingTrackId: number | null;
  activePreviewPath: string | null;
  isPreviewPlaying: boolean;
  previewFileName: string | null;
  previewDurationMs: number;
  previewPositionMs: number;
  message: string | null;
  /** Vrai pendant qu'un fichier venu du bureau survole la fenêtre. */
  fileDropActive: boolean;
  onAddFiles: () => void;
  onAddFolder: () => void;
  onEditGrid: (track: LibraryTrack) => void;
  onSetTempoMatching: (track: LibraryTrack, enabled: boolean) => void;
  onAddToTimeline: (track: LibraryTrack) => void;
  onTimelineDragMove: (trackId: number, clientX: number, clientY: number) => void;
  onTimelineDrop: (trackId: number, clientX: number, clientY: number) => void;
  onTimelineDragCancel: () => void;
  onPreview: (track: LibraryTrack) => void;
  onTogglePreview: () => void;
  onSeekPreview: (positionMs: number) => void;
  onRemove: (track: LibraryTrack) => void;
  /**
   * Tourne la grille d'un temps en avant ou en arrière.
   *
   * L'analyse pose parfois le premier temps sur le deux ou le trois de la
   * mesure : la grille est juste, elle est seulement tournée.
   */
  onShiftDownbeat: (track: LibraryTrack, beats: number) => void;
}

export function LibraryPanel({
  tracks,
  sort,
  onSortChange,
  libraryBusy,
  libraryBusyReason,
  analysisBusy,
  timelineAddBusy,
  timelineTrackOrder,
  previewDisabled,
  previewingTrackId,
  activePreviewPath,
  isPreviewPlaying,
  previewFileName,
  previewDurationMs,
  previewPositionMs,
  message,
  fileDropActive,
  onAddFiles,
  onAddFolder,
  onEditGrid,
  onSetTempoMatching,
  onAddToTimeline,
  onTimelineDragMove,
  onTimelineDrop,
  onTimelineDragCancel,
  onPreview,
  onTogglePreview,
  onSeekPreview,
  onRemove,
  onShiftDownbeat,
}: LibraryPanelProps) {
  const pointerDrag = useRef<PointerDragCandidate | null>(null);
  const suppressClickUntil = useRef(0);
  const contextMenuRef = useRef<HTMLDivElement | null>(null);
  /* Le tri est **détenu plus haut**, parce qu'il survit à la fermeture du
     programme. Ce panneau le montre et demande à en changer; il n'a aucune
     raison d'en être la source, et l'y garder aurait fait vivre l'état à un
     endroit et sa persistance à un autre. */
  const [contextMenu, setContextMenu] = useState<LibraryContextMenu | null>(null);
  const trackInUse = contextMenu !== null && timelineTrackOrder.has(contextMenu.track.id);
  useLayoutEffect(() => {
    if (!contextMenu || !contextMenuRef.current) return;
    const bounds = contextMenuRef.current.getBoundingClientRect();
    const x = Math.max(8, Math.min(contextMenu.x, window.innerWidth - bounds.width - 8));
    const y = Math.max(8, Math.min(contextMenu.y, window.innerHeight - bounds.height - 8));
    if (x !== contextMenu.x || y !== contextMenu.y) setContextMenu({ ...contextMenu, x, y });
  }, [contextMenu, trackInUse]);
  /**
   * La recherche par nom, et si sa boîte est ouverte.
   *
   * Rien n'en est retenu d'une session à l'autre : un filtre est un geste du
   * moment, et rouvrir le programme sur une bibliothèque amputée sans savoir
   * pourquoi serait la pire façon de rendre service.
   */
  const [searchOpen, setSearchOpen] = useState(false);
  const [search, setSearch] = useState("");
  const searchField = useRef<HTMLInputElement | null>(null);

  const sortedTracks = useMemo(
    () => sortLibraryTracks(tracks, timelineTrackOrder, sort),
    [sort, timelineTrackOrder, tracks],
  );
  /* Trier puis filtrer, et non l'inverse : le tri dépend de la place d'un
     morceau dans la timeline, pas de la recherche. */
  const visibleTracks = useMemo(
    () => (searchOpen ? filterLibrary(sortedTracks, search) : sortedTracks),
    [search, searchOpen, sortedTracks],
  );

  /** Ouvre la boîte et y met le curseur; la refermer efface ce qui reste. */
  const toggleSearch = () => {
    setSearchOpen((open) => {
      if (open) setSearch("");
      return !open;
    });
  };

  useEffect(() => {
    if (searchOpen) searchField.current?.focus();
  }, [searchOpen]);

  const selectSort = (key: LibrarySortKey) => {
    onSortChange((current) => {
      if (current.key === key) {
        return {
          key,
          direction: current.direction === "ascending" ? "descending" : "ascending",
        };
      }
      // « In Use » part dans l'ordre du mix : c'est ce qu'on vient y chercher.
      return { key, direction: "ascending" };
    });
  };

  useEffect(() => {
    const closeContextMenu = (event: MouseEvent) => {
      if (!contextMenuRef.current?.contains(event.target as Node)) {
        setContextMenu(null);
      }
    };
    const closeOnEscape = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        setContextMenu(null);
      }
    };
    window.addEventListener("click", closeContextMenu);
    window.addEventListener("keydown", closeOnEscape);
    return () => {
      window.removeEventListener("click", closeContextMenu);
      window.removeEventListener("keydown", closeOnEscape);
    };
  }, []);

  const startPointerDrag = (
    event: ReactPointerEvent<HTMLElement>,
    track: LibraryTrack,
  ) => {
    if (event.button !== 0 || timelineAddBusy || track.isMissing || track.bpm === null || track.firstBeatMs === null) {
      return;
    }
    pointerDrag.current = {
      pointerId: event.pointerId,
      trackId: track.id,
      startX: event.clientX,
      startY: event.clientY,
      dragging: false,
    };
    event.currentTarget.setPointerCapture(event.pointerId);
  };

  const movePointerDrag = (event: ReactPointerEvent<HTMLElement>) => {
    const candidate = pointerDrag.current;
    if (!candidate || candidate.pointerId !== event.pointerId) {
      return;
    }
    if (!candidate.dragging) {
      candidate.dragging = pointerMovedEnoughToDrag(
        candidate.startX,
        candidate.startY,
        event.clientX,
        event.clientY,
      );
    }
    if (candidate.dragging) {
      event.preventDefault();
      onTimelineDragMove(candidate.trackId, event.clientX, event.clientY);
    }
  };

  const finishPointerDrag = (event: ReactPointerEvent<HTMLElement>) => {
    const candidate = pointerDrag.current;
    if (!candidate || candidate.pointerId !== event.pointerId) {
      return;
    }
    pointerDrag.current = null;
    if (event.currentTarget.hasPointerCapture(event.pointerId)) {
      event.currentTarget.releasePointerCapture(event.pointerId);
    }
    if (candidate.dragging) {
      suppressClickUntil.current = performance.now() + 300;
      event.preventDefault();
      onTimelineDrop(candidate.trackId, event.clientX, event.clientY);
    }
  };

  const cancelPointerDrag = (event: ReactPointerEvent<HTMLElement>) => {
    const candidate = pointerDrag.current;
    if (!candidate || candidate.pointerId !== event.pointerId) {
      return;
    }
    pointerDrag.current = null;
    if (candidate.dragging) {
      onTimelineDragCancel();
    }
  };

  return (
    <section
      className={`library-panel${fileDropActive ? " library-panel--drop" : ""}`}
      aria-labelledby="library-title"
    >
      <div className="library-header">
        <div className="library-title-row">
          <h2 id="library-title">LIBRARY</h2>
          <span className="track-count">{tracks.length}</span>
          <div className="library-actions">
            <button
              className="secondary-button"
              type="button"
              onClick={onAddFolder}
              disabled={libraryBusy || analysisBusy}
              title={libraryBusyReason ?? undefined}
            >
              Add Folder
            </button>
            <button
              className="primary-button"
              type="button"
              onClick={onAddFiles}
              disabled={libraryBusy || analysisBusy}
              title={libraryBusyReason ?? "Add MP3, WAV or FLAC files"}
            >
              + AUDIO
            </button>
          </div>
        </div>
        <div className="library-header-controls">
          <div className="library-sort" role="group" aria-label="Sort library">
            <span>Sort</span>
            {SORT_OPTIONS.map((option) => {
              const isSelected = sort.key === option.key;
              return (
                <button
                  className={isSelected ? "is-selected" : undefined}
                  type="button"
                  key={option.key}
                  aria-pressed={isSelected}
                  onClick={() => selectSort(option.key)}
                  title={`Sort by ${option.label}${isSelected ? `, ${sort.direction}` : ""}`}
                >
                  {option.label}
                  {isSelected && <i aria-hidden="true">{sort.direction === "ascending" ? "↑" : "↓"}</i>}
                </button>
              );
            })}
            {/* La loupe ferme la rangée, après « In Use » : même plaque que les
                touches de tri, parce qu'elle appartient à la même question —
                comment on retrouve un morceau dans la liste. */}
            <button
              className={`library-search-btn${searchOpen ? " is-selected" : ""}`}
              type="button"
              aria-pressed={searchOpen}
              aria-label="Search the library by name"
              title="Filter the library by name"
              onClick={toggleSearch}
            >
              <TransportGlyph name="search" />
            </button>
          </div>
        </div>
        {searchOpen && (
          <div className="library-search">
            <input
              ref={searchField}
              type="text"
              value={search}
              placeholder="Filter by artist, title, file or folder"
              aria-label="Filter the library by name"
              onChange={(event) => setSearch(event.currentTarget.value)}
              /* Échap referme et efface : la sortie d'un filtre doit rendre la
                 liste entière, sans avoir à vider le champ soi-même. */
              onKeyDown={(event) => {
                if (event.key === "Escape") {
                  event.preventDefault();
                  toggleSearch();
                }
              }}
            />
            {search.length > 0 && (
              <button
                type="button"
                className="library-search-clear"
                aria-label="Clear the filter"
                title="Clear the filter"
                onClick={() => {
                  setSearch("");
                  searchField.current?.focus();
                }}
              >
                ×
              </button>
            )}
          </div>
        )}
      </div>

      <MiniPreview
        fileName={previewFileName}
        durationMs={previewDurationMs}
        positionMs={previewPositionMs}
        isPlaying={isPreviewPlaying}
        disabled={previewDisabled}
        onToggle={onTogglePreview}
        onSeek={onSeekPreview}
      />

      {message && <p className="library-message">{message}</p>}

      {tracks.length === 0 ? (
        <div className="library-empty">
          <span className="library-empty-icon" aria-hidden="true">♫</span>
          <div>
            <strong>Your library is empty</strong>
            <p>Add MP3, WAV or FLAC files, or select a music folder.</p>
          </div>
        </div>
      ) : visibleTracks.length === 0 ? (
        /* La bibliothèque n'est pas vide, c'est le filtre qui l'est — et le
           dire évite de croire qu'on a perdu ses morceaux. */
        <div className="library-empty">
          <span className="library-empty-icon" aria-hidden="true">♫</span>
          <div>
            <strong>Nothing matches “{search}”</strong>
            <p>{tracks.length} track{tracks.length > 1 ? "s" : ""} in the library.</p>
          </div>
        </div>
      ) : (
        <div className="library-table" role="table" aria-label="Audio Library">
          <div className="library-table-header" role="row">
            <span role="columnheader">Track</span>
          </div>

          {visibleTracks.map((track) => {
            const displayName = libraryDisplayName(track);
            const isInTimeline = timelineTrackOrder.has(track.id);
            const isActive = activePreviewPath === track.filePath;
            const isLoading = previewingTrackId === track.id;
            const previewTitle = isLoading
              ? "Loading Preview…"
              : isActive && isPreviewPlaying
                ? "Pause Preview"
                : isActive
                  ? "Resume Preview"
                  : "Preview";

            const bpmControl = track.analysisStatus === "analyzing" ? (
              <span className="analysis-running"><span aria-hidden="true" />Analyzing</span>
            ) : track.bpm ? (
              <button
                className={`bpm-value${track.isCorrected ? " bpm-value--manual" : ""}${track.tempoMatchingEnabled === false ? " bpm-value--free" : ""}`}
                type="button"
                disabled={libraryBusy || analysisBusy || track.isMissing}
                onClick={() => onEditGrid(track)}
                title={
                  /* La teinte bleue signale une valeur posée à la main;
                     l'infobulle dit alors ce qu'elle a remplacé et où revenir
                     en arrière. Sans le chiffre d'origine, « Restore Automatic »
                     demande de cliquer pour savoir ce qu'on restaure. */
                  track.isCorrected
                    ? `Beatgrid - ${track.beatCount} beats - First downbeat ${formatDuration(track.firstBeatMs ?? 0)} - Set by hand${
                        /* Le tempo détecté n'a d'intérêt que s'il diffère : sur
                           une piste dont seul le premier temps a bougé, le
                           répéter à l'identique ne dit rien. */
                        track.analyzedBpm && Math.abs(track.analyzedBpm - track.bpm) >= 0.005
                          ? `, detected ${track.analyzedBpm.toFixed(2)}`
                          : ""
                      } - Click to edit or restore`
                    : `Beatgrid - ${track.beatCount} beats - First downbeat ${formatDuration(track.firstBeatMs ?? 0)} - Click to edit`
                }
              >
                <strong>{track.bpm.toFixed(2)}</strong>
                {/* La mention dit aussi l'état : `EDIT` invite, `EDITED`
                    constate. La teinte se repère le long de la colonne, le mot
                    se lit sur une seule rangée — les deux signaux ne
                    s'adressent pas au même coup d'œil. */}
                <span className="bpm-edit-hint" aria-hidden="true">
                  {track.tempoMatchingEnabled === false ? "FREE" : track.isCorrected ? "EDITED" : "EDIT"}
                </span>
              </button>
            ) : (
              <button
                className="bpm-value bpm-value--uncertain"
                type="button"
                disabled={libraryBusy || analysisBusy || track.isMissing}
                onClick={() => onEditGrid(track)}
                title={track.analysisError ?? "Open Beatgrid to inspect or reanalyze this track"}
              >
                <strong>--</strong>
                <span className="bpm-edit-hint" aria-hidden="true">EDIT</span>
              </button>
            );

            return (
              <div
                className={`library-row${track.isMissing ? " library-row--missing" : ""}${isActive ? " library-row--active" : ""}${isInTimeline ? " library-row--in-use" : ""}`}
                role="row"
                key={track.id}
                onContextMenu={(event) => {
                  event.preventDefault();
                  setContextMenu({
                    track,
                    x: Math.min(event.clientX, window.innerWidth - 174),
                    y: Math.min(event.clientY, window.innerHeight - 48),
                  });
                }}
              >
                <div className="library-track-cell" role="cell">
                  <button
                    className="timeline-drag-handle"
                    type="button"
                    disabled={timelineAddBusy || track.isMissing || track.bpm === null || track.firstBeatMs === null}
                    onDragStart={(event) => event.preventDefault()}
                    onPointerDown={(event) => startPointerDrag(event, track)}
                    onPointerMove={movePointerDrag}
                    onPointerUp={finishPointerDrag}
                    onPointerCancel={cancelPointerDrag}
                    onClick={(event) => {
                      if (performance.now() < suppressClickUntil.current) {
                        event.preventDefault();
                        return;
                      }
                      onAddToTimeline(track);
                    }}
                    aria-label={`Add ${displayName} to the timeline`}
                    title="Drag to a track, or click to add at the playhead on the next free track"
                  >
                    +
                  </button>
                  <div className="library-track-details">
                    <div className="library-track-title-line">
                      {/* Le nom écoute le morceau. C'est le geste qu'on tente
                          en premier devant une liste de musique, et il ne
                          faisait rien. Une flèche le doublait dans sa propre
                          colonne, qui prenait la largeur du nom pour proposer
                          le même geste. */}
                      <strong
                        className="library-track-name"
                        role="button"
                        tabIndex={previewDisabled || isLoading || track.isMissing ? -1 : 0}
                        aria-disabled={previewDisabled || isLoading || track.isMissing}
                        title={`${previewTitle} · Drag onto a timeline clip to insert before or after`}
                        onDragStart={(event) => event.preventDefault()}
                        onPointerDown={(event) => startPointerDrag(event, track)}
                        onPointerMove={movePointerDrag}
                        onPointerUp={finishPointerDrag}
                        onPointerCancel={cancelPointerDrag}
                        onClick={() => {
                          if (performance.now() < suppressClickUntil.current) return;
                          if (previewDisabled || isLoading || track.isMissing) return;
                          onPreview(track);
                        }}
                        onKeyDown={(event) => {
                          if (event.key !== "Enter" && event.key !== " ") return;
                          event.preventDefault();
                          if (previewDisabled || isLoading || track.isMissing) return;
                          onPreview(track);
                        }}
                      >
                        {displayName}
                      </strong>
                      {bpmControl}
                    </div>
                    <span title={track.filePath}>{track.filePath}</span>
                  </div>
                </div>
              </div>
            );
          })}
        </div>
      )}
      {contextMenu && (
        <div
          ref={contextMenuRef}
          className="library-context-menu"
          role="menu"
          aria-label={`Actions for ${libraryDisplayName(contextMenu.track)}`}
          style={{ left: contextMenu.x, top: contextMenu.y }}
        >
          <button type="button" role="menuitem" disabled={libraryBusy || analysisBusy}
            onClick={() => {
              onSetTempoMatching(contextMenu.track, contextMenu.track.tempoMatchingEnabled === false);
              setContextMenu(null);
            }}>
            {contextMenu.track.tempoMatchingEnabled === false ? "Enable tempo matching" : "Disable tempo matching"}
          </button>
          {/* Le décalage d'abord : c'est le geste courant, et il ne détruit
              rien. Le retrait ferme la liste, séparé et en dernier. */}
          <button
            type="button"
            role="menuitem"
            disabled={libraryBusy || analysisBusy || contextMenu.track.firstBeatMs === null}
            title="The grid keeps its tempo; only the bar line moves"
            onClick={() => {
              setContextMenu(null);
              onShiftDownbeat(contextMenu.track, 1);
            }}
          >
            Shift downbeat +1 beat
          </button>
          <button
            type="button"
            role="menuitem"
            disabled={libraryBusy || analysisBusy || contextMenu.track.firstBeatMs === null}
            title="The grid keeps its tempo; only the bar line moves"
            onClick={() => {
              setContextMenu(null);
              onShiftDownbeat(contextMenu.track, -1);
            }}
          >
            Shift downbeat &minus;1 beat
          </button>
          <button
            type="button"
            role="menuitem"
            className="is-destructive"
            disabled={trackInUse || libraryBusy || analysisBusy || timelineAddBusy}
            title={trackInUse ? "Remove this track’s clips from the timeline first." : "Keep the audio file on disk"}
            onClick={() => {
              setContextMenu(null);
              onRemove(contextMenu.track);
            }}
          >
            {trackInUse ? "Remove Track — in timeline" : "Remove Track"}
          </button>
        </div>
      )}
    </section>
  );
}
