# Changelog

Notable changes to MixCanvas, newest first.

Compatibility changes are documented for each release, including which older
versions can open saved projects and upgraded libraries.

Entries are written for the person using the program, not for the person who
wrote it. What changed, and what it means when you sit down to build a mix.

---

## 1.9.6 — 2026-12-21

[Release notes](release-notes/1.9.6.md) · [Windows download](https://github.com/sebedard-creator/MixCanvas/releases/tag/v1.9.6)

**Before upgrading:** back up **MixCanvas Files** and your projects.
Version 1.9.6 upgrades the Library to schema 42. Older versions cannot
open that Library. Regular SAVE keeps formats 2 and 3. PACK uses format 4
and requires 1.9.6 or later.

### December 21 — Playback, performance, editing and projects

- The stereo meters now show playback levels **after LIMIT**. A new amber
  **GR** light shows gain reduction. Red **OL** still warns when a peak
  exceeds the ceiling even after limiting. Playback sound and Bounce Mix
  processing are unchanged.

- Fixed a tiny rounding difference at an audio sample boundary after
  splitting a clip. A new four-track reference mix checks stereo WAV
  output through duplication, splitting, Undo/Redo, SAVE, LOAD and PACK.
  The timeline and audio engine also share timing checks for tempo
  ramps, FREE clips and partial loops.

- **PACK** copies the project, entire Library, stems and baked clips into
  an empty folder. Move the whole folder to another Windows PC and LOAD
  `Project.mixcanvas`. If the Audio folder is elsewhere, you can locate it
  and MixCanvas checks each file before changing sessions. Packed copies
  use format 4 and require 1.9.6 or later. Ordinary SAVE keeps formats
  2 and 3 and cannot overwrite a packed project.

- Zooming and scrolling through long loops now builds waveforms only for
  repeats in or near the viewport. Volume and pan Draws reuse their sorted
  points as the view moves. Waveform detail and audio automation are unchanged.

- Folder imports no longer hold up the transport while scanning files
  and reading tags. Switching projects discards unfinished imports.
  Batch analysis reuses the beat detection models between tracks.

- Adjusting Clip EQ no longer sends the entire timeline back to the
  interface on each save. Live playback still follows your changes,
  and closing the editor still confirms the final setting.

- Long mixes with many tempo changes use less CPU to track playback and
  time effects. The playhead and meters can update during playback without
  waiting for the Library database. Tempo still changes on beat boundaries.

- MixCanvas prepares upcoming clips and loop repeats in the background to
  reduce playback spikes at transitions. A warning names the file if the
  player can't open or read it during playback.

- Playback and export now release audio readers as clips and loop repeats
  finish. Long mixes no longer keep a file open and an audio buffer in
  memory for every repeat already played.

- Dragging the horizontal navigator now seeks to the position where you
  release the mouse, even outside the bar. Switching apps mid-drag stops
  the gesture so moving the mouse on return won't move the playhead.

- In the Beatgrid Editor, a late Tap 1 or Snap result can no longer undo
  Clear or overwrite a newer manual adjustment. Closing the editor while
  the preview loads no longer leaves the Library locked.

- In the full-project overview, the playhead now moves across the mix at
  the actual playback position. Volume and pan Draws at either end stay
  visible. Zoomed-in playback keeps the playhead centered.

- Fixed a gap that could appear at the right edge of a waveform as the
  timeline followed playback. Scrolling still redraws waveforms in blocks.

- Closing Clip EQ immediately after dragging a control or typing a gain now
  saves the last setting. One Undo restores the entire EQ session. If a save
  fails, retry or discard only the unsaved changes.

- Seeking now follows the automation at the new position without carrying
  over the previous EQ, filter or Mix FX state. Releasing a pad still lets
  its effect ring out.
- Opening another project or clearing the session resets the playhead and
  discards the previous mix’s cached audio and effects.

- Two consecutive volume nodes at −∞ dB now silence the track between
  them in playback and bounce, even with Crush active. Splitting a baked
  clip and unbaking it preserves that silence. Existing fades are unchanged.

- Muting every clip now keeps the playhead moving in silence, including
  after Undo or Redo. A muted clip with a missing file no longer blocks
  playback of other clips. Removing the last clip stops playback at zero.
- If an edit is applied but the updated mix cannot play, playback stops
  and explains why. The edit stays visible and can still be undone.

- Playback now picks up edits to recorded Reverb, Flange, Crush and Delay
  passes made while paused, including Undo and Redo. Removing a delay no
  longer leaves an old echo waiting when you press Play.

- Fixed sidechain routing in playback and bounce. Only clips marked **Duck**
  dip under the key. Their reverb, flange and delay sends follow the dip
  without cutting off existing tails. Other clips no longer pump along.

- Splitting a muted clip now keeps both halves muted. You can unmute
  either half independently, even after saving and reopening the project.
- Splitting a clip during a tempo ramp no longer pulls the mix back
  toward the song's native BPM. The new marker follows the existing curve.

- New **BAKE** renders remember which volume and pan points belong to
  each Draw. After **UNBAKE**, **Delete Draw** works again. Older bakes
  can only restore the points they saved.
- UNBAKE no longer erases edits in the audio margins of a trimmed clip or
  on the other half of a split. A Draw that crosses a boundary is divided
  into independently removable strokes. Edits inside the restored section
  are still replaced.

- New **BAKE** renders keep the level and stereo balance you heard. The clip
  EQ is no longer applied twice. You can adjust it again after baking;
  **UNBAKE** restores the original EQ and automation.
- BAKE now uses 32-bit float WAVs to preserve peaks above 0 dBFS. These
  working files use roughly twice the space of the old 16-bit bakes.
  WAV and MP3 exports are unchanged.
- Existing bakes keep their previous playback levels. To use the new
  processing, save a copy before unbaking and baking again: unbaking
  replaces automation drawn over the baked section.

- A failed re-analysis keeps the previous BPM, downbeat, beatgrid and
  waveform. If a new grid would overlap a neighbouring clip, MixCanvas keeps
  the old one and explains why in the Beatgrid Editor. You can retry there.
- An interrupted analysis no longer leaves a song stuck on **Analyzing**.
  A failed automatic upgrade won't repeat at every launch.
- Late analysis, waveform, Snap, stem and **BAKE** results are discarded
  when their source or session changes. If you edit the automation while
  baking, the old render cannot erase the new edit. Run BAKE again.

- Reopening a mix keeps the saved BPM, first downbeat and timing, even if
  the same song has a different local analysis. In the Beatgrid Editor,
  **Restore Automatic** previews the local grid in the fields. **Save**
  applies it to this session. Save the project to make the change permanent.
- Loading a mix with overlapping clips on the same track now stops before
  replacing the current session.
- Project formats 2 and 3 are unchanged. The working Library upgrades to
  schema 42. Back up **MixCanvas Files** before launching this build if
  you need to go back to a version that only reads schema 41 or earlier.

- **Save As** checks every stem and baked clip, including audio needed by
  Undo and Redo. If a render is missing or a copy fails, the previous project
  file and your working audio stay in place. The error identifies the file.
- If the project was written but the active session could not switch to it,
  MixCanvas keeps both sets of audio and tells you which file to reopen.

### December 20 — Media, history and export

- **Remove Track** is disabled for songs still on the timeline, including
  muted clips. If removal affects Undo or Redo, MixCanvas shows how many
  steps you would lose and asks first. Your audio file stays on disk.
- A failed Undo or Redo no longer uses up a history step.

- Undo and Redo now restore the correct audio after BAKE, UNBAKE, VOX/MUS,
  splitting or removing a clip, and clearing the timeline. Replacing a clip
  and undoing Mute no longer plays the previous song’s baked audio.
- Undo keeps each render’s waveform, playback offset and baked automation
  without copying or re-rendering the audio.

- Separating a replacement clip no longer overwrites the vocals or music
  used by an earlier save. Each VOX/MUS render gets its own pair of WAVs.
- Both stems and your selection are saved together. If separation fails or
  the clip is replaced while it runs, MixCanvas discards the result.

- Closing MixCanvas no longer removes saved stems or baked audio from the
  old Scratch folder. This also protects older projects named `Scratch`.
- New saves use a separate media folder per project. Saving a copy under
  the same name in another folder keeps the two sets of media separate.
  Keep the entire **MixCanvas Files** folder, including older drafts, when
  backing up. No project conversion is required.
- Bounce Mix now refuses to overwrite source tracks, library audio, stems and
  baked clips, including files kept for Undo. Choose another name if prompted.
- WAV and MP3 exports replace an existing mix only after the new render finishes
  successfully. If a source fails to open during rendering, the bounce reports
  an error instead of saving silence. This also applies with normalization on.

## 1.9.5 — 2026-11-17

### Added

- **Find songs inside the timeline.** A discreet magnifier below Undo/Redo searches
  title, artist and filename. Results distinguish each use of the same song by
  its sequence number, track and bar. Select one to bring it into view and
  highlight it, including tracks hidden by vertical scrolling. Playback stays
  at its current position. Arrow keys, Enter and Escape work in the search panel.

- **Original-speed playback for individual Library songs.** Right-click a song's
  BPM to disable tempo matching, or use the same toggle in the Beatgrid Editor.
  The song keeps its analyzed grid and plays without time-stretching in every
  clip. FREE marks the setting; enabling matching restores synchronization.
  Native durations, trims, loops, waveforms, insertions and bounces follow the
  selected mode. Projects using this option require 1.9.5 or later.

- **Drop a Library song onto an existing clip to insert before or after it.**
  Drag either the song name or its + button. A dialog names both songs and shows
  how much each choice moves the following mix. Clips on all four tracks move
  with their tempo points and every automation curve. Cancel leaves the mix
  untouched; Undo restores the whole insertion in one step. Clicking a Library
  song name still previews it.

### Compatibility

- Existing libraries upgrade to schema 41 with tempo matching enabled for
  every song. Earlier executables cannot open the upgraded Library; keep a
  backup of the **MixCanvas Files** folder if you need to return to 1.9.0.
- Older projects still open. Projects containing a Library song with tempo
  matching disabled use format 3 and require 1.9.5 or later. Projects with
  matching enabled for every song remain format 2, compatible with 1.9.0.

## 1.9.0 — 2026-11-15

### Added

- **WAV and FLAC imports alongside MP3.** Add files, scan folders or drop a
  mixed batch into the window. Tags, waveforms, beat analysis, previews and
  project saves use the same workflow for all three formats.
- **A fourth stereo track, D**, with the same editing, automation, effects,
  mute and solo controls as A–C. Existing sessions gain an empty fourth track.
- **Vertical track scrolling.** Use the wheel to move up and down, Ctrl + wheel
  to zoom, and Shift + wheel to move along the timeline. R/T still zoom.
- **A discreet light/dark toggle beside HELP.** The matte graphite theme covers
  the console, library and editing dialogs, and remembers your choice.

### Compatibility

- New saves use project format 2 and require this version. Older project files
  still open; their missing fourth track starts with mute and solo off.

## 1.8.2 — 2026-10-17

### Added

- **Normalize the complete mix before the mastering limiter.** This optional
  bounce setting measures the stereo mix in float32, applies one constant gain
  to both channels, then feeds the existing limiter. Boost is capped at +12 dB;
  it does not change the balance between tracks. The bounce reports both the
  gain applied and the limiter's maximum gain reduction.

### Fixed

- **The mastered bounce no longer clips peaks before limiting.** The monitor's
  protective output bound previously remained active during export. The
  offline limiter now receives the full float32 signal; normal playback keeps
  its protective bound.

The 1.8.1-beta4 preview introduced and tested both changes. No project-file
format or library database migration is introduced by 1.8.2.

The Windows single-file portable was built with embedded resources on
2026-10-17. SHA-256: `E6EE929B127B28A8554E6833A0A6B9C32496D8955B51CC40F691E500BE61FACC`.

---

## 1.8.1-beta4 — 2026-09-27

### Added

- **Optional whole-mix normalization before the mastering limiter.** Bounce
  measures the complete stereo mix in float32, applies one constant gain to
  both channels, and then runs the existing look-ahead limiter. The gain is
  capped at +12 dB on exceptionally quiet material. The bounce result reports
  the applied gain and the limiter's maximum gain reduction. The intermediate
  audio lives in MixCanvas's local Scratch media folder and is removed when the
  render ends.

### Fixed

- **The mastering limiter now receives unclipped float32 peaks.** The playback
  engine's hard output bound previously remained active even after its live
  limiter was disabled for a mastered bounce. That bound could cut peaks before
  the offline limiter or its new normalization pass saw them. Playback still
  uses its protective bound.

The 1.8.1-beta4 single-file Windows portable was built with embedded resources
on 2026-09-27 and verified against its release executable by SHA-256.

---

## 1.8.1 — 2026-09-15

### Fixed

- **The low-pass filter distorted near the bottom of its sweep.** The filter
  turns the volume up as it closes, so the sweep doesn't sound like a fade-out.
  It went up to 6 dB, which was far too much on a bass-heavy track. Once the
  cutoff is down around 200 Hz, only bass is left. You barely hear the level
  drop there, but the extra 6 dB pushed that bass into the limiter, and the
  limiter made it crackle. The boost now peaks at 2.4 dB in the middle of the
  sweep and drops back to 0.8 dB when the filter is fully closed. The high-pass
  is unchanged.
- **VOX and MUS did nothing on a baked clip.** The button lit up, but you kept
  hearing the whole track, because the baked audio always played first. On a
  clip that had never been separated, you also waited through a separation
  that was never used. Now the baked audio is what gets separated, so the
  vocals keep the effects you baked in. Un-baking removes those stems. Stems
  you made before baking are kept.

### Changed

- **No more play arrow next to library tracks.** Clicking the track name
  already played it. The name gets the space.
- The library database is upgraded the first time 1.8.1 opens it. Older
  versions can't open it after that.

---

## 1.8.0 — 2026-09-07

### Fixed

- **Deleting a clip and undoing gives its separated voices and its bake back.**
  Those rows fall away with the clip, and the undo snapshot describes only what
  is drawn, so it could not rebuild them: the clip came back playing its source
  without the effects that had been baked into it, and without the automation
  needed to unbake. They are now set aside before the delete — waveforms
  included, since a list of paths would not restore the drawing — and taken
  back when the clip returns, which works because a restored clip keeps its
  original identifier. What is set aside is released when the window closes, at
  the same moment as the history that could have claimed it, and the orphan
  sweep leaves it alone until then.
- **Saving no longer removes the old file before putting the new one in
  place.** The first attempt at a safe save wrote a temporary file and then
  deleted the destination before renaming, on the belief that Windows refuses
  to rename over an existing file. It does not — measured, `rename` replaces it
  without complaint — so the deletion was both unnecessary and the very thing
  that opened the gap: from that moment the last good version existed nowhere,
  and a failed rename did not bring it back. The rename now replaces the
  destination directly, and the working file has a unique name so that saving
  under a name already ending in the working extension cannot make it delete
  its own source.
- **Unbaking never deletes the file at all now.** Checking that no clip in the
  current session still refers to it is not enough: a project saved earlier can
  still need it. Bake, save, unbake, reopen that save, and the mix played its
  source without the effects. Space is reclaimed by the sweep at closing time,
  which only ever looks inside the scratch folder — a named project's media are
  invisible to it by construction.
- **A saved mix keeps the effects you played into it.** Reverb, flange, crush
  and delay passes were never written to the project file, and the mistake ran
  both ways: opening a project did not clear those tables either, so the passes
  of whatever session the library held **stayed and played over the project you
  had just opened**. Reopening a file straight away in the same library hid it,
  the current passes still being the right ones. The four collections now
  travel with the file, and loading clears them even for an older file that
  carries none.
- **A shared stem or bake survives the first save.** Splitting or duplicating a
  clip copies the *path* of its separated voices and its bake, not their
  contents — two clips point at one file. The first save moves media from
  `Scratch` to the project's folder one row at a time, so the first reference
  moved the file and the second found its source gone, skipped, and kept
  pointing at an empty place. Files are now carried once each and every
  reference to them is rewritten.
- **Unbaking one copy no longer deletes the file the other still plays.** Same
  shared path, opposite direction: undoing the bake on one half handed the file
  to be deleted without asking who else referred to it. The file is now
  released only when nothing points at it any more — and only if it sits inside
  the folder the program owns, since that path travels through the project
  file, which is editable JSON.
- **Saving no longer overwrites the previous file in place.** The project was
  truncated and then refilled; in between there was nothing, so a full disk or
  an interruption cost the last good version — the very one being replaced. It
  is written beside the destination, flushed to the disk, and only then put in
  place.
- **A saved mix keeps its muted clips, its loops and its tempo targets.** Five
  clip settings never reached the project file: the clip's own mute, whether it
  loops, how far its loop runs either side, and the tempo the curve aims for at
  that clip. Save a mix with a looped bar and a silenced clip, reopen it, and
  the loop was a plain clip again and the silenced one played. Four of the five
  were added to the database, the engine and the interface in this same
  release, and simply never carried into the file format. Projects written
  before them still open: an absent field reads as the state it used to have.
- **Undo gives those five settings back too.** The statement that restores a
  clip lists its columns one by one, and the same five were missing from it, so
  undoing a mute or a loop rewrote the row without touching them — the value
  stayed put and nothing reported a failure. A round-trip test now sets every
  clip field away from its default and compares the whole geometry back, which
  is what the previous tests did not do: they counted clips and checked
  positions.

### Added

- **You choose which clips duck under the sidechain key.** The key pumped
  *everything* it overlapped, which made the most useful three-track shape
  impossible to express: a source, one clip pumping under it, and a third left
  alone. Which one to spare is a mix decision and nothing can guess it, so the
  chain key now cycles through three states — off, key in amber, ducking in
  green — and a green edge marks a ducking clip on the timeline itself, where
  the title bar disappears on a narrow clip. Existing mixes keep their sound:
  clips already placed are marked as ducking, since that is what they were
  doing. New clips start neutral.
- **Search the library.** A magnifier at the end of the sort row opens a filter
  box beneath it. It matches everything the program knows about a track —
  artist, title, file name and the folder it sits in — ignoring case, accents
  and punctuation, so `gebrannt` finds *Gebrännt* and `kalk 2005` finds
  `01-paul_kalkbrenner-gebrannt-2005.mp3`. Words are matched separately and in
  any order: you type what you remember. Escape closes the box and restores the
  whole list, and nothing is remembered between sessions — reopening the
  program on a library that looks half empty, with no clue why, would be the
  worst possible favour.
- **A second parametric bell in the Clip EQ.** `EQ4`, in violet beside the
  amber one, with its own frequency, gain and Q. Two bells in series simply add
  their curves, so the order between them changes nothing audible. Projects
  saved before this open unchanged: the clip's EQ is stored as JSON, so an
  absent second bell reads as a neutral one and no database migration was
  needed.

### Fixed

- **The EQ graph stops fighting the clip gain.** Raise a quiet clip by +5 dB
  and the bell appeared to run out of room after a single decibel. The capacity
  was never lost — gain and bell are limited separately, +12 and +6 dB, and the
  engine adds them — but the graph drew the curve *with* the clip gain and
  placed the bell's handle *without* it. Two references for one picture: the
  curve started at +5, flattened against the top of the frame, and stopped
  responding while the handle kept climbing. The clip gain is a level, not a
  filter. The frame now shows what the EQ does, at full range whatever the gain
  is, and the gain keeps its own number.

- **A fresh portable folder starts with an empty library again.** Copying the
  executable somewhere new resurrected an old library — tracks and timeline
  both — no matter where it was put. The cause was a migration meant to run
  once: when MixCanvas was renamed, Tauri started pointing at a different data
  folder, so a routine carried the library across. Its only guard was *no
  database at the destination*, which every new portable folder satisfies. What
  was written as a one-time rescue therefore ran on every copy, restoring a
  library the user thought they had left behind. It is now limited to the case
  it was written for — a library that actually lives in the application data
  folder — and never applies beside the executable. Copy the program into an
  empty folder and you get an empty library, which is the whole point of a
  portable build.
- **The bounce dialog keeps what you set in it.** The limiter and format were
  written to disk only when a render actually started. Open the dialog, adjust
  the limiter, then cancel — or simply close the program without bouncing — and
  the next launch showed the previous values again. These are chain settings,
  not a decision about one render, and they get adjusted long before anything
  is exported. Both ways out of the dialog now save them.

### Changed

- **`COMP` starts on.** The glue compressor and its console colour were off
  until you found the button. A console bus has its glue and its colour all the
  time; discovering them halfway through means mixing a while without, then
  rebalancing everything once they come in. The switch only sets what a **new**
  library starts with — an existing one keeps whatever it was left on, and a
  saved project carries its own state, so nothing already mixed changes under
  you.
- **`COMP` gets its low end back.** Softening the smiling V in 1.6.0 cut both
  ends at once: the low shelf from +2.0 to +1.5 dB, and the top from a +2.0
  shelf to a +1.0 bell. Listening on other systems, the problem was only ever
  the top — a shelf climbs to its full gain and stays there to Nyquist, so it
  was lifting 18 kHz as hard as the air band. The low end never had that fault;
  it was cut out of symmetry rather than diagnosis. It returns to +2.0 dB and
  the top keeps its bell. Weighted as programme material, the colour stage
  lands back on exactly the +1.57 dB it had before 1.6.0: the low end carries
  most of that energy, so giving it back restores the level without returning
  anything to the part of the spectrum that needed calming.
- **The mastering limiter's default threshold goes back to −3.7 dB.** It had
  moved to −4.0 in 1.7.0 to make up the level the softened colour stage was
  losing. That level is back, so the compensation has nothing left to
  compensate — and keeping it would have produced a mix three tenths louder
  than anything heard so far, since the builds where −4.0 was judged by ear
  also carried the reduced low end and the two cancelled out. A default should
  stay traceable to something; this one was only traceable to a fault that has
  since been fixed.

---

## 1.7.1 — 2026-08-20

### Removed

- **The tempo field's up and down arrows.** Right-clicking the ruler to type a
  clip's tempo opened a number field, and a number field brings its own pair of
  spinners. Their step was the field's own: one thousandth of a beat, so a
  thousand presses moved the tempo by a single BPM. Nobody has ever set a tempo
  that way; they existed to be clicked by accident, and clicking one could
  blank the timeline. The field is plain text now, so there are no arrows to
  hide and none left answering the keyboard in secret. The 40–300 range was
  never enforced by the field anyway — it lives in the code that applies the
  value, and still does. The same spinners are gone from the Beatgrid Editor's
  Source BPM.

---

## 1.7.0 — 2026-08-18

### Added

- **Duplicate a clip from the right-click menu.** It copies the clip exactly as
  it is trimmed — cut four bars out of a six-minute track and you get four bars,
  needing four bars of room. The copy never displaces anything. It looks for a
  free track at the same beats first, since that costs the mix no space at all;
  failing that it goes immediately to the right of the clip, then immediately to
  the left, always landing on a bar line so you can still drag it. If none of
  the four places is clear, it says so rather than pushing something aside.
  What belongs to the clip comes along: its EQ, its trim, the voice it plays,
  its separated stems and its bake. What belongs to the lane stays where it is —
  volume, pan, filter curves and recorded effect passes were drawn at a place on
  a track, not onto the clip, and carrying them would write over whatever is
  already there.

- **Loopable clips.** A new `∞` key on each clip, between `MUS` and the
  sidechain. Turn it on and the clip's two edges stop trimming and start
  repeating it — drag either one out and the pattern fills the space, on the
  beat, for as long as you pull. It is a state, not an action: turning it off
  leaves the clip exactly as it was, because the repeated pattern is still
  described by the trim. The last turn at each end stops where you let go
  rather than at the next repeat, and a thin line marks every seam so an
  eight-bar loop does not read as one long clip. A loop refuses to run into the
  clip after it, the same way moving one does — the room is there or it is not.
- **Mute one clip.** A small `M` between `BAKE` and the close button, red while
  it is on. The lane `MUTE` answers a different question — *I do not want to
  hear this track* — and takes the clips beside it with it. This one silences
  the clip you clicked and nothing else. It is not a deletion: the EQ, the
  automation drawn over it and the bake all stay put and come back untouched,
  which is what makes it a gesture you can afford mid-mix. A muted clip stays
  out of the bounce too, and still counts towards the length of the project.

### Fixed

- **The Clip EQ window stops blinking on some graphics drivers.** Its backdrop
  was blurred, which asks the compositor to re-read everything underneath on
  every frame. It was the only blurred surface in the program sitting over
  *moving* content — the Beatgrid Editor and the help window are read while
  playback is stopped, while the EQ stays open as the timeline scrolls behind
  it. On an older card in full-GPU mode that produced a one-frame blank; both
  other render modes were clean. The blur is gone and the veil behind the
  window is darker instead, which separates it just as well and asks nothing of
  the compositor.
- **The mastering limiter's default threshold catches up with `COMP`.**
  Softening the compressor's smiling V took level out of the colour stage, so
  the mix reached the limiter a little quieter than before for the same result.
  Measured across the two curves weighted by a programme spectrum: 0.40 dB less
  — 0.28 dB weighted as white noise. The default threshold moves from −3.7 to
  −4.0 dB, which sits inside that band and stays a number you can read. The
  ceiling does not move, so an armed bounce lifts 3.9 dB instead of 3.6.
- **Looped waveforms stop dancing during playback.** A clip's waveform bitmap
  was as many pixels wide as it had columns of data, which is right for a whole
  clip — the pyramid level is picked to give one column per pixel. A short
  slice breaks that: four beats taken from a six-minute track keep only
  ninety-one columns, stretched by CSS across a hundred and sixty pixels. The
  browser resamples the picture, and because the timeline scrolls by fractions
  of a pixel while playing, the resampling phase changes every frame. One clip
  shimmers unnoticeably; a row of loop turns, each at its own fraction,
  shimmers independently — which reads as dancing. The bitmap is now made at
  the size it will actually occupy, and each turn is placed on whole pixels,
  with its width taken from the next turn's edge so no seam gains or loses a
  pixel.
- **Volume envelopes follow the ear instead of the ruler.** The lower half of
  a lane spread forty decibels evenly down the travel. That is regular to the
  eye and wrong to it: half way down was −20 dB — a tenth of the amplitude,
  where you expect *about half as loud* — while a tenth of the travel already
  cost four decibels, so fine adjustment near unity was impossible, and the
  bottom quarter ran from −30 to −40 dB where nothing is audible in a mix
  anyway. The travel is squared now, which is roughly what a console fader
  does: half way down is −10 dB, three quarters down is −22.5, and a tenth of
  the travel costs 0.4 dB instead of 4 — ten times finer where the work
  actually happens. Only the drawing changes. The engine still receives
  decibels, so a saved project sounds exactly the same; its nodes are simply
  drawn higher up the lane than before.
- **The Clip EQ stops stuttering, and stops eating the undo history.** Every
  live save while dragging a slider went through the same path as a real edit:
  it pushed a new timeline into React — re-rendering the whole timeline panel,
  the heaviest thing in the program — and added an entry to the undo history.
  Five times a second. The slider stuttered at exactly that rhythm, and three
  seconds of tweaking burned fifteen of the fifty undo levels. Neither was
  needed: the live save exists only so the engine hears the change, and the
  window covers the timeline anyway. The timeline is now read once, when the
  window closes, with the single undo entry that belongs to the whole
  adjustment.
- **A bar cut by hand now loops without a gap.** Splitting happened at the exact
  position of the playhead, which is never on a round beat: what looked like one
  bar was 4.0173 beats long. Clip anchors are whole beats and land on bar lines,
  so no position on the grid could follow such a clip end to end — duplicating
  it left four beats of silence, and dragging the copy back to close the gap was
  refused because it overlapped the original by seventeen thousandths of a beat.
  A split now lands on the nearest whole beat. The rule lives in the engine
  rather than the interface, so the `B` key and the menu cut in the same place.
- **The tempo box no longer opens off-screen.** Right-clicking the BPM of the
  first clip in a mix put the box on the node it edits and centred it there,
  which is right everywhere except a few pixels from the edge: half of it went
  past the left of the window and the field could not be seen. It now slides
  back inside, at either end.
- **`+ MP3` stops claiming an import that is not happening.** The button read
  *Importing…* whenever it was unavailable, and one of the reasons it becomes
  unavailable is that the mix is playing. It keeps its name now and simply
  greys out; hovering either it or `Add Folder` says which of the three reasons
  it is — an import in progress, the Beatgrid Editor being open, or the mix
  playing.

### Changed

- **The eraser pad is drawn again.** It was a school eraser tilted thirty-two
  degrees, and at twelve pixels the block and its band collapsed into one
  leaning smudge. It is a proper forty-five degrees now, resting on the sheet,
  with the working corner worn flat — at exactly that angle the wear facet
  comes out horizontal, so it reads as use rather than as a slip of the pen.
  The line under it is intact ahead of the eraser and gone behind, which is the
  only part of the drawing that says which way the gesture runs.

---

## 1.6.0 — 2026-08-16

### Fixed

- **Zooming keeps the timeline in one piece.** Past the first few minutes of a
  long mix, a zoom step could leave the clips, waveforms and automation sitting
  at a different position than the grid and the playhead — barely a jitter near
  the start, unwatchable an hour in. The view was being placed by writing a
  scroll position, and a browser silently trims that request to the width it
  currently believes the content has. Right after a zoom, that belief is one
  step out of date, so the timeline landed at the previous step's limit instead
  of where it was asked to go. The further along the mix, the wider the gap.
  The visible surface is now positioned directly rather than requested, which
  has no such dependency: every element lands on the same beat at every zoom
  level. Getting there also removed a real amount of work from each step —
  filter samples are sorted only when their musical data changes, and a clip's
  visible waveform is cached as a bitmap that a zoom step resizes instead of
  making the browser retessellate four long paths per clip.

  A single blank frame can still appear as the timeline redraws at the new
  scale. Hardware rendering, now the default, makes it far less noticeable.

- **Waveforms line up with the sound when you zoom right out.** A clip's
  waveform was drawn into a width sixteen pixels narrower than the clip itself,
  so the picture ran on a slightly different time axis. On a wide clip the
  error was under two per cent and invisible; zoomed far out, where a whole
  track is a hundred pixels across, it was sixteen per cent — the sound kept
  going for several bars after the drawing had ended. The waveform now spans
  the clip exactly. The eight-pixel inset it used to have was cosmetic, and
  horizontal space is time.

### Changed

- **`COMP` colours with a lighter hand.** Its console tilt was two shelves of
  +2 dB, one under 90 Hz and one over 10 kHz. A shelf keeps climbing to the
  edge of hearing and never comes back down, so the top one was lifting
  everything above 10 kHz by the same two decibels — cymbals, sibilance and
  hiss together. Checked on other systems, the smile was too wide at both ends.
  The low shelf is now +1.5 dB, and the top is a bell centred at 13 kHz worth
  +1.0 dB: it opens, and it closes. From 18 kHz up the curve is flat, because
  nobody in the room hears what is up there and the encoder should not spend
  bits on it. Measured against the old curve: −0.5 dB at 50 Hz, −1.0 dB at
  10 kHz, −1.6 dB at 16 kHz, −2.0 dB from 18 kHz up. Nothing changes when
  `COMP` is off.
- **The portable build now draws with the GPU by default.** Software drawing
  had that job since July, because WebView2's hardware compositor tore the
  picture during a zoom on some drivers. Fixing the zoom geometry changed what
  was left to see: with everything finally in step, the remaining fault was a
  blank frame while the processor repainted a long surface by itself — and the
  graphics card does that without breaking a sweat. Retested on a one-hour mix,
  the tearing did not come back and the GPU was plainly the better of the two.
  The other two modes are still one launch flag away, because this kind of
  fault belongs to the driver more than to the program: start with `--no-gpu`
  for the old software behaviour, or `--gpu-safe` for hardware drawing with
  software compositing.

### Added

- **A mastering limiter on the bounce.** `BOUNCE MIX` now opens a short dialog
  with a **Mastering Limiter**, armed unless you turn it off — a mix rendered
  without one is quieter than everything it will be played next to, and that is
  the kind of fault nobody notices, because it does not make a noise, it makes
  less of one. It is a different instrument from the
  one on the transport: that one is a safeguard for listening, two milliseconds
  of attack and a hard clamp at the end. This one looks three milliseconds
  ahead, so the gain is already down when the peak arrives — nothing gets past
  the ceiling, and transients are limited rather than clipped. Lowering the
  threshold lifts the whole mix to the ceiling, the way a mastering limiter is
  expected to, and the dialog says by how many decibels so the gain is never a
  surprise. Release can follow the programme: quick after a lone peak, slow
  through a dense passage, so it stops pumping on the kick. Arming it renders
  without the safeguard, whose −0.18 dBFS clamp would otherwise cut the
  transients before this limiter ever saw them. The settings are remembered
  between bounces.
- **Bounce to MP3.** The dialog now offers 44.1 kHz CBR 320 kbps stereo
  alongside the WAV, encoded with LAME at `q0` — the most thorough
  psychoacoustic search it offers, which costs time an offline render has to
  spare. The mix reaches the encoder in floating point and is never quantised
  to 16 bits on the way, so there is no dither noise for the encoder to spend
  bits preserving. Plain stereo rather than the joint stereo LAME would pick on
  its own: at 320 kbps nothing forces the two channels to share, and the played
  effects work the stereo image. WAV stays the default — a master is kept
  lossless, and the mistake only goes one way.
- **The ceiling makes room for MP3 on its own.** A lossy codec does not
  rebuild peaks exactly: measured on a sixty-three minute mix, the decoded MP3
  reached +0.385 dB where the WAV stopped dead at the limiter's ceiling. A
  player that clips at zero shaves those, and it is audible. Picking MP3 now
  sets the ceiling to −1.0 dB — no extra control, the field that is already
  there simply carries the value the format needs, and it stays editable.
- **Shift a downbeat from the right-click menu.** Analysis sometimes lands the
  first beat on the 2 or the 3 of the bar: the grid is right, it is only
  turned. Right-click a track in the Library, or a clip on the timeline, and
  nudge the downbeat a beat either way. The tempo does not move. The correction
  belongs to the track, so every clip of it follows — and a shift back onto the
  analysed value clears the correction instead of recording it.

## 1.5.1 — 2026-08-14

The four effects move out of their panel and into the console.

### Changed

- **The effect pads live in the top bar now.** `MIX FX` opened a panel over the
  Library column; the pads sit in the console instead, beside the transport,
  five per track. There is nothing to open and nothing to put away, and the
  Library is never covered. They are smaller for it — a flat key rather than a
  square one — because the bar's height is what had to stay fixed, and giving
  them more room would have taken it from the timeline.
- **`AUTO` is a strip along the bottom of `PLAY`.** Autoplay is a rule about
  what a click does to the transport, so it now rides on the transport rather
  than holding a key of its own two blocks away.
- **The transport keys are taller.** They were 54 px, which matched the height
  of the VU lamps but not the VU column. At 68 they match the column, and the
  four groups across the bar come within a few pixels of each other instead of
  eighteen.
- **The VU meter is graduated evenly, in dBFS.** It borrowed the spacing of a
  needle faceplate, where ten decibels were squeezed into the first four lamps
  and three were spread across the last six — 2.31 dB per lamp at the bottom
  against 0.50 at the top. That spacing is for a dial with printed numbers
  under the needle; on a bare row of lamps each one silently meant something
  different from its neighbour. Every lamp is now worth the same 1.67 dB, from
  −40 to 0. The blue-to-amber boundary has not moved in level — it is the same
  −16 dBFS as before — but you can now see how much of the range sits below it.
- **`DRAW` is off unless `VIEW` shows one line.** With both on screen there was
  nothing sensible for the pencil to draw.

### Fixed

- **The top bar lines up again.** Its four groups measured 64, 77, 64 and 82 px
  and were centred on a common axis, so each one floated at its own height and
  none met its neighbour — the 1.0 bar had started them all from a common top
  edge. Evening out the heights fixes what no alignment rule could.
- **The meter shows peaks instead of averaging them away.** Its follower had a
  65 ms attack, which is not a slow peak detector but a different instrument
  altogether: a one-pole filter on |x| settles on the *mean* of the signal, not
  its maximum. A mastered track, whose peaks stand a dozen decibels above its
  mean, could touch full scale while the bar showed two thirds — the meter
  reported a comfortable level while the limiter was working. A peak is now
  taken as it arrives, and the bar falls back at about 10 dB per second.
- **The meter shows the last six decibels before clipping.** Its top mark was
  +3 VU against a reference of 0.35, which is −6.1 dBFS: a full bar and a mix
  about to clip looked exactly the same. The bar is read before the limiter, so
  those are the decibels worth seeing. The top of the scale is full scale now.
- **One drag no longer writes two automations.** With `VIEW` showing volume and
  pan together, a single stroke across a clip wrote a volume shape *and* a pan
  shape — the pointer's height read as decibels for one and as a stereo
  position for the other. Two edits from one gesture, one of them unasked for.

- **Undo no longer keeps a copy of every waveform.** A snapshot carries its
  clips, and a clip carries the drawn peaks of its whole audio; fifty levels of
  undo held fifty copies of the same decoded picture. Measured on a twenty-clip
  session, that is about 15 MiB per level and roughly 0.7 GiB across the
  history. The peaks are dropped on the way into the history now — restoring
  never read them, and the timeline redraws from the snapshot the backend
  returns, which is re-read from the database.

### Removed

- **`REW` and `FFWD`.** They were added to the effects panel because leaving it
  to replay a passage broke the thread. The pads are next to the transport now,
  so the problem they solved no longer exists.

## 1.5.0 — 2026-08-13

Mix Effects: four effects you play by hand onto a track, and they write
themselves onto the timeline.

### Added

- **Mix Effects: play four effects onto a track by hand.** A `MIX FX` button
  toggles a panel that sits over the library column rather than covering the
  timeline — square icon pads, four per track, drawn like the transport keys.
  Press `MIX FX` again to put it away. Hold reverb for a shared room, flange
  for a sweeping comb, crush to drop the track to eight bits, or delay for an
  echo. Reverb, flange and delay keep ringing after you let go, because they
  sit on sends — hold the delay, cut the track, and the echo
  carries the transition. Crush replaces the sound only while you hold it,
  because it sits inline; the other three are taken after it, so you hear the
  room around the crushed sound.
- **The delay follows the project tempo.** A dotted-eighth echo, recomputed from
  the tempo map on every frame, so it stays on the beat even through a tempo
  ramp — where an echo set in milliseconds would drift off it. It ping-pongs
  across the ears — first repeat left, second right, third left — and each
  repeat comes back a little darker, so it sits behind the music instead of
  fighting it.
- **A played pass is written onto the timeline.** Release the pad and the pass
  becomes automation you can keep: a coloured region on the track — purple for
  reverb, green for flange, magenta for crush, orange for delay — whose shading
  is the automation curve itself. It fades in and out exactly where the ramp
  does, on a long pass and a short one alike. Where effects overlap on one
  track, the region is hatched in their colours rather than blended into one
  that means none of them. `Ctrl+Z` undoes a pass like any other edit, and
  replaying over a region corrects it instead of stacking a second one.
  Right-click a region for **Delete Mix FX Automation**, which clears every
  effect under the cursor in one undoable step.
- **An eraser you play like an effect.** A last pad on each track, held the
  same way: sweep it over automation while the music runs and it wipes every
  effect it passes, in one undoable step. The track falls silent under the
  eraser as you sweep, so you hear what you are removing while you remove it
  rather than after you let go. To remove just one effect, right-click its
  region on the timeline instead.
- **The pass draws itself while you play it.** A coloured band grows from where
  you pressed and follows the playhead, so you can see how far you have taken
  it. The finished region, with its fades, takes over the moment you let go.
- **The pad follows the timeline, not just your finger.** When a recorded pass
  plays back under the playhead, its pad lights up the same way it does when
  held — the panel tells you what you are hearing.
- **`REW` and `FFWD` on the Mix Effects panel.** Replaying a pass you just
  missed is the most common thing to do here, and leaving the panel to do it
  broke the thread. A click jumps one bar — musical rather than a number of
  seconds — and **holding `FFWD` fast-forwards at 2×**.

### Changed

- **The library remembers how you sorted it.** It went back to sorting by artist
  every time the program started. Your choice is now kept beside the executable,
  with everything else the program writes.
- **The delay carries.** Seven repeats, each quieter than the last so the echo
  tails off on its own, and the loudest return of the four — a repeat is a
  single event with one moment to be heard, where a reverb tail has seconds.
- **Crush sits under the track instead of on top of it.** It was the only one of
  the four running at full level — the others are all mixed in under the dry
  sound — so it came across louder than its neighbours. It is 3 dB quieter now.
- **The reverb has more air, and sits further back.** It was missing high end:
  the tail now keeps its highs far longer, and the return is lifted about 3 dB
  above 3 kHz, with a ceiling at 12 kHz so the lift does not turn into hiss.
  The return itself is 6 dB quieter to make room for it — brighter, and sitting
  further behind the music than it used to.

### Fixed

- **Effect tails last the same time on any audio device.** Their budgets were
  written in frames at 48 kHz, so on a 96 kHz interface they were cut in half —
  the delay's echo would have stopped dead partway through on a slow track.
- **The Beatgrid Editor's `Save` waits for `Snap to beat` to finish.** Snapping
  rewrites the tempo and downbeat when it lands, so saving mid-snap quietly kept
  the values from before it ran. `Restore Automatic` and `Reanalyze` wait for
  the same reason.
- **Clicking the timeline moves the playhead again.** The coloured effect
  regions were catching the click meant for the track underneath, so once you
  had played a few passes much of the timeline stopped responding. A tint is a
  background now, not a control; right-click still removes the region under the
  cursor.
- **Reverb and delay fade away when you let go instead of stopping dead.**
  Releasing a pad writes the pass, and writing used to rebuild the mix from
  scratch — which emptied the room and the echo line at the exact moment their
  tail should have started.
- **A pad lights only while its effect is sounding.** It used to keep a coloured
  mark once you had used it during the session — a second meaning on the same
  button, and one that never went away. A pad and its coloured region on the
  timeline now say the same thing at the same moment.
- **A pad no longer stays lit after you stop.** The transport is only polled
  during playback, so pausing inside a recorded pass left its pad on with
  nothing left to turn it off — the reverb pad in particular looked stuck on.
  A pad shows what you are hearing, and stopped you hear nothing.
- **A held pad can always be released.** If an edit started while you were
  holding one, the pad went disabled mid-gesture and never saw your finger lift,
  leaving the effect open.
- **`Ctrl+Z` now undoes a played effect pass.** It undid every other kind of
  edit, but a reverb pass stayed on the timeline and kept playing.
- **`CLEAR TIMELINE` now clears played effect automation too.** It was left
  behind with no clip to carry it — invisible, since there was nothing to tint —
  and came back audible as soon as you dropped a clip in the same place.

## 1.0.0 — 2026-08-04

First release.

MixCanvas builds DJ mixes on a timeline rather than on decks: three stereo
tracks, tempo and beatgrid worked out for you, automation you draw, and a mix
that is computed during playback rather than rendered in advance.

The [README](README.md) was rewritten as an English, GitHub-ready product guide:
it presents the complete workflow and feature set without turning the landing
page into internal engineering documentation, including the distinction between
precise automation nodes and a complete Draw gesture. In short: a persistent
library with local beat detection, pitch-preserving time-stretch onto a shared
tempo curve, per-clip EQ, volume, pan and filter automation, a master chain with
sidechain, glue compression and limiting, local vocal separation, reversible
per-clip bake, portable project files, and WAV bounce.

Everything the program writes lives in one folder beside the executable, and no
part of it makes a network request.

The README also names the Microsoft Edge WebView2 Runtime as the Windows display
requirement for portable users, with the official download link and the
clarification that the Edge browser itself is not required.

Four product screenshots now live in `assets/screenshots` and turn the README
into a visual tour: the full Timeline, Beatgrid Editor, Clip EQ, and reversible
Bake workflow.

*Development before this release was recorded in a working journal that is not
part of the repository.*
