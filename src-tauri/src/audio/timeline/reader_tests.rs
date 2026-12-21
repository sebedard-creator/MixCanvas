use super::{TimelineMixSource, prepare_timeline};
use crate::{
    tempo::TempoMap,
    timeline::{TimelineRenderClip, TimelineRenderPlan},
};
use rodio::Source;
use std::time::Duration;

pub(super) const WAV: &str = "pcm24-stereo.wav";
pub(super) const MP3: &str = "tagged-stereo.mp3";
const RATE: u32 = 44_100;
pub(super) const TURN: usize = RATE as usize / 4;

pub(super) fn sequence(files: &[&str], count: usize) -> TimelineMixSource {
    let plan = TimelineRenderPlan {
        project_bpm: 120.0,
        tempo_map: TempoMap::new(120.0, vec![]).unwrap(),
        end_beat: count as f64 * 0.5,
        audible_lane_mask: 1,
        limiter_enabled: false,
        compressor_enabled: false,
        clips: (0..count)
            .map(|i| TimelineRenderClip {
                id: 1,
                lane: 0,
                file_path: format!(
                    "{}/tests/fixtures/audio/{}",
                    env!("CARGO_MANIFEST_DIR"),
                    files[i % files.len()]
                ),
                source_bpm: 120.0,
                tempo_matching_enabled: true,
                first_beat_ms: 0,
                anchor_beat: i as f64 * 0.5,
                visual_start_beat: i as f64 * 0.5,
                duration_beats: 0.5,
                trim_start_beats: 0.0,
                trim_end_beats: 0.0,
                printed_stereo: false,
                is_sidechain_key: false,
                ducks_under_key: false,
                eq_settings: None,
            })
            .collect(),
        volume_nodes: vec![],
        pan_nodes: vec![],
        filter_nodes: vec![],
        reverb_nodes: vec![],
        flanger_nodes: vec![],
        bitcrush_nodes: vec![],
        delay_nodes: vec![],
    };
    prepare_timeline(&plan, true, RATE).unwrap()
}

fn readers(source: &TimelineMixSource) -> usize {
    source.clips.iter().filter(|c| c.reader.is_some()).count()
}

#[test]
fn finished_turns_do_not_retain_their_decoders() {
    for files in [&[WAV][..], &[MP3], &[WAV, MP3]] {
        let mut source = sequence(files, 32);
        let mut peak = 0;
        for _ in 0..32 {
            assert!(source.next().is_some());
            peak = peak.max(readers(&source));
            assert_eq!(source.by_ref().take(TURN * 2 - 1).count(), TURN * 2 - 1);
        }
        source.check_read_errors().unwrap();
        eprintln!("{files:?}: peak {peak}, at end {}", readers(&source));
        assert_eq!(peak, 1);
        assert_eq!(readers(&source), 0);
        source.try_seek(Duration::ZERO).unwrap();
        assert!(source.next().is_some());
        assert_eq!(readers(&source), 1);
    }
}

#[test]
fn playback_warns_once_on_actual_failure_not_on_speculation() {
    let mut source = sequence(&[WAV, MP3], 2);
    source.clips[1].file_path = "missing-prefetch-test.mp3".into();
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    source.playback_errors = Some(tx);
    let engine = super::TimelinePlaybackEngine {
        playback_errors: Some(rx),
        ..Default::default()
    };
    source.look_ahead = Some(super::LookAhead::new(super::ReaderWorker::new().unwrap()));
    source.set_audible_lane_mask(0);
    source.by_ref().take(TURN * 2 + 128).for_each(drop);
    assert!(engine.take_playback_warning().is_none());
    source.set_audible_lane_mask(1);
    source.next().unwrap();
    assert!(
        engine
            .take_playback_warning()
            .unwrap()
            .contains("missing-prefetch-test.mp3")
    );
    source.by_ref().for_each(drop);
    assert!(engine.take_playback_warning().is_none());
    assert!(source.check_read_errors().is_err());
}

#[test]
fn a_live_decode_error_reaches_the_player_and_survives_retirement() {
    let mut source = sequence(&[WAV], 1);
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    source.playback_errors = Some(tx);
    source.next().unwrap();
    source.clips[0].reader.as_mut().unwrap().read_error = Some("failed read".into());
    source.by_ref().for_each(drop);
    assert!(rx.try_recv().unwrap().ends_with(WAV));
    assert!(
        source
            .check_read_errors()
            .unwrap_err()
            .contains("failed read")
    );
}

// Diagnostic only: no sound device or timing assertions in the normal suite.
#[test]
#[ignore = "time 128-frame blocks across real file changes"]
fn profile_reader_transitions() {
    use std::time::Instant;
    const BLOCK: usize = 128;
    let mut source = sequence(&[WAV, MP3], 64);
    source.reader_disposal = Some(super::reader_disposal_queue().unwrap());
    if std::env::var_os("MIXCANVAS_BENCH_LAZY").is_none() {
        source.look_ahead = Some(super::LookAhead::new(super::ReaderWorker::new().unwrap()));
    }
    let mut joins = Vec::new();
    let mut other = Vec::new();
    let budget = Duration::from_secs_f64(BLOCK as f64 / RATE as f64);
    while source.len() >= BLOCK * 2 {
        let start = source.position_sample / 2;
        let now = Instant::now();
        for _ in 0..BLOCK * 2 {
            std::hint::black_box(source.next().unwrap());
        }
        let elapsed = now.elapsed();
        if start == 0 {
            continue;
        }
        if start.div_ceil(TURN) * TURN < start + BLOCK {
            joins.push(elapsed);
        } else {
            other.push(elapsed);
        }
    }
    source.check_read_errors().unwrap();
    for (label, mut blocks) in [("join", joins), ("other", other)] {
        blocks.sort_unstable();
        let n = blocks.len();
        let late = blocks.iter().filter(|d| **d > budget).count();
        println!(
            "{label}: n={n}, median={:?}, p95={:?}, max={:?}, >{budget:?}: {late}",
            blocks[n / 2],
            blocks[n * 95 / 100],
            blocks[n - 1],
        );
    }
    println!("rack: {:?}", source.rack_stats);
    if let Some(ahead) = &source.look_ahead {
        println!("hits: {}", ahead.hits);
    }
}

#[test]
fn stereo_joins_and_backwards_seek_match_fresh_decoders() {
    let reference: Vec<_> = [WAV, MP3]
        .into_iter()
        .flat_map(|file| sequence(&[file], 1))
        .collect();
    assert_eq!(reference.len(), 4 * TURN);
    let mut source = sequence(&[WAV, MP3], 6);
    source.reader_disposal = Some(super::reader_disposal_queue().unwrap());
    let mut max_delta = 0.0_f32;
    for (pass, pair) in [0, 1, 2, 1].into_iter().enumerate() {
        if pass == 3 {
            source.try_seek(Duration::from_millis(500)).unwrap();
        }
        let mut fresh = sequence(&[WAV, MP3], 6);
        fresh.try_seek(Duration::from_millis(500 * pair)).unwrap();
        for (i, &expected) in reference.iter().enumerate() {
            let actual = source.next().unwrap();
            assert_eq!(actual, fresh.next().unwrap(), "pair {pair}, sample {i}");
            max_delta = max_delta.max((actual - expected).abs());
        }
    }
    eprintln!("max difference from time zero: {max_delta:e}");
    assert!(max_delta < 1e-6);
    source.check_read_errors().unwrap();
}

#[test]
fn an_early_decode_failure_remains_visible_after_its_reader_is_gone() {
    let mut source = sequence(&[WAV, MP3], 2);
    source.next().unwrap();
    source.clips[0].reader.as_mut().unwrap().read_error = Some("bad frame".into());
    source.by_ref().for_each(drop);
    assert_eq!(readers(&source), 0);
    let error = source.check_read_errors().unwrap_err();
    assert!(error.contains(WAV) && error.contains("bad frame"));
    source.try_seek(Duration::ZERO).unwrap();
    source.check_read_errors().unwrap();
}

#[test]
fn simultaneous_readers_are_retired_individually_and_on_seek_or_drop() {
    let mut source = sequence(&[WAV, MP3], 2);
    source.clips[1].start_frame = TURN / 2;
    source.clips[1].visual_start_beat = 0.25;
    let (tx, rx) = std::sync::mpsc::sync_channel(3);
    source.reader_disposal = Some(tx);
    source.by_ref().take(TURN * 2 - 1).for_each(drop);
    assert_eq!(readers(&source), 2);
    assert!(rx.try_recv().is_err());
    source.next().unwrap();
    assert_eq!(readers(&source), 1);
    assert_eq!(rx.try_recv().unwrap().source_sample_rate, 48_000);
    source.try_seek(Duration::ZERO).unwrap();
    assert_eq!(readers(&source), 0);
    assert_eq!(rx.try_recv().unwrap().source_sample_rate, 44_100);
    source.next().unwrap();
    drop(source);
    assert_eq!(rx.try_recv().unwrap().source_sample_rate, 48_000);
}

#[test]
fn a_full_or_disconnected_queue_does_not_retain_readers_or_change_the_mix() {
    let mut source = sequence(&[WAV, MP3], 4);
    let mut reference = source.clone();
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    source.reader_disposal = Some(tx);
    assert!(
        source
            .by_ref()
            .take(TURN * 4)
            .eq(reference.by_ref().take(TURN * 4))
    );
    assert_eq!(readers(&source), 0);
    assert_eq!(rx.try_recv().unwrap().source_sample_rate, 48_000);
    drop(rx);
    assert!(source.by_ref().eq(reference));
    assert_eq!(readers(&source), 0);
}

// Run alone with --ignored --nocapture. Report once per minute of rendered
// audio, not wall time. A quarter-second per turn exercises 7,200 joins.
#[test]
#[ignore = "30 minutes of stereo decoding with real WAV/MP3 readers"]
fn long_session_reader_plateau() {
    let mut source = sequence(&[WAV, MP3], 30 * 240);
    source.reader_disposal = Some(super::reader_disposal_queue().unwrap());
    let mut position = 0;
    let mut reference = None;
    for minute in 1..=30 {
        if minute == 11 || minute == 21 {
            position -= 240;
            source
                .try_seek(Duration::from_millis(position * 250))
                .unwrap();
        }
        for _ in 0..120 {
            let mut energy = 0.0_f64;
            for _ in 0..TURN * 4 {
                let sample = f64::from(source.next().unwrap());
                energy += sample * sample;
            }
            let expected = *reference.get_or_insert(energy);
            assert!(expected > 1.0 && (energy - expected).abs() < 1e-5);
            position += 2;
        }
        source.check_read_errors().unwrap();
        assert_eq!(readers(&source), 0);
        println!(
            "reader-profile pid={} minute={minute} turns={position}",
            std::process::id()
        );
    }
}
