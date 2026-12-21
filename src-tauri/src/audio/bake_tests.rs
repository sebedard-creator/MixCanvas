//! Comparaison de la sortie du moteur, sans périphérique ni limiteur.
use super::{
    bounce::{BOUNCE_SAMPLE_RATE, render_bake},
    stems::write_stereo_wav,
    timeline::prepare_timeline,
};
use crate::{
    library::LibraryStore,
    timeline::{self, ClipEqSettings},
};
use std::{
    fs,
    path::{Path, PathBuf},
};

struct Mix {
    store: LibraryStore,
    dir: PathBuf,
    id: i64,
}

impl Drop for Mix {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

impl Mix {
    fn new() -> Self {
        let dir =
            std::env::temp_dir().join(format!("mixcanvas-bake-test-{}", uuid::Uuid::new_v4()));
        fs::create_dir(&dir).unwrap();
        let path = dir.join("stereo.wav");
        let tone = |hz: f32| {
            (0..BOUNCE_SAMPLE_RATE)
                .map(|i| {
                    0.2 * (std::f32::consts::TAU * hz * i as f32 / BOUNCE_SAMPLE_RATE as f32).sin()
                })
                .collect::<Vec<_>>()
        };
        write_stereo_wav(&path, &tone(440.0), &tone(707.0)).unwrap();
        let mut store = LibraryStore::open(Path::new(":memory:")).unwrap();
        let db = &mut store.connection;
        db.execute("INSERT INTO library_tracks
            (file_path,path_key,file_name,duration_ms,sample_rate,channels,bpm,first_beat_ms,beat_count,analysis_status)
            VALUES (?1,?1,'stereo.wav',1000,44100,2,120,0,2,'analyzed')",
            [path.to_string_lossy()]).unwrap();
        db.execute(
            "UPDATE project_settings SET project_bpm=120, limiter_enabled=0, compressor_enabled=0",
            [],
        )
        .unwrap();
        let id = timeline::add_clip(db, 1, Some(0.0), Some(0)).unwrap().clips[0].id;
        Self { store, dir, id }
    }

    fn eq(&self, db: f64) {
        let settings: ClipEqSettings = serde_json::from_value(serde_json::json!({
            "highPassHz":20.0,"lowPassHz":20000.0,"gainDb":db,"enabled":true
        }))
        .unwrap();
        timeline::save_clip_eq(&self.store.connection, self.id, &settings).unwrap();
    }

    fn audio(&self) -> Vec<f32> {
        let plan = timeline::render_plan(&self.store.connection).unwrap();
        let mut source = prepare_timeline(&plan, true, BOUNCE_SAMPLE_RATE).unwrap();
        source.disable_monitor_bound_for_bounce();
        let samples = source.by_ref().collect();
        source.check_read_errors().unwrap();
        samples
    }

    fn bake(&mut self) {
        let db = &mut self.store.connection;
        let job = timeline::prepare_bake(db, self.id).unwrap();
        let path = self.dir.join("print.wav");
        let output = render_bake(&job.spec.plan, path.clone(), &mut |_| {}).unwrap();
        timeline::commit_bake(db, &job, &path.to_string_lossy(), None).unwrap();
        output.publish();
    }
}

fn silent_middle(mix: &Mix) {
    let db = &mix.store.connection;
    for beat in [0.5, 1.5] {
        let added = timeline::add_volume_node(db, 0, beat).unwrap();
        let node = added.volume_nodes.iter().find(|n| n.beat == beat).unwrap();
        timeline::move_volume_node(db, node.id, beat, None).unwrap();
    }
}

#[test]
fn volume_silence_matches_dither_only_in_the_bounce() {
    use super::{BounceFormat, bounce_timeline};
    let mix = Mix::new();
    silent_middle(&mix);
    let db = &mix.store.connection;
    let mut plan = timeline::render_plan(db).unwrap();
    // 120 BPM, 44.1 kHz stereo: beats 0.5..=1.5 span 250..=750 ms.
    let start = BOUNCE_SAMPLE_RATE as usize / 2;
    let end = start * 3 + 2;
    let pcm = mix.audio();
    let inside = &pcm[start..end];
    for ch in 0..2 {
        assert!(rms(&pcm[..start], ch) > 0.01);
        assert!(rms(&pcm[end..], ch) > 0.01);
        eprintln!("channel {ch}: RMS before dither = {:.10}", rms(inside, ch));
    }
    let bounce = |plan: &timeline::TimelineRenderPlan, name: &str| {
        let path = mix.dir.join(name);
        bounce_timeline(plan, &path, BounceFormat::Wav, None, &mut |_| {}).unwrap();
        let bytes = fs::read(path).unwrap();
        assert_eq!(&bytes[36..40], b"data");
        bytes[44 + start * 2..44 + end * 2].to_vec()
    };
    let output = bounce(&plan, "automation.wav");
    plan.audible_lane_mask = 0;
    let reference = bounce(&plan, "muted.wav");
    assert!(inside.iter().all(|&sample| sample == 0.0));
    assert!(reference.iter().any(|&byte| byte != 0));
    assert!(
        output == reference,
        "WAV must contain only the same dither as Mute"
    );
}

#[test]
fn volume_silence_stops_crush_from_holding_audio_across_the_cut() {
    let mix = Mix::new();
    silent_middle(&mix);
    let mut plan = timeline::render_plan(&mix.store.connection).unwrap();
    // A one-frame drop just after Crush latched a nonzero sample. Its
    // hold lasts several frames and must not feed the muted range.
    plan.volume_nodes[0].beat = 0.5 - 0.00005;
    plan.bitcrush_nodes.push(timeline::TimelineReverbNode {
        id: 1,
        lane: 0,
        beat: 0.0,
        value: 1.0,
    });
    let mut source = prepare_timeline(&plan, true, BOUNCE_SAMPLE_RATE).unwrap();
    let start = BOUNCE_SAMPLE_RATE as usize / 2;
    let samples: Vec<_> = source.by_ref().take(start + 128).collect();
    source.check_read_errors().unwrap();
    assert!(rms(&samples[..start], 0) > 0.01);
    let peak = samples[start..]
        .iter()
        .map(|s| s.abs())
        .fold(0.0_f32, f32::max);
    assert_eq!(peak, 0.0);
}

#[test]
fn volume_silence_survives_a_baked_split_and_unbake() {
    let mut mix = Mix::new();
    silent_middle(&mix);
    mix.bake();
    let cut = timeline::split_timeline_clip(&mut mix.store.connection, mix.id, 1.0).unwrap();
    for clip in cut.clips {
        timeline::unbake_clip(&mut mix.store.connection, clip.id).unwrap();
    }
    let restored = timeline::snapshot(&mix.store.connection).unwrap();
    let middle: Vec<_> = restored
        .volume_nodes
        .iter()
        .filter(|node| (0.5..=1.5).contains(&node.beat))
        .collect();
    assert!(middle.iter().any(|n| n.beat == 1.0));
    assert!(middle.iter().all(|n| n.gain_db.is_none()), "{middle:?}");
    let start = BOUNCE_SAMPLE_RATE as usize / 2;
    assert!(
        mix.audio()[start..start * 3 + 2]
            .iter()
            .all(|&sample| sample == 0.0)
    );
}

#[test]
fn bake_fidelity_draw_pan_extremes_eq_and_filter() {
    let mut mix = Mix::new();
    let db = &mut mix.store.connection;
    timeline::draw_volume_shape(
        db,
        0,
        0.0,
        2.0,
        &[(0.0, -6.0), (1.0, 1.0), (2.0, -6.0)],
        "triangle",
        2.0,
    )
    .unwrap();
    timeline::draw_pan_shape(
        db,
        0,
        0.0,
        2.0,
        &[(0.0, -1.0), (0.5, -1.0), (1.5, 1.0), (2.0, 1.0)],
        "step",
        2.0,
    )
    .unwrap();
    for (beat, v) in [(0.0, 0.0), (1.0, 0.3), (2.0, 0.0)] {
        db.execute(
            "INSERT INTO timeline_filter_nodes(lane,beat,value,tension) VALUES(0,?1,?2,0.2)",
            [beat, v],
        )
        .unwrap();
    }
    let eq: ClipEqSettings = serde_json::from_value(serde_json::json!({
        "highPassHz":75.0,"lowPassHz":11000.0,"peakHz":440.0,"peakGainDb":-5.0,"peakQ":1.3,
        "peak2Hz":707.0,"peak2GainDb":2.0,"gainDb":-2.0
    }))
    .unwrap();
    timeline::save_clip_eq(db, mix.id, &eq).unwrap();
    let before = mix.audio();
    assert!(rms(&before[..10000], 1) < 1e-6 && rms(&before[78000..], 0) < 1e-6);
    mix.bake();
    compare(&before, &mix.audio());
    let (restored, _) = timeline::unbake_clip(&mut mix.store.connection, mix.id).unwrap();
    assert_eq!(restored.clips[0].eq_settings.as_ref(), Some(&eq));
    compare(&before, &mix.audio());
}

#[test]
fn bake_fidelity_preserves_float_headroom() {
    let mut mix = Mix::new();
    mix.eq(12.0);
    mix.store
        .connection
        .execute("UPDATE timeline_volume_nodes SET gain_db = 12", [])
        .unwrap();
    let before = mix.audio();
    assert!(before.iter().any(|v| v.abs() > 2.0));
    mix.bake();
    let wav = fs::read(mix.dir.join("print.wav")).unwrap();
    assert_eq!(&wav[20..22], &3_u16.to_le_bytes());
    assert_eq!(&wav[34..36], &32_u16.to_le_bytes());
    assert!(crate::analysis::analyze_waveform(&mix.dir.join("print.wav")).is_ok());
    compare(&before, &mix.audio());
}

#[test]
fn bake_fidelity_through_tempo_ramp() {
    let mut mix = Mix::new();
    mix.store
        .connection
        .execute(
            "UPDATE timeline_clips SET tempo_anchor_beat=2,tempo_target_bpm=134",
            [],
        )
        .unwrap();
    mix.eq(-3.0);
    let plan = timeline::render_plan(&mix.store.connection).unwrap();
    assert!(plan.tempo_map.bpm_at_beat(1.0) > 120.0);
    let before = mix.audio();
    mix.bake();
    compare(&before, &mix.audio());
}

#[test]
fn bake_fidelity_new_edits_reopen_undo_and_unbake() {
    let mut mix = Mix::new();
    mix.eq(-6.0);
    let before = mix.audio();
    let raw = timeline::snapshot(&mix.store.connection).unwrap();
    mix.bake();
    let baked = timeline::snapshot(&mix.store.connection).unwrap();
    assert!(baked.clips[0].eq_settings.is_none());
    assert!(
        baked
            .volume_nodes
            .iter()
            .all(|n| n.gain_db == Some(timeline::DEFAULT_TRACK_GAIN_DB))
    );
    timeline::restore_snapshot(&mut mix.store.connection, &raw).unwrap();
    compare(&before, &mix.audio());
    timeline::restore_snapshot(&mut mix.store.connection, &baked).unwrap();
    compare(&before, &mix.audio());
    mix.eq(-3.0);
    let db = &mix.store.connection;
    db.execute(
        "UPDATE timeline_volume_nodes SET gain_db=?1",
        [timeline::DEFAULT_TRACK_GAIN_DB - 2.0],
    )
    .unwrap();
    db.execute("UPDATE timeline_pan_nodes SET value=1", [])
        .unwrap();
    let edited = mix.audio();
    assert!(rms(&edited, 0) < 1e-7);
    assert!((20.0 * (rms(&edited, 1) / rms(&before, 1)).log10() + 5.0).abs() < 0.0001);
    let path = mix.dir.join("project.mixcanvas");
    crate::project::write_to(&mix.store.connection, &path, None).unwrap();
    let file = crate::project::read_from(&path).unwrap();
    mix.store = LibraryStore::open(Path::new(":memory:")).unwrap();
    let opened = crate::project::apply(&mut mix.store.connection, &file).unwrap();
    mix.id = opened.clips[0].id;
    compare(&edited, &mix.audio());
    timeline::unbake_clip(&mut mix.store.connection, mix.id).unwrap();
    compare(&before, &mix.audio());
}

#[test]
fn bake_fidelity_legacy_unchanged_and_missing_wav_uses_raw_pan() {
    let mut mix = Mix::new();
    mix.eq(-6.0);
    let before = mix.audio();
    let db = &mix.store.connection;
    db.execute(
        "INSERT INTO clip_bakes(clip_id,file_path,removed) VALUES (?1,?2,?3)",
        rusqlite::params![
            mix.id,
            mix.dir.join("stereo.wav").to_string_lossy(),
            r#"{"lane":0,"fromBeat":0,"toBeat":2,"volume":[[0,-4],[2,-4]],"pan":[],"filter":[]}"#
        ],
    )
    .unwrap();
    compare(&before, &mix.audio());
    timeline::unbake_clip(&mut mix.store.connection, mix.id).unwrap();
    compare(&before, &mix.audio());
    mix.bake();
    fs::rename(mix.dir.join("print.wav"), mix.dir.join("offline.wav")).unwrap();
    let plan = timeline::render_plan(&mix.store.connection).unwrap();
    assert!(!plan.clips[0].printed_stereo);
    assert_eq!(
        Path::new(&plan.clips[0].file_path),
        mix.dir.join("stereo.wav")
    );
    timeline::unbake_clip(&mut mix.store.connection, mix.id).unwrap();
    compare(&before, &mix.audio());
}

#[test]
fn bake_fidelity_duplicate_and_stem_derived_from_print() {
    let mut mix = Mix::new();
    mix.eq(-5.0);
    let before = mix.audio();
    mix.bake();
    let db = &mut mix.store.connection;
    let dup = timeline::duplicate_clip(db, mix.id).unwrap();
    let copy = dup.clips.iter().find(|c| c.id != mix.id).unwrap().id;
    timeline::set_clip_muted(db, mix.id, true).unwrap();
    compare(&before, &mix.audio());
    let db = &mut mix.store.connection;
    let voice = mix.dir.join("vox.wav");
    fs::copy(mix.dir.join("print.wav"), &voice).unwrap();
    db.execute("INSERT INTO clip_stems(clip_id,kind,file_path,source_from_ms,from_bake) VALUES(?1,'vocals',?2,0,1)",
        rusqlite::params![copy,voice.to_string_lossy()]).unwrap();
    timeline::set_clip_stem(db, copy, "vocals").unwrap();
    assert_eq!(
        Path::new(&timeline::render_plan(db).unwrap().clips[0].file_path),
        voice
    );
    compare(&before, &mix.audio());
    let (raw, _) = timeline::unbake_clip(&mut mix.store.connection, copy).unwrap();
    assert_eq!(
        raw.clips
            .iter()
            .find(|c| c.id == copy)
            .unwrap()
            .eq_settings
            .as_ref()
            .unwrap()
            .gain_db,
        Some(-5.0)
    );
    compare(&before, &mix.audio());
}

#[test]
fn bake_fidelity_shared_edge_keeps_adjacent_raw_clip_at_original_level() {
    for bake_second in [false, true] {
        let mut mix = Mix::new();
        let db = &mut mix.store.connection;
        let second = timeline::add_clip(db, 1, Some(4.0), Some(0)).unwrap();
        let other = second.clips.iter().find(|c| c.id != mix.id).unwrap().id;
        db.execute(
            "UPDATE timeline_clips SET anchor_beat=2,tempo_anchor_beat=2 WHERE id=?1",
            [other],
        )
        .unwrap();
        db.execute("DELETE FROM timeline_volume_nodes WHERE beat=6", [])
            .unwrap();
        db.execute("DELETE FROM timeline_pan_nodes WHERE beat=6", [])
            .unwrap();
        if bake_second {
            mix.id = other;
        }
        let before = mix.audio();
        mix.bake();
        compare(&before, &mix.audio());
    }
}

#[test]
fn split_clip_mute_silences_both_halves_in_the_stereo_mix() {
    for baked in [false, true] {
        let mut mix = Mix::new();
        if baked {
            mix.bake();
        }
        // A second track stays live: measure actual samples, not only flags.
        let db = &mut mix.store.connection;
        timeline::add_clip(db, 1, Some(0.0), Some(1)).unwrap();
        timeline::set_clip_muted(db, mix.id, true).unwrap();
        let reference = mix.audio();
        assert!(rms(&reference, 0) > 0.01 && rms(&reference, 1) > 0.01);
        let cut = timeline::split_timeline_clip(&mut mix.store.connection, mix.id, 1.0).unwrap();
        let right = cut
            .clips
            .iter()
            .find(|c| c.lane == 0 && c.id != mix.id)
            .unwrap()
            .id;
        assert_eq!(mix.audio(), reference);
        let mid = reference.len() / 2;
        for (active, muted) in [(right, mix.id), (mix.id, right)] {
            let db = &mix.store.connection;
            timeline::set_clip_muted(db, muted, true).unwrap();
            timeline::set_clip_muted(db, active, false).unwrap();
            let output = mix.audio();
            let (quiet, loud) = if active == right {
                (0..mid, mid..output.len())
            } else {
                (mid..output.len(), 0..mid)
            };
            assert_eq!(&output[quiet.clone()], &reference[quiet]);
            for ch in 0..2 {
                assert!(rms(&output[loud.clone()], ch) > 1.9 * rms(&reference[loud.clone()], ch));
            }
        }
    }
}

#[test]
fn bake_fidelity_unbaking_one_side_does_not_ramp_the_other() {
    for left in [true, false] {
        let mut mix = Mix::new();
        let db = &mut mix.store.connection;
        timeline::draw_volume_shape(
            db,
            0,
            0.0,
            2.0,
            &[(0.0, -4.0), (0.5, -22.0), (1.5, -16.0), (2.0, -4.0)],
            "triangle",
            2.0,
        )
        .unwrap();
        timeline::draw_pan_shape(
            db,
            0,
            0.0,
            2.0,
            &[(0.0, 0.0), (1.0, 0.7), (2.0, 0.0)],
            "triangle",
            2.0,
        )
        .unwrap();
        mix.bake();
        let cut = timeline::split_timeline_clip(&mut mix.store.connection, mix.id, 1.0).unwrap();
        let right = cut.clips.iter().find(|c| c.id != mix.id).unwrap().id;
        let before = mix.audio();
        timeline::unbake_clip(&mut mix.store.connection, if left { mix.id } else { right })
            .unwrap();
        let after = mix.audio();
        let mid = before.len() / 2;
        let range = if left { mid..before.len() } else { 0..mid };
        compare(&before[range.clone()], &after[range]);
    }
}

fn rms(samples: &[f32], ch: usize) -> f64 {
    (samples
        .iter()
        .skip(ch)
        .step_by(2)
        .map(|s| f64::from(*s).powi(2))
        .sum::<f64>()
        / (samples.len() / 2) as f64)
        .sqrt()
}

fn compare(before: &[f32], after: &[f32]) {
    assert_eq!(before.len(), after.len());
    for ch in 0..2 {
        let a = rms(before, ch);
        let b = rms(after, ch);
        let delta = if a == b { 0.0 } else { 20.0 * (b / a).log10() };
        let err = before
            .iter()
            .zip(after)
            .skip(ch)
            .step_by(2)
            .map(|(a, b)| (a - b).abs())
            .fold(0.0, f32::max);
        eprintln!("channel {ch}: {a:.7} -> {b:.7}, delta {delta:.6} dB, max error {err:.8}");
        assert!(
            err < 0.00001,
            "channel {ch}: {delta:.5} dB, peak error {err}"
        );
    }
}

#[test]
fn bake_fidelity_default() {
    let mut mix = Mix::new();
    let before = mix.audio();
    assert!((rms(&before, 0) - 0.06309).abs() < 0.0001);
    mix.bake();
    compare(&before, &mix.audio());
}

#[test]
fn bake_fidelity_clip_eq() {
    let mut mix = Mix::new();
    mix.eq(-6.0);
    let before = mix.audio();
    mix.bake();
    compare(&before, &mix.audio());
}
