# MixCanvas

**Build DJ mixes with the precision of a timeline and the feel of a studio.**

Version **1.9.6** · [Download for Windows x64](https://github.com/sebedard-creator/MixCanvas/releases/download/v1.9.6/MixCanvas-1.9.6-portable.exe) · [Release notes](release-notes/1.9.6.md) · [Changelog](changelog.md)

MixCanvas is a free, open-source Windows application for creating complete DJ
mixes before the party starts. Import your own MP3, WAV or FLAC files, correct
the beatgrid when needed, arrange tracks on a musical timeline, shape
transitions with automation, and play or export the finished mix.

It is deliberately focused: no streaming service, no account, no cloud library,
and no VST plugin ecosystem. Your music, your files, your computer.

**New in 1.9.6:** Take a mix to another PC with **PACK**, work through long
sets with less memory tied up in old loops, and see exactly when **LIMIT**
turns the mix down. [See all changes and download checksums](https://github.com/sebedard-creator/MixCanvas/releases/tag/v1.9.6).

> **Upgrading from 1.9.5 or earlier?** Close MixCanvas and back up the entire
> **MixCanvas Files** folder and your `.mixcanvas` projects before first launch.
> Version 1.9.6 upgrades the local Library to schema 42. Older versions cannot
> open the upgraded Library. Keep the backup if you need to roll back.

## Why MixCanvas

Traditional DJ software is made for performing in the moment. MixCanvas is made
for refining a mix over time. Move a transition, hear it again, draw the change
you want, and keep editing while the timeline plays.

- Four stereo tracks, A–D, on one beat-based timeline, with vertical scrolling.
- MP3, WAV and FLAC imports, including mixed folders and drag-and-drop.
- Light aluminium and matte graphite dark themes, with your choice remembered.
- Automatic BPM and downbeat analysis, with practical manual correction.
- Pitch-preserving time-stretching and a global tempo curve for beatmatched
  transitions.
- Original-speed playback per song when you want to leave tempo matching off.
- Insert a song before or after an existing clip, shifting the following mix
  and all its automation together.
- Search the whole timeline and jump to any occurrence of a song.
- Clips you can loop, duplicate and mute one at a time, without disturbing what
  is already placed.
- Four effects you play by hand while the mix runs, recorded onto the timeline.
- Local audio processing in 32-bit floating point.
- Save a second version of your mix with its own stems and baked clips.
- **PACK** your project and all its audio into a folder you can take to another PC.
- No subscriptions, no telemetry, and no network connection required.

![MixCanvas: the console with transport, VU meters and Mix FX pads above stereo tracks carrying clips, waveforms, tempo targets and automation, with the Library on the right](assets/screenshots/timeline.png)

*The whole mix at a glance: console across the top, clips, waveforms and
automation below, Library on the right. A fifty-eight minute set, all of it
editable while it plays.*

## Core workflow

1. Add MP3, WAV or FLAC files to the Library with **+ AUDIO**, **Add Folder**, or
   drag-and-drop.
2. MixCanvas reads artist/title tags, creates a waveform, and analyses BPM,
   beatgrid, and first downbeat in the background.
3. Click a track name to preview it, correct its grid if required, then drag
   its name or **+** button onto the Timeline. Drop it onto an existing clip
   to choose **Insert before**, **Insert after**, or **Cancel**.
4. Arrange, beatmatch and automate. **SAVE** keeps an editable project,
   **PACK** copies it with its audio, and **Bounce Mix** exports a WAV or MP3.

## Appearance

Use the small moon/sun button beside **HELP** to switch between the light
aluminium console and the matte graphite dark theme. MixCanvas remembers your
choice between launches. The library, waveforms and editing dialogs follow the
selected theme.

## Library and beatgrid

- Import MP3, WAV and FLAC files individually, from whole folders, or by
  dragging them in from Explorer. The three formats share the same preview,
  beatgrid, editing and mixing workflow; original files are never converted.
- Library display uses Artist – Track Title from ID3, WAV INFO or FLAC tags
  when available.
- Sort by BPM, artist, title, or timeline use; used tracks receive a visual
  overlay to prevent accidental duplicate additions.
- Right-click **Remove Track** to remove an unused song from the Library,
  not from disk. Remove its timeline clips first. If any Undo or Redo
  steps would be lost, MixCanvas asks before proceeding.
- Filter the library from the magnifier beside the sort keys. It searches the
  artist, the title, the file name and the folder at once, ignoring case,
  accents and punctuation, and matches your words in any order.
- Click a track name to hear it. The player above the list has a seekable
  waveform and progress control.
- Local automatic BPM, beat, downbeat, and waveform analysis.
- In the Beatgrid Editor, preview at normal or half speed. **Tap 1** on at
  least four consecutive bars, then **Snap to beat** and **Save**. You can
  also edit the BPM and first downbeat by hand. **Clear** resets the tap
  series to the saved grid, even while Snap is running.
- Manual corrections remain yours: re-analysis does not overwrite them.
- If re-analysis fails or would overlap clips on the same track, the last
  usable beatgrid and waveform stay in place. Open the Beatgrid Editor to
  see the error and retry.
- Saved projects keep their BPM and first downbeat even when the local
  analysis changes. To adopt the local result, open the Beatgrid Editor,
  choose **Restore Automatic**, then **Save**. Save the project to keep it.
- Right-click a song's BPM to disable or enable **tempo matching**, or use the
  same toggle in the Beatgrid Editor. **OFF** plays the song at its original
  speed in every clip, independently of the mix tempo. Its analyzed BPM and
  beatgrid are kept, and **FREE** marks the setting in the Library. The toggle
  takes effect immediately; it does not require saving a beatgrid correction.

![Beatgrid Editor: manual BPM, Tap 1, Snap to Beat, first downbeat, and re-analysis controls](assets/screenshots/beatgrid-editor.png)

*When automatic analysis needs help, the Beatgrid Editor makes the correction
audible, guided, and repeatable.*

## Musical timeline

- Four stereo lanes: A, B, C, and D, each with mute, solo, automation and Mix FX.
- Drag-and-drop placement or one-click insertion into the next free lane.
- Drop a Library song onto an existing clip to insert it **before or after**
  that clip. Drag either the song name or its **+** button; the dialog names
  both songs and shows the shift in bars. Following clips on all four tracks
  move with their tempo points and every automation curve. The existing clip
  is kept, **Cancel** leaves the mix untouched, and **Ctrl+Z** undoes the entire
  insertion in one step.
- Find a song with the discreet **magnifier below Undo/Redo**. Search by title,
  artist or filename, ignoring case and accents. Results distinguish each use
  of a song by its sequence number, track and visible starting bar, including
  trimmed clips. Select a result to bring it into view and highlight it;
  vertical scrolling reaches its track too. Playback keeps its current
  position. Arrow keys and Enter select a result; Escape closes the search.
- Beat/bar snapping keeps downbeats aligned while clips move horizontally or
  vertically — even during playback.
- Scroll vertically through the tracks with the mouse wheel. The transport and
  horizontal navigator stay visible while clips, automation and track controls
  scroll together.
- Zoom with Ctrl + wheel or the R/T keys; use Shift + wheel to scroll along the
  timeline.
- Zoom out to see the full mix and its automation. The playhead moves across
  the overview. Zoom in and the timeline scrolls under a centered playhead.
- Click the timeline or drag the horizontal navigator to seek. Switching
  apps ends the drag. Jump to a new section to
  hear its automation without echoes from the previous section.
- Drag clips, trim either edge, split a clip, remove it, or undo/redo up to
  fifty edits. Undo restores a clip whole, its separated voices and its bake
  included — deleting one and changing your mind costs nothing.
- Make a clip loopable with its `∞` key. Its two edges then repeat it instead
  of trimming it: drag either one out and the pattern fills the space, on the
  beat, as many times as it takes. The last turn stops where you let go rather
  than at the next repeat. Turning looping off leaves the clip exactly as it
  was.
- Mute a single clip with its `M` key, without touching the two clips beside
  it on the same track. Nothing is destroyed: its EQ, the automation drawn over
  it and its bake stay put and come back untouched. Split a muted clip and
  both halves stay silent until you unmute them independently. Muting every
  clip keeps the playhead moving in silence.
- On long sets, MixCanvas prepares upcoming clips and loop repeats in the
  background and releases their audio buffers when they finish. Only repeats
  near the visible timeline need waveform drawing. If a file becomes
  unreadable during playback, a warning names it. Mute the affected clip
  to keep working on the rest of the mix.
- Right-click a clip to duplicate it, exactly as it is trimmed. The copy never
  displaces anything: it goes to a free track at the same beats when there is
  one, otherwise immediately beside the clip, and says so plainly when there is
  no room.
- Floating Mute and Solo controls per lane.
- Global tempo map with draggable tempo targets. Between two targets the tempo
  moves in whole-beat steps rather than sliding continuously, so a tempo change
  lands on a beat where the transient hides it instead of drifting audibly.
- Right-click a tempo target to set the speed that clip plays at, without
  touching the track's analysed BPM.
- Right-click a track in the Library, or a clip on the timeline, to shift its
  downbeat a beat either way — for when analysis puts the bar line on the 2 or
  the 3. The grid is right, it is only turned; the tempo does not move.
- Clips with tempo matching enabled follow the project tempo through
  pitch-preserving stereo-linked time-stretching, rather than varispeed,
  across a safe 0.5×–2× range. Songs marked **FREE** play at original speed
  without time-stretching; durations, waveforms, trims, loops and bounces use
  that playback mode. A mode change that would overlap clips on the same
  track is refused until there is enough room.
- Play/Pause transport, Spacebar control, optional Autoplay, and live timeline
  editing without pre-rendering the entire set.

## Automation and transitions

MixCanvas lets you draw transitions directly where they happen.

- Volume automation from −∞ dB to +12 dB, on a fader taper rather than a
  ruler: half way down the lane is −10 dB, the way it is on a console, and the
  decibel or two below unity where most of the work happens gets the room it
  needs. Set two consecutive volume nodes to −∞ to silence just that
  stretch of the track without cutting off existing reverb or delay tails.
- Pan automation with a constant-power pan law.
- Smart Filter automation: draw high-pass or low-pass sweeps as visual curves,
  reshape them, and remove them with a right click.
- **Nodes** are for exact, individual control points: place, move, or delete a
  specific value at a specific beat.
- **Draw** is for a complete musical gesture. Drag across a range to create a
  step, sine, or triangle Volume/Pan movement with its own period and shape.
  It appears as one clean curve, can be deleted in one action, and does not
  clutter the timeline with hundreds of visible nodes.
- Under the hood, Draw still preserves the detailed automation points required
  by the audio engine. The simplified line is only a clearer way to edit it.
- Automation belongs to the lane. Volume and pan nodes within a moved clip
  follow it; filter and Mix FX automation keep their timeline positions during
  an ordinary clip move. Inserting a song before or after another shifts all
  following automation across all four tracks with the mix. Removing a clip
  clears only the automation that was its own, without touching a neighbour's.

## Play effects by hand

Five pads per track sit in the console, beside the transport. Hold one while
the mix runs and the effect goes onto that track; let go and the pass is
written onto the timeline as automation you can keep, undo, or replay over.
Nothing to open and nothing to put away.

<p align="center">
  <img src="assets/screenshots/mix-fx.png" width="344"
       alt="The Mix FX bay with per-track reverb, flange, crush, delay, and eraser pads. Delay is lit orange on A and reverb lit purple on B.">
  <br>
  <em>Five pads per track, in the console beside the transport. A pad lights
  while its effect is sounding — here delay on A and reverb on B.</em>
</p>

- **Reverb** — a shared room. Bright and generous, sitting well behind the
  music.
- **Flange** — a comb filter sweeping across the track, ping-ponging in stereo.
- **Crush** — eight-bit quantisation with sample-and-hold aliasing, replacing
  the track while you hold it.
- **Delay** — a dotted-eighth echo that follows the project tempo, so it stays
  on the beat even through a tempo ramp. It bounces from one ear to the other
  and each repeat comes back darker. Hold it, cut the track, and the echo
  carries the transition.
- Reverb, flange, and delay sit on sends, so their tails keep ringing after you
  release the pad. Crush sits inline, and the other three are taken after it —
  you hear the room around the crushed sound.
- The pass draws itself while you play it: a coloured band grows from where you
  pressed and follows the playhead. Purple for reverb, green for flange,
  magenta for crush, orange for delay. Where two overlap, the region is hatched
  in both colours.
- An eraser pad on each track wipes every effect it sweeps over, in one undoable
  step. The track falls silent under it as you go, so you hear what you are
  removing while you remove it. Edit a pass while paused, undo it or redo it,
  and you'll hear the change the next time you press Play.
- A pad lights whenever its effect is sounding — under your finger, or under the
  playhead when a recorded pass plays back.
- The pads have no keyboard shortcuts. With a mouse that means one effect at a
  time, which is the honest trade: the fifteen shortcuts they used to carry
  collided with the timeline's own.

## Sound and mix tools

- High-definition stereo waveform display with peak and RMS detail, adapted to
  the current zoom level.
- Four-band EQ on every clip, adjustable during playback: high-pass, two
  parametric bells, low-pass, and an output gain. The graph shows what the
  filters do, so the bells keep their full range however far the clip's gain is
  pushed. Close the EQ to keep your last adjustment. One Undo restores all
  the settings you started with.
- Sidechain compression on four tracks: the chain key cycles through off, key
  and ducking, so you pick which clip pumps under the source and which one
  stays untouched. The key plays normally until it overlaps an audible
  clip marked **Duck**. During the overlap, it acts as a silent trigger.
  Only marked clips and their sends dip. Reverb, flange and delay tails
  already ringing keep playing naturally.
- Master Glue Compressor with console colour and saturation, on from the start.
  A console bus has its glue and its colour all the time; finding them behind a
  switch means mixing a while without, then rebalancing once they come in.
- **LIMIT** protects stereo playback without boosting the mix. The mastering
  limiter for Bounce Mix is separate.
- Vintage stereo meters show the output **after LIMIT**. Amber **GR** means
  the limiter is reducing gain. Red **OL** means a peak still exceeded the
  ceiling, which can happen during the limiter's 2 ms attack.
- All decoding, time-stretching, automation, mixing, and processing run in
  float32 at the audio device's native sample rate.

| Per-clip EQ | Reversible Bake |
|---|---|
| ![Four-band Clip EQ with high-pass, two parametric bells, low-pass, and gain controls](assets/screenshots/clip-eq.png) | ![Bake progress dialog while rendering a clip and its effects](assets/screenshots/bake.png) |
| Shape a clip while it plays. | Render a dense clip when you are ready, then undo it at any time. |

## Vocals, instrumentals, and baking

- Separate a clip into Vocals and Instrumental locally with Open-Unmix.
- Choose full track, vocals only, or instrumental only per clip.
- Separation only processes the part of the source used by the clip, not an
  entire song unnecessarily.
- A baked clip separates too, and it is the baked file that gets separated, so
  the voice you get carries the effects you baked in.
- BAKE prints the clip EQ, filter, volume and pan into a 32-bit float stereo
  WAV. Tempo changes, live effects and master processing stay adjustable.
  The fader returns to its usual −4 dB mark, which adds **no further gain**
  on the baked clip. Centered balance preserves both channels.
- UNBAKE restores the original EQ and automation **only in the baked section**
  and replaces edits made there. Split a baked clip and you can unbake either
  half without erasing edits on the other. Volume and pan Draws come back as
  editable strokes. A stroke crossing the boundary becomes separate pieces,
  so **Delete Draw** affects only the piece you choose.
- Older bakes keep their original playback behavior. They restore the stored
  points, but cannot recover Draw links that were never saved. To update a
  bake, save a copy of the project, then UNBAKE and BAKE again.

## Save and export

The Bounce dialog can normalize the complete stereo mix before its mastering
limiter. It measures once, applies one fixed gain across the whole set, and
reports both that gain and the limiter's maximum reduction. The limiter keeps
its format-specific output ceiling; normalization cannot balance individual
tracks for you.

<p align="center">
  <img src="assets/screenshots/bounce.png" width="512"
       alt="The Bounce the mix dialog: WAV and MP3 format cards, an armed Mastering Limiter with threshold, ceiling, and release fields, auto release, and a line reading Lifts the mix by 2.7 dB, then holds it under -1.0 dB.">
  <br>
  <em>One dialog before the render: pick the format, and the limiter tells you
  what it is about to do before it does it.</em>
</p>

- **SAVE** writes a `.mixcanvas` file with your Library, beatgrids, clips,
  trims, EQ, automation and recorded effect passes. It links to the audio.
  Keep your original songs and **MixCanvas Files** with your backups.
- **PACK** creates a separate copy in an **empty folder**, leaving your
  open session untouched. It includes every Library track (even unused
  songs), the clips’ stems and BAKE files. Allow space for all that audio.
  Copy the **whole folder** to the other PC and **LOAD** `Project.mixcanvas`.
  Keep the numbered files inside `Audio` unchanged. If you moved `Audio`
  separately, select it when prompted. MixCanvas checks the contents of
  every file before switching sessions, even when two songs share a name.
- Packed projects use **format 4** and require **MixCanvas 1.9.6 or later**. To update
  a portable copy, PACK again into a different empty folder. To keep editing
  locally, SAVE under a new name and keep the packed audio in place.
  For older projects, use PACK while the original files are still available.
- Save to a new filename to make a variant with its own stems and baked
  clips. MixCanvas checks the copies before replacing the project file.
  Both versions still use the same original songs.
- Older three-track projects open with an empty track D. With SAVE, projects containing a
  song with tempo matching disabled use format 3 and require **MixCanvas 1.9.5
  or later**. Projects with tempo matching enabled for every Library song keep
  format 2, compatible with 1.9.0 or later.
- Bounce Mix protects source audio, stems and baked clips, including media
  kept for Undo. It replaces an existing export only after a successful render.
  If a source cannot be read, the export stops instead of silently dropping it.
- Bounce the complete mix to 16-bit / 44.1 kHz stereo WAV with dither, or to
  44.1 kHz CBR 320 kbps stereo MP3 encoded with LAME at its most thorough
  setting. The mix reaches the encoder in floating point, so an MP3 is never
  built from an already-quantised file.
- **A mastering limiter on the bounce, armed by default.** A brickwall with
  look-ahead: it sees the peak coming and has already lowered the gain when it
  arrives, so nothing gets past the ceiling and transients are limited rather
  than clipped. Uncheck it if you master the file elsewhere. Lowering the threshold lifts the whole mix to the ceiling, and
  the dialog says by how many decibels. Its release can follow the programme —
  quick after a lone peak, slow through a dense passage. Arming it renders
  without the playback safeguard, which would otherwise clip the transients
  first. Choosing MP3 lowers the ceiling a decibel, because a lossy codec
  rebuilds peaks slightly higher than the file it came from.
- The original audio files are never modified.
- The Library only stores references and metadata, and warns when a source file
  was moved or is missing.

## Private and portable by design

MixCanvas makes no network request. BPM detection, waveform generation, vocal
separation, and all audio processing run on your machine.

Download the portable executable to a writable folder and run it there. No
installer is needed. To keep using an existing Library, back it up first,
then put the new executable beside the existing **MixCanvas Files** folder.

MixCanvas keeps the working database, extracted resources and generated media
in **MixCanvas Files** beside the executable. SAVE, PACK and BOUNCE write to
the locations you choose. Use PACK to transfer a project with its audio;
copying the executable and database alone does not transfer your songs.

### Windows requirement

MixCanvas uses the **Microsoft Edge WebView2 Runtime** to display its interface.
It is already included with Windows 11 and most supported Windows 10 systems.
If it has been removed or is unavailable, install the
[WebView2 Runtime](https://developer.microsoft.com/en-us/microsoft-edge/webview2/).
You do not need to install or use the Microsoft Edge browser itself.

The portable build draws with the GPU by default. Software drawing held that
place until 1.6, because WebView2's hardware compositor tore the picture during
a zoom on some drivers; measured again on a one-hour mix, the tearing was gone
and the GPU was plainly the better of the two. If your driver disagrees, the
other two modes are a launch flag away. Audio is native Rust processing in every
render mode.

| Flag | Render mode |
|---|---|
| *(none)* or --gpu | full GPU rendering (default) |
| --gpu-safe | GPU drawing with software compositing |
| --no-gpu | software rendering |

## Build from source

Requirements: Windows, Node.js with Corepack, the Rust toolchain specified by
rust-toolchain.toml, Microsoft C++ Build Tools with **Desktop development with
C++**, and Microsoft Edge WebView2.

    .\install.cmd     # installs project-local dependencies
    .\dev.cmd         # runs the development build
    .\check.cmd       # TypeScript, frontend tests, Rust tests, fmt, and Clippy

Dependencies and caches remain inside the repository: pnpm does not need to be
installed globally and the project does not modify your PATH. The beat-tracking
models are included, so a fresh clone can analyse music without downloading
anything at first launch.

Close MixCanvas before running check.cmd: Windows locks the bundled ONNX Runtime
DLL while the app is open.

For a single-file Windows build, supply the three additional files that are
not tracked in Git. Check them against [the bundled file checksums](THIRD_PARTY_NOTICES.md):

- `src-tauri/resources/onnxruntime.dll`
- `src-tauri/resources/onnxruntime_providers_shared.dll`
- `src-tauri/resources/models/open-unmix-vocals-fp16.onnx`

Then run:

    .\node_modules\.bin\tauri.cmd build --no-bundle -f embed-resources -- --locked

The embed-resources feature packages the interface, analysis models, and ONNX
Runtime into the executable.

## Technology

- Tauri 2, React, TypeScript, and Rust.
- SQLite for the local Library, Timeline, and automation data.
- Symphonia/Rodio for decoding and CPAL for native audio output.
- Beat This! for beat/downbeat analysis and Open-Unmix for stem separation.
- LAME 3.100, compiled in, for MP3 bounces.

For implementation details and design decisions, see
[architecture.md](architecture.md). The architecture notes and source comments
are written in French.

## License

MixCanvas is released under the
[GNU AGPL v3.0 only](LICENSE) (AGPL-3.0-only). You may use, study, share, and
modify it. If you distribute a modified version — including as a network service
— you must make its corresponding source available under the same license.

See [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md) for notices and checksums
for bundled models and binaries.
