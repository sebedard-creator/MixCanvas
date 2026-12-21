//! Référence commune au moteur et à src/lib/sessionReference.test.ts.
//! Aucun fichier utilisateur, modèle de séparation ou périphérique audio.
use crate::{
    audio::{
        self, BounceFormat,
        stems::{StemFiles, write_stereo_wav},
    },
    library::{LibraryStore, normalize_path_key},
    media::MediaProject,
    project,
    stem_job::StemJob,
    timeline::{self, TimelineSnapshot},
};
use rusqlite::{Connection, params};
use serde::Deserialize;
use std::{
    fs,
    path::{Path, PathBuf},
};

#[derive(Deserialize)]
struct Reference {
    version: u32,
    geometry: Geometry,
    mix: Mix,
}

fn reference() -> Reference {
    let fixture: Reference =
        serde_json::from_str(include_str!("../tests/fixtures/session-v1.json")).unwrap();
    assert_eq!(fixture.version, 1);
    fixture
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Geometry {
    initial_bpm: f64,
    points: Vec<Target>,
    clock: Vec<Instant>,
    anchor: i64,
    cases: Vec<Case>,
}

#[derive(Deserialize)]
struct Target {
    beat: i64,
    bpm: f64,
}
#[derive(Deserialize)]
struct Instant {
    beat: f64,
    seconds: f64,
    bpm: f64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Case {
    name: String,
    matched: bool,
    bpm: f64,
    duration_ms: i64,
    first_beat_ms: i64,
    trim: [f64; 2],
    lead: f64,
    tail: f64,
    turns: Vec<Turn>,
}

#[derive(Deserialize)]
struct Turn {
    start: f64,
    end: f64,
    trim: [f64; 2],
}

struct Scratch(PathBuf);
impl Scratch {
    fn new() -> Self {
        let path =
            std::env::temp_dir().join(format!("mixcanvas-reference-{}", uuid::Uuid::new_v4()));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn near(actual: f64, expected: f64, label: &str) {
    assert!(
        (actual - expected).abs() < 1e-9,
        "{label}: {actual} != {expected}"
    );
}

#[test]
fn shared_geometry_reaches_the_transport_and_each_rendered_turn() {
    let g = reference().geometry;
    let temp = Scratch::new();
    let source = temp.0.join("timing.wav");
    write_stereo_wav(&source, &[0.0; 128], &[0.0; 128]).unwrap();
    for case in g.cases {
        let store = LibraryStore::open(Path::new(":memory:")).unwrap();
        let db = &store.connection;
        db.execute(
            "UPDATE project_settings SET project_bpm=?1",
            [g.initial_bpm],
        )
        .unwrap();
        db.execute("INSERT INTO library_tracks
            (file_path,path_key,file_name,duration_ms,sample_rate,channels,bpm,first_beat_ms,analysis_status,tempo_matching_enabled)
            VALUES (?1,?1,'timing.wav',?2,44100,2,?3,?4,'analyzed',?5)",
            params![source.to_str().unwrap(),case.duration_ms,case.bpm,case.first_beat_ms,case.matched]).unwrap();
        db.execute(
            "INSERT INTO timeline_clips(library_track_id,lane,anchor_beat,tempo_anchor_beat,
            trim_start_beats,trim_end_beats,looping,loop_lead_beats,loop_tail_beats)
            VALUES (1,0,?1,?1,?2,?3,?4,?5,?6)",
            params![
                g.anchor,
                case.trim[0],
                case.trim[1],
                case.lead + case.tail > 0.0,
                case.lead,
                case.tail
            ],
        )
        .unwrap();
        // Des clips muets pilotent la carte sans ajouter de tours audibles.
        db.execute("INSERT INTO library_tracks
            (file_path,path_key,file_name,duration_ms,sample_rate,channels,bpm,first_beat_ms,analysis_status)
            VALUES ('marker.wav','marker.wav','marker.wav',500,44100,2,120,0,'analyzed')",[]).unwrap();
        for point in &g.points {
            db.execute("INSERT INTO timeline_clips(library_track_id,lane,anchor_beat,tempo_anchor_beat,tempo_target_bpm,muted)
                VALUES (2,1,?1,?1,?2,1)",params![point.beat,point.bpm]).unwrap();
        }

        let snapshot = timeline::snapshot(db).unwrap();
        let clip = &snapshot.clips[0];
        near(clip.visual_start_beat, case.turns[0].start, &case.name);
        near(
            clip.visual_end_beat,
            case.turns.last().unwrap().end,
            &case.name,
        );
        let (clock, end) = timeline::project_timing(db).unwrap();
        let plan = timeline::render_plan(db).unwrap();
        near(plan.end_beat, end, &case.name);
        for map in [&clock, &plan.tempo_map] {
            for t in &g.clock {
                near(map.bpm_at_beat(t.beat), t.bpm, &case.name);
                near(map.seconds_at_beat(t.beat), t.seconds, &case.name);
                near(map.beat_at_seconds(t.seconds), t.beat, &case.name);
            }
        }
        assert_eq!(plan.clips.len(), case.turns.len(), "{}", case.name);
        for (part, turn) in plan.clips.iter().zip(case.turns) {
            let first = part.visual_start_beat;
            let end = if part.tempo_matching_enabled {
                first + part.duration_beats
            } else {
                clock.beat_at_seconds(
                    clock.seconds_at_beat(first) + part.duration_beats * 60.0 / part.source_bpm,
                )
            };
            near(first, turn.start, &case.name);
            near(end, turn.end, &case.name);
            near(part.trim_start_beats, turn.trim[0], &case.name);
            near(part.trim_end_beats, turn.trim[1], &case.name);
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Mix {
    bpm: f64,
    sample_rate: u32,
    frames: usize,
    lanes: [Lane; 4],
    vox_hz: [f64; 2],
    instrumental_hz: [f64; 2],
    volume_b: [(f64, f64); 3],
    pan_d: [(f64, f64); 3],
    eq_gain_d: f64,
}

#[derive(Deserialize)]
struct Lane {
    name: String,
    hz: [f64; 2],
    bpm: f64,
}

fn tone(hz: f64, frame: usize, rate: u32) -> f64 {
    0.11 * (std::f64::consts::TAU * hz * frame as f64 / rate as f64).sin()
}

impl Mix {
    fn channels(&self, hz: [f64; 2]) -> [Vec<f32>; 2] {
        hz.map(|frequency| {
            (0..self.frames)
                .map(|i| tone(frequency, i, self.sample_rate) as f32)
                .collect()
        })
    }

    fn setup(&self, db: &mut Connection, dir: &Path) -> [i64; 4] {
        timeline::set_limiter_enabled(db, false).unwrap();
        timeline::set_compressor_enabled(db, false).unwrap();
        let mut ids = [0; 4];
        for (i, lane) in self.lanes.iter().enumerate() {
            let source = dir.join(format!("{}.wav", lane.name));
            let [l, r] = self.channels(lane.hz);
            write_stereo_wav(&source, &l, &r).unwrap();
            // La grille manuelle de D doit l'emporter sur la détection.
            db.execute(
                "INSERT INTO library_tracks
                (file_path,path_key,file_name,duration_ms,sample_rate,channels,bpm,first_beat_ms,
                 manual_bpm,manual_first_beat_ms,analysis_status,tempo_matching_enabled)
                VALUES (?1,?2,?3,1000,?4,2,?5,?6,?7,?8,'analyzed',?9)",
                params![
                    source.to_str().unwrap(),
                    normalize_path_key(&source),
                    format!("{}.wav", lane.name),
                    self.sample_rate,
                    if i == 3 { 119.0 } else { lane.bpm },
                    if i == 3 { 170 } else { 0 },
                    (i == 3).then_some(lane.bpm),
                    (i == 3).then_some(0),
                    i != 1
                ],
            )
            .unwrap();
            let track = db.last_insert_rowid();
            ids[i] = timeline::add_clip(db, track, Some(0.0), Some(i as i64))
                .unwrap()
                .clips[i]
                .id;
        }
        let stems = dir.join("stems");
        let job = StemJob::start(db, ids[0], stems.clone()).unwrap();
        let [vl, vr] = self.channels(self.vox_hz);
        let [il, ir] = self.channels(self.instrumental_hz);
        let pair = StemFiles::stage(&stems, "A", [&vl, &vr], [&il, &ir], 0, self.frames).unwrap();
        job.commit(db, &stems, pair, "vocals").unwrap();

        let job = timeline::prepare_bake(db, ids[2]).unwrap();
        let path = dir.join("C-bake.wav");
        let wav = audio::render_bake(&job.spec.plan, path.clone(), &mut |_| {}).unwrap();
        timeline::commit_bake(db, &job, path.to_str().unwrap(), None).unwrap();
        wav.publish();
        timeline::draw_volume_shape(db, 1, 0.0, 2.0, &self.volume_b, "triangle", 2.0).unwrap();
        timeline::draw_pan_shape(db, 3, 0.0, 2.0, &self.pan_d, "triangle", 2.0).unwrap();
        timeline::save_clip_eq(
            db,
            ids[3],
            &timeline::ClipEqSettings {
                enabled: Some(true),
                high_pass_hz: 20.0,
                low_pass_hz: 20000.0,
                peak_hz: None,
                peak_gain_db: None,
                peak_q: None,
                peak2_hz: None,
                peak2_gain_db: None,
                peak2_q: None,
                gain_db: Some(self.eq_gain_d),
            },
        )
        .unwrap();
        ids
    }

    // Oracle indépendant des lecteurs, du découpage et des courbes du moteur.
    // 1 s de quatre voix, puis (après Duplicate) 1 s vide et le VOX seul.
    fn expected(&self, frame: usize, channel: usize) -> f64 {
        let second = frame / self.frames;
        let local = frame % self.frames;
        let triangle = 1.0 - (2.0 * local as f64 / self.frames as f64 - 1.0).abs();
        let mut sample = 0.0;
        for (i, lane) in self.lanes.iter().enumerate() {
            if second != 0 && !(second == 2 && i == 0) {
                continue;
            }
            let hz = if i == 0 { self.vox_hz } else { lane.hz };
            let raw = tone(hz[channel], local, self.sample_rate);
            let value = (raw * 32767.0).round() / 32768.0;
            let mut gain_db = -4.0;
            let mut pan = 0.0;
            if i == 1 {
                gain_db += triangle * (self.volume_b[1].1 + 4.0);
            }
            if i == 3 {
                gain_db += self.eq_gain_d;
                pan = triangle * self.pan_d[1].1;
            }
            let angle = (pan + 1.0) * std::f64::consts::FRAC_PI_4;
            let side = if channel == 0 {
                angle.cos()
            } else {
                angle.sin()
            };
            sample += value * 10_f64.powf(gain_db / 20.0) * side;
        }
        sample * 32767.0
    }

    fn pcm(&self, db: &Connection, dir: &Path, stage: &str, duplicate: bool) -> Vec<u8> {
        let plan = timeline::render_plan(db).unwrap();
        let path = dir.join(format!("{stage}.wav"));
        audio::bounce_timeline(&plan, &path, BounceFormat::Wav, None, &mut |_| {}).unwrap();
        let wav = fs::read(path).unwrap();
        assert_eq!(&wav[20..24], &[1, 0, 2, 0], "{stage}: PCM stéréo");
        assert_eq!(&wav[24..28], &self.sample_rate.to_le_bytes());
        assert_eq!(&wav[34..36], &16_u16.to_le_bytes());
        assert_eq!(&wav[36..40], b"data");
        let pcm = &wav[44..];
        assert_eq!(
            pcm.len(),
            4 * self.frames * if duplicate { 3 } else { 1 },
            "{stage}: length"
        );
        for (i, pair) in pcm.chunks_exact(2).enumerate() {
            let actual = i16::from_le_bytes([pair[0], pair[1]]) as f64;
            let expected = self.expected(i / 2, i % 2);
            // Un LSB de dither, un demi d'arrondi et la marge des calculs f32.
            assert!(
                (actual - expected).abs() <= 2.0,
                "{stage}: frame {}, channel {}: {actual}, expected {expected}",
                i / 2,
                i % 2
            );
        }
        pcm.to_vec()
    }
}

#[derive(Clone, Copy)]
enum Stage {
    Initial,
    Duplicate,
    Split,
}

struct Baseline {
    media: [Vec<u8>; 4],
    automation: serde_json::Value,
}

fn automation(db: &Connection, split: bool) -> serde_json::Value {
    let mut project = serde_json::to_value(project::collect(db).unwrap()).unwrap();
    for field in ["tracks", "clips", "mediaId"] {
        project.as_object_mut().unwrap().remove(field);
    }
    // UNBAKE doit pouvoir restaurer chaque moitié sans toucher l'autre.
    // Vérifier les deux raccords de C, puis comparer tout le reste à l'original.
    if split {
        for (field, key, expected) in [
            ("volumeNodes", "gainDb", -4.0),
            ("panNodes", "value", 0.0),
            ("filterNodes", "value", 0.0),
        ] {
            let nodes = project[field].as_array_mut().unwrap();
            let mut edges = Vec::new();
            nodes.retain(|node| {
                let beat = node["beat"].as_f64().unwrap();
                if node["lane"] != 2 || beat <= 0.0 || beat >= 2.0 {
                    return true;
                }
                assert_eq!(node[key], expected);
                assert!(node["drawGroupId"].is_null());
                if field == "filterNodes" {
                    assert_eq!(node["tension"], 0.0);
                }
                edges.push(beat);
                false
            });
            assert_eq!(edges.len(), 2, "{field}");
            near(edges[0], 1.0 - 2.0 / 44100.0, field);
            near(edges[1], 1.0, field);
        }
    }
    project
}

fn restore(db: &mut Connection, target: &TimelineSnapshot) {
    let mut small = target.clone();
    for c in &mut small.clips {
        c.waveform = None;
    }
    let json = serde_json::to_vec(&small).unwrap();
    timeline::restore_snapshot(db, &serde_json::from_slice(&json).unwrap()).unwrap();
}

impl Baseline {
    fn check(&self, mix: &Mix, db: &Connection, dir: &Path, name: &str, stage: Stage) -> Vec<u8> {
        let snapshot = timeline::snapshot(db).unwrap();
        let render = timeline::render_plan(db).unwrap();
        let (clock, end) = timeline::project_timing(db).unwrap();
        let extended = !matches!(stage, Stage::Initial);
        let split = matches!(stage, Stage::Split);
        let expected_end = if extended { 6.0 } else { 2.0 };
        near(end, expected_end, name);
        near(render.end_beat, expected_end, name);
        assert_eq!(render.audible_lane_mask, 15);
        assert_eq!(
            render.clips.len(),
            4 + usize::from(extended) + usize::from(split)
        );
        assert_eq!(snapshot.clips.len(), render.clips.len());
        assert_eq!(snapshot.project_bpm, mix.bpm);
        for step in 0..=expected_end as u32 * 4 {
            let beat = f64::from(step) / 4.0;
            near(clock.seconds_at_beat(beat), beat * 0.5, name);
            near(render.tempo_map.seconds_at_beat(beat), beat * 0.5, name);
        }
        for (clip, play) in snapshot.clips.iter().zip(&render.clips) {
            let lane = clip.lane as usize;
            assert_eq!(clip.file_name, format!("{}.wav", mix.lanes[lane].name));
            assert_eq!(clip.bpm, Some(mix.lanes[lane].bpm));
            assert_eq!(clip.first_beat_ms, Some(0));
            assert_eq!(clip.tempo_matching_enabled, lane != 1);
            assert_eq!(play.tempo_matching_enabled, clip.tempo_matching_enabled);
            assert_eq!(clip.is_baked, lane == 2);
            assert_eq!(play.printed_stereo, lane == 2);
            assert_eq!(clip.has_stems, lane == 0);
            assert_eq!(clip.stem, if lane == 0 { "vocals" } else { "full" });
            assert_eq!(
                clip.eq_settings.as_ref().and_then(|eq| eq.gain_db),
                (lane == 3).then_some(mix.eq_gain_d)
            );
            assert_eq!(play.id, clip.id);
            assert_eq!(play.lane, clip.lane);
            assert_eq!(play.eq_settings, clip.eq_settings);
            assert!(
                fs::read(&play.file_path).unwrap() == self.media[lane],
                "{name}: wrong audio on lane {lane}: {}",
                play.file_path
            );
            if split && lane == 2 {
                assert_eq!(clip.duration_beats, 1.0);
                near(clip.trim_start_beats, clip.visual_start_beat, name);
                near(clip.trim_end_beats, 2.0 - clip.visual_end_beat, name);
            }
        }
        assert_eq!(automation(db, split), self.automation, "{name}: automation");
        mix.pcm(db, dir, name, extended)
    }
}

#[test]
fn four_lanes_keep_their_grid_media_automation_and_stereo_pcm_through_edits_and_transfer() {
    let mix = reference().mix;
    let temp = Scratch::new();
    let dir = &temp.0;
    let mut store = LibraryStore::open(Path::new(":memory:")).unwrap();
    let db = &mut store.connection;
    let ids = mix.setup(db, dir);
    let original = timeline::snapshot(db).unwrap();
    assert_eq!(original.draw_groups.len(), 2);
    let plan = timeline::render_plan(db).unwrap();
    let media = std::array::from_fn(|i| fs::read(&plan.clips[i].file_path).unwrap());
    let baseline = Baseline {
        media,
        automation: automation(db, false),
    };
    let initial = baseline.check(&mix, db, dir, "original", Stage::Initial);
    let duplicated = timeline::duplicate_clip(db, ids[0]).unwrap();
    let extended = baseline.check(&mix, db, dir, "duplicate", Stage::Duplicate);
    let compare = |actual: &[u8], expected: &[u8], name: &str| {
        assert_eq!(actual.len(), expected.len());
        for (i, (a, b)) in actual
            .chunks_exact(2)
            .zip(expected.chunks_exact(2))
            .enumerate()
        {
            assert_eq!(a, b, "{name}: frame {}, channel {}", i / 2, i % 2);
        }
    };
    compare(&extended[..initial.len()], &initial, "duplicate");
    let split = timeline::split_timeline_clip(db, ids[2], 1.0).unwrap();
    let cut = baseline.check(&mix, db, dir, "split", Stage::Split);
    compare(&cut, &extended, "split");
    let check = |db: &Connection, name: &str, stage: Stage| {
        let actual = baseline.check(&mix, db, dir, name, stage);
        let expected = match stage {
            Stage::Initial => &initial,
            Stage::Duplicate => &extended,
            Stage::Split => &cut,
        };
        compare(&actual, expected, name);
    };
    restore(db, &duplicated);
    check(db, "undo-split", Stage::Duplicate);
    restore(db, &original);
    check(db, "undo-duplicate", Stage::Initial);
    restore(db, &duplicated);
    check(db, "redo-duplicate", Stage::Duplicate);
    restore(db, &split);
    check(db, "redo-split", Stage::Split);
    let path = dir.join("session.mixcanvas");
    let draft = MediaProject::draft();
    draft
        .save(db, &dir.join("media"), &draft.saved_as(&path))
        .unwrap();
    check(db, "save", Stage::Split);
    let mut fresh = LibraryStore::open(Path::new(":memory:")).unwrap();
    let db = &mut fresh.connection;
    project::apply(db, &project::read_from(&path).unwrap()).unwrap();
    check(db, "load", Stage::Split);
    let copy = dir.join("packed");
    fs::create_dir(&copy).unwrap();
    let packed = project::portable::pack(project::collect(db).unwrap(), &copy, |_, _| {}).unwrap();
    let moved = dir.join("transféré");
    fs::rename(&copy, &moved).unwrap();
    let mut other = LibraryStore::open(Path::new(":memory:")).unwrap();
    let db = &mut other.connection;
    project::apply(
        db,
        &project::read_from(&moved.join(packed.file_name().unwrap())).unwrap(),
    )
    .unwrap();
    check(db, "relocated", Stage::Split);
    for clip in timeline::render_plan(db).unwrap().clips {
        assert!(Path::new(&clip.file_path).starts_with(moved.join("Audio")));
    }
}
