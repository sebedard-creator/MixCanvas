//! Sidechain routing through the playback source and the real WAV writer.
use super::prepare_timeline;
use crate::{
    audio::{BounceFormat, bounce_timeline, stems::write_stereo_wav},
    library::LibraryStore,
    timeline::{self, SidechainRole, TimelineRenderPlan, TimelineReverbNode},
};
use std::{
    f32::consts::TAU,
    fs,
    path::{Path, PathBuf},
};

const RATE: u32 = 44_100;
const A: u8 = 1;
const KEY: u8 = 2;
const SILENT_DUCK: u8 = 4;
const D: u8 = 8;

struct Mix {
    dir: PathBuf,
    store: LibraryStore,
    ids: [i64; 4],
}

impl Drop for Mix {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

impl Mix {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("mixcanvas-duck-{}", uuid::Uuid::new_v4()));
        fs::create_dir(&dir).unwrap();
        let mut store = LibraryStore::open(Path::new(":memory:")).unwrap();
        let db = &mut store.connection;
        db.execute(
            "UPDATE project_settings SET limiter_enabled=0,compressor_enabled=0",
            [],
        )
        .unwrap();
        let mut ids = [0; 4];
        for (lane, id) in ids.iter_mut().enumerate() {
            let name = format!("lane-{lane}.wav");
            let path = dir.join(&name);
            let tone: Vec<_> = (0..RATE)
                .map(|i| {
                    let t = i as f32 / RATE as f32;
                    match lane {
                        0 => 0.2 * (TAU * 440.0 * t).sin(),
                        1 => 0.8 * (TAU * 60.0 * t).sin() * (-32.0 * (t % 0.5)).exp(),
                        2 => 0.0,
                        _ => 0.2 * (TAU * 660.0 * t).sin(),
                    }
                })
                .collect();
            let right: Vec<_> = tone
                .iter()
                .map(|v| if lane == 3 { v * 0.5 } else { *v })
                .collect();
            write_stereo_wav(&path, &tone, &right).unwrap();
            db.execute("INSERT INTO library_tracks
                (file_path,path_key,file_name,duration_ms,sample_rate,channels,bpm,first_beat_ms,beat_count,analysis_status)
                VALUES (?1,?1,?2,1000,44100,2,120,0,2,'analyzed')",
                rusqlite::params![path.to_string_lossy(),name]).unwrap();
            let track = db.last_insert_rowid();
            let added = timeline::add_clip(db, track, Some(0.0), Some(lane as i64)).unwrap();
            *id = added
                .clips
                .iter()
                .find(|c| c.lane == lane as i64)
                .unwrap()
                .id;
        }
        timeline::set_sidechain_role(db, ids[1], SidechainRole::Key).unwrap();
        for id in &ids[2..] {
            timeline::set_sidechain_role(db, *id, SidechainRole::Ducked).unwrap();
        }
        Self { dir, store, ids }
    }

    fn plan(&self, mask: u8) -> TimelineRenderPlan {
        let mut plan = timeline::render_plan(&self.store.connection).unwrap();
        plan.audible_lane_mask = mask;
        plan
    }

    fn wav(&self, plan: &TimelineRenderPlan, name: &str) -> Vec<u8> {
        let path = self.dir.join(name);
        bounce_timeline(plan, &path, BounceFormat::Wav, None, &mut |_| {}).unwrap();
        fs::read(path).unwrap()
    }
}

fn play(plan: &TimelineRenderPlan) -> Vec<f32> {
    let mut source = prepare_timeline(plan, true, RATE).unwrap();
    let samples = source.by_ref().collect();
    source.check_read_errors().unwrap();
    samples
}

fn rms(samples: &[f32]) -> f64 {
    (samples.iter().map(|&v| f64::from(v).powi(2)).sum::<f64>() / samples.len() as f64).sqrt()
}

#[test]
fn unassigned_lane_is_unchanged_in_playback_and_wav() {
    let mix = Mix::new();
    let reference = mix.plan(A);
    let active = mix.plan(A | KEY | SILENT_DUCK);
    let dry = play(&reference);
    let actual = play(&active);
    assert!(rms(&dry) > 0.03);
    let low = actual
        .chunks_exact(882)
        .zip(dry.chunks_exact(882))
        .map(|(a, b)| rms(a) / rms(b))
        .fold(f64::INFINITY, f64::min);
    eprintln!(
        "Minimum reference ratio (10 ms): {low:.6}, {:.6} dB",
        20.0 * low.log10()
    );
    let wav_ok = mix.wav(&reference, "dry.wav") == mix.wav(&active, "active.wav");
    assert!(
        dry == actual && wav_ok,
        "same playback: {}, same WAV: {wav_ok}",
        dry == actual
    );
}

#[test]
fn only_receivers_share_the_stereo_gain() {
    let mix = Mix::new();
    let target = play(&mix.plan(D));
    let ducked = play(&mix.plan(KEY | D));
    let dry = play(&mix.plan(A));
    let all = play(&mix.plan(A | KEY | SILENT_DUCK | D));
    assert!(rms(&ducked[882..1764]) < 0.5 * rms(&target[882..1764]));
    for ((out, plain), pumped) in all.iter().zip(&dry).zip(&ducked) {
        assert!((out - plain - pumped).abs() < 1e-6);
    }
    for (a, b) in ducked.chunks_exact(2).zip(target.chunks_exact(2)) {
        assert!((a[0] * b[1] - a[1] * b[0]).abs() < 1e-7);
    }
}

#[test]
fn mute_and_solo_require_both_key_and_receiver_to_be_audible() {
    let mix = Mix::new();
    let db = &mix.store.connection;
    let key_only = play(&mix.plan(KEY));
    let receiver_only = play(&mix.plan(D));
    let pumping = play(&mix.plan(KEY | D));
    let actual = || play(&timeline::render_plan(db).unwrap());
    timeline::set_lane_solo(db, 1, true).unwrap();
    assert!(actual() == key_only);
    timeline::set_lane_solo(db, 3, true).unwrap();
    assert!(actual() == pumping);
    timeline::set_lane_muted(db, 1, true).unwrap();
    assert!(actual() == receiver_only);
    timeline::set_lane_muted(db, 1, false).unwrap();
    timeline::set_clip_muted(db, mix.ids[3], true).unwrap();
    assert!(actual() == key_only);
    timeline::set_clip_muted(db, mix.ids[3], false).unwrap();
    timeline::set_clip_muted(db, mix.ids[1], true).unwrap();
    assert!(actual() == receiver_only);
}

#[test]
fn key_plays_outside_overlap_and_gain_starts_at_the_first_hit() {
    let mix = Mix::new();
    let mut plan = mix.plan(KEY | D);
    let receiver = plan.clips.iter_mut().find(|c| c.lane == 3).unwrap();
    receiver.visual_start_beat = 0.5;
    receiver.duration_beats = 1.0;
    let audio = play(&plan);
    let key_only = play(&mix.plan(KEY));
    let start = RATE as usize / 2;
    let end = 3 * start;
    assert!(audio[..start] == key_only[..start]);
    assert!(audio[end..] == key_only[end..]);
    // Switch the live mask at a hit that is not on a tempo refresh frame.
    let mut live = prepare_timeline(&mix.plan(D), true, RATE).unwrap();
    let mut samples: Vec<_> = live.by_ref().take(RATE as usize).collect();
    live.set_audible_lane_mask(KEY | D);
    samples.extend(live.by_ref().take(4410));
    live.set_audible_lane_mask(D);
    samples.extend(live);
    let dry = play(&mix.plan(D));
    let middle = RATE as usize;
    assert!(samples[..middle] == dry[..middle]);
    assert!(
        rms(&samples[middle + 882..middle + 1764]) < 0.5 * rms(&dry[middle + 882..middle + 1764])
    );
    assert!(samples[middle + 4410..] == dry[middle + 4410..]);
}

#[test]
fn sends_follow_the_ducked_insert_but_existing_tails_are_not_ducked_again() {
    let mix = Mix::new();
    let mut plan = mix.plan(KEY | D);
    let node = TimelineReverbNode {
        id: 1,
        lane: 3,
        beat: 0.0,
        value: 1.0,
    };
    plan.bitcrush_nodes.push(node);
    let dry = play(&plan);
    // Feed the three effects the actual post-Duck stereo samples. Their
    // returns should reach the master unaffected by subsequent key hits.
    let mut reverb = super::Reverb::new(RATE);
    let mut flanger = super::Flanger::new(RATE);
    let mut delay = super::Delay::new(RATE);
    let delay_samples = 0.5 * super::DELAY_BEATS * RATE as f32;
    let mut expected = dry.clone();
    // Like the engine, start the effect clocks at the first non-zero
    // send. The bitcrusher can hold zero for several leading frames.
    let first = dry
        .chunks_exact(2)
        .position(|f| f[0] != 0.0 || f[1] != 0.0)
        .unwrap();
    for frame in expected[first * 2..].chunks_exact_mut(2) {
        let (left, right) = (frame[0], frame[1]);
        for (l, r) in [
            reverb.process(left, right),
            flanger.process(left, right),
            delay.process(left, right, delay_samples),
        ] {
            frame[0] += l;
            frame[1] += r;
        }
    }
    // The hidden key must not leak into the returns even with all its sends up.
    let key_node = TimelineReverbNode { lane: 1, ..node };
    plan.reverb_nodes = vec![node, key_node];
    plan.flanger_nodes = vec![node, key_node];
    plan.delay_nodes = vec![node, key_node];
    let wet = play(&plan);
    let error = wet
        .iter()
        .zip(&expected)
        .map(|(a, b)| (a - b).abs())
        .fold(0.0_f32, f32::max);
    assert!(error < 1e-6, "peak send error: {error}");
    assert!(wet != dry);
    // Compare the actual 16-bit export to playback, allowing quantization
    // and triangular dither (one and a half LSB in total).
    let bytes = mix.wav(&plan, "effects.wav");
    assert_eq!(&bytes[36..40], b"data");
    assert_eq!(bytes.len(), 44 + wet.len() * 2);
    for (sample, expected) in bytes[44..].chunks_exact(2).zip(&wet) {
        let pcm = i16::from_le_bytes([sample[0], sample[1]]);
        assert!((f32::from(pcm) - expected * 32767.0).abs() <= 1.51);
    }
}

#[test]
fn trigger_does_not_leak_held_key_samples_into_a_silent_overlap() {
    let mix = Mix::new();
    let mut plan = mix.plan(KEY | SILENT_DUCK);
    let receiver = plan.clips.iter_mut().find(|c| c.lane == 2).unwrap();
    receiver.visual_start_beat = 0.05;
    receiver.duration_beats = 1.0;
    plan.filter_nodes.push(timeline::TimelineFilterNode {
        id: 1,
        lane: 1,
        beat: 0.0,
        value: -0.5,
        tension: 0.0,
    });
    plan.bitcrush_nodes.push(TimelineReverbNode {
        id: 1,
        lane: 1,
        beat: 0.0,
        value: 0.5,
    });
    let audio = play(&plan);
    let first = (plan.tempo_map.seconds_at_beat(0.05) * f64::from(RATE)).ceil() as usize * 2;
    assert!(rms(&audio[..first]) > 0.01);
    let peak = audio[first..first + RATE as usize]
        .iter()
        .map(|s| s.abs())
        .fold(0.0_f32, f32::max);
    assert_eq!(peak, 0.0);
}

#[test]
fn brief_overlap_on_one_lane_only_ducks_the_marked_clip() {
    let mix = Mix::new();
    let mut plan = mix.plan(A | KEY | D);
    // Two clips on one lane may overlap by less than 0.05 beats.
    let plain = plan.clips.iter_mut().find(|c| c.lane == 0).unwrap();
    plain.duration_beats = 1.04;
    let receiver = plan.clips.iter_mut().find(|c| c.lane == 3).unwrap();
    receiver.visual_start_beat = 1.0;
    receiver.duration_beats = 1.0;
    let separate = play(&plan);
    plan.clips.iter_mut().find(|c| c.lane == 3).unwrap().lane = 0;
    let same = play(&plan);
    for (a, b) in separate.iter().zip(&same) {
        assert!((a - b).abs() < 1e-6);
    }
}
