//! Playback cache checks using a real project and the queued audio source,
//! without opening the computer's audio device.
use super::{CacheUpdate, TimelinePlaybackEngine, playback_signature};
use crate::{
    audio::{BounceFormat, bounce_timeline, stems::write_stereo_wav},
    library::LibraryStore,
    timeline::{self, PlayedEffect, TimelineRenderPlan, TimelineReverbNode},
};
use rodio::Source;
use std::time::Duration;
use std::{
    fs,
    path::{Path, PathBuf},
};

const RATE: u32 = 44_100;

struct Mix {
    dir: PathBuf,
    store: LibraryStore,
}

impl Drop for Mix {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

impl Mix {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("mixcanvas-fx-cache-{}", uuid::Uuid::new_v4()));
        fs::create_dir(&dir).unwrap();
        let path = dir.join("tone.wav");
        let tone: Vec<_> = (0..RATE)
            .map(|i| 0.25 * (std::f32::consts::TAU * 440.0 * i as f32 / RATE as f32).sin())
            .collect();
        write_stereo_wav(&path, &tone, &tone).unwrap();
        let mut store = LibraryStore::open(Path::new(":memory:")).unwrap();
        let db = &mut store.connection;
        db.execute("INSERT INTO library_tracks
                (file_path,path_key,file_name,duration_ms,sample_rate,channels,bpm,first_beat_ms,beat_count,analysis_status)
                VALUES (?1,?1,'tone.wav',1000,44100,2,120,0,2,'analyzed')",
                [path.to_string_lossy()]).unwrap();
        db.execute(
            "UPDATE project_settings SET limiter_enabled=0, compressor_enabled=0",
            [],
        )
        .unwrap();
        timeline::add_clip(db, 1, Some(0.0), Some(0)).unwrap();
        Self { dir, store }
    }
}

#[test]
fn transport_tracks_the_queued_revision_then_uses_paused_edits() {
    use crate::{transport::TimelineTransport, with_playback_timing};
    use std::sync::Mutex;

    let mut mix = Mix::new();
    let db = &mut mix.store.connection;
    let plan = timeline::render_plan(db).unwrap();
    let id = plan.clips[0].id;
    let mut engine = TimelinePlaybackEngine::default();
    engine.update_cache(&plan, RATE, CacheUpdate::Play).unwrap();
    let (player, _queue) = rodio::Player::new();
    player.append(engine.cached_ref().unwrap().source.clone());
    engine.player = Some(player);

    // The database can be newer than the sound being consumed.
    timeline::move_clip(db, id, 8.0, 0).unwrap();
    timeline::set_clip_tempo_target(db, id, Some(135.0)).unwrap();
    let revised = timeline::render_plan(db).unwrap();
    assert_ne!(plan.tempo_map, revised.tempo_map);
    assert_ne!(plan.end_beat, revised.end_beat);

    let library = Mutex::new(std::mem::replace(
        &mut mix.store,
        LibraryStore::open(Path::new(":memory:")).unwrap(),
    ));
    let playback = Mutex::new(engine);
    let transport = Mutex::new(TimelineTransport::default());
    let poll = || {
        with_playback_timing(&library, &playback, &transport, |_, _, map, end| {
            Ok((map.clone(), end))
        })
        .unwrap()
    };
    assert_eq!(poll(), (plan.tempo_map.clone(), plan.end_beat));
    playback.lock().unwrap().pause();
    assert_eq!(poll(), (revised.tempo_map.clone(), revised.end_beat));
    let mut engine = playback.lock().unwrap();
    engine
        .update_cache(&revised, RATE, CacheUpdate::LiveEdit)
        .unwrap();
    let (player, _replacement) = rodio::Player::new();
    player.append(engine.cached_ref().unwrap().source.clone());
    engine.player = Some(player);
    drop(engine);
    assert_eq!(poll(), (revised.tempo_map, revised.end_beat));
}

#[test]
#[ignore = "standalone timing comparison for transport snapshots"]
fn profile_transport_polling() {
    use crate::{transport::TimelineTransport, with_playback_timing};
    use std::{hint::black_box, sync::Mutex, time::Instant};

    let mut mix = Mix::new();
    let db = &mix.store.connection;
    db.execute_batch("WITH RECURSIVE numbers(n) AS (
          SELECT 1 UNION ALL SELECT n+1 FROM numbers WHERE n<500
        )
        INSERT INTO timeline_clips(library_track_id, anchor_beat, tempo_anchor_beat, tempo_target_bpm)
        SELECT 1, n*21600/500, n*21600/500, 120+n%7 FROM numbers;").unwrap();
    let plan = timeline::render_plan(db).unwrap();
    assert_eq!(
        timeline::project_timing(db).unwrap(),
        (plan.tempo_map.clone(), plan.end_beat)
    );
    let mut engine = TimelinePlaybackEngine::default();
    engine.update_cache(&plan, RATE, CacheUpdate::Play).unwrap();
    let (player, _queue) = rodio::Player::new();
    player.append(engine.cached_ref().unwrap().source.clone());
    engine.player = Some(player);
    let library = Mutex::new(std::mem::replace(
        &mut mix.store,
        LibraryStore::open(Path::new(":memory:")).unwrap(),
    ));
    let playback = Mutex::new(engine);
    let mut clock = TimelineTransport::default();
    clock
        .synchronize_audio(20_000.0, true, plan.end_beat)
        .unwrap();
    let transport = Mutex::new(clock);
    for cached in [false, true] {
        let mut timings = vec![];
        for _ in 0..9 {
            let now = Instant::now();
            for _ in 0..20 {
                if cached {
                    black_box(
                        with_playback_timing(
                            &library,
                            &playback,
                            &transport,
                            |player, clock, map, end| {
                                black_box(player.meter_levels());
                                clock.snapshot(map, end)
                            },
                        )
                        .unwrap(),
                    );
                } else {
                    let (map, end) =
                        timeline::project_timing(&library.lock().unwrap().connection).unwrap();
                    black_box(playback.lock().unwrap().meter_levels());
                    black_box(transport.lock().unwrap().snapshot(&map, end).unwrap());
                }
            }
            timings.push(now.elapsed());
        }
        timings.sort_unstable();
        println!("20 polls cached={cached}: {:?}", timings[4]);
    }
}

#[test]
fn transport_polls_during_playback_do_not_wait_for_the_library() {
    use crate::{transport::TimelineTransport, with_playback_timing};
    use std::sync::{Mutex, mpsc};
    let mix = Mix::new();
    let plan = timeline::render_plan(&mix.store.connection).unwrap();
    let mut engine = TimelinePlaybackEngine::default();
    engine.update_cache(&plan, RATE, CacheUpdate::Play).unwrap();
    let (player, _queue) = rodio::Player::new();
    player.append(engine.cached_ref().unwrap().source.clone());
    engine.player = Some(player);
    let playback = Mutex::new(engine);
    let transport = Mutex::new(TimelineTransport::default());
    let library = Mutex::new(LibraryStore::open(Path::new(":memory:")).unwrap());
    let (done, received) = mpsc::channel();
    std::thread::scope(|scope| {
        let import = library.lock().unwrap();
        scope.spawn(|| {
            for _ in 0..100 {
                with_playback_timing(
                    &library,
                    &playback,
                    &transport,
                    |player, transport, map, end| {
                        assert_eq!(end, plan.end_beat);
                        assert_eq!(map, &plan.tempo_map);
                        let _ = player.meter_levels();
                        transport.snapshot(map, end)
                    },
                )
                .unwrap();
            }
            done.send(()).unwrap();
        });
        let result = received.recv_timeout(Duration::from_secs(2));
        drop(import);
        result.expect("polls blocked by the library lock");
    });
}

#[test]
#[ignore = "paused transport while inspecting 64 local tracks"]
fn profile_import_polling() {
    use crate::{transport::TimelineTransport, with_playback_timing};
    use std::{
        sync::{Barrier, Mutex},
        time::Instant,
    };

    let mut mix = Mix::new();
    let files = mix.dir.join("import");
    fs::create_dir(&files).unwrap();
    let source =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/audio/tagged-stereo.mp3");
    for i in 0..64 {
        fs::copy(&source, files.join(format!("{i}.mp3"))).unwrap();
    }
    let library = Mutex::new(std::mem::replace(
        &mut mix.store,
        LibraryStore::open(Path::new(":memory:")).unwrap(),
    ));
    let playback = Mutex::new(TimelinePlaybackEngine::default());
    let transport = Mutex::new(TimelineTransport::default());
    for locked in [true, false] {
        let mut times = vec![];
        for _ in 0..9 {
            let paths = vec![files.to_string_lossy().into_owned()];
            let start = Barrier::new(2);
            std::thread::scope(|scope| {
                scope.spawn(|| {
                    let mut guard = Some(library.lock().unwrap());
                    let job = guard.as_ref().unwrap().start_import().unwrap();
                    if !locked {
                        drop(guard.take());
                    }
                    start.wait();
                    let batch = job.inspect(paths);
                    let mut store = guard.unwrap_or_else(|| library.lock().unwrap());
                    let result = store.finish_import(batch).unwrap();
                    if !locked {
                        drop(store);
                    }
                    std::hint::black_box(result.check_files());
                });
                start.wait();
                let t = Instant::now();
                with_playback_timing(&library, &playback, &transport, |_, clock, map, end| {
                    clock.snapshot(map, end)
                })
                .unwrap();
                times.push(t.elapsed());
            });
            let count = library
                .lock()
                .unwrap()
                .connection
                .execute("DELETE FROM library_tracks WHERE id <> 1", [])
                .unwrap();
            assert_eq!(count, 64);
        }
        times.sort();
        eprintln!("import locked={locked} paused poll: {:?}", times[4]);
    }
}

#[test]
#[ignore = "compare serialized clip EQ edits with a full timeline response"]
fn profile_clip_eq_response() {
    let mix = Mix::new();
    let db = &mix.store.connection;
    let id = timeline::snapshot(db).unwrap().clips[0].id;
    db.execute_batch(
        "WITH RECURSIVE numbers(n) AS (
          SELECT 1 UNION ALL SELECT n+1 FROM numbers WHERE n<500
        )
        INSERT INTO timeline_clips(library_track_id, anchor_beat, tempo_anchor_beat)
        SELECT 1, n*8, n*8 FROM numbers;",
    )
    .unwrap();
    let eq = serde_json::from_value(serde_json::json!({
        "highPassHz":20, "lowPassHz":20000, "gainDb":-4.5, "enabled":true
    }))
    .unwrap();
    let mut times = vec![];
    let mut bytes = 0;
    for _ in 0..9 {
        let started = std::time::Instant::now();
        let result = timeline::save_clip_eq(db, id, &eq).unwrap();
        bytes = serde_json::to_vec(&crate::TimelineEdit::committed(result))
            .unwrap()
            .len();
        times.push(started.elapsed());
    }
    times.sort();
    eprintln!("501 clips, paused EQ: {:?}, {bytes} bytes", times[4]);
}

#[test]
fn clip_eq_ack_is_compact_and_survives_playback_failure() {
    use crate::{edit_with_playback, transport::TimelineTransport};
    use std::sync::Mutex;

    let mut mix = Mix::new();
    let plan = timeline::render_plan(&mix.store.connection).unwrap();
    let id = plan.clips[0].id;
    let mut engine = TimelinePlaybackEngine::default();
    engine.update_cache(&plan, RATE, CacheUpdate::Play).unwrap();
    let (player, _queue) = rodio::Player::new();
    player.append(engine.cached_ref().unwrap().source.clone());
    engine.player = Some(player);
    let library = Mutex::new(std::mem::replace(
        &mut mix.store,
        LibraryStore::open(Path::new(":memory:")).unwrap(),
    ));
    let playback = Mutex::new(engine);
    let transport = Mutex::new(TimelineTransport::default());
    // The decoder is already queued, but the next plan cannot open this path.
    library
        .lock()
        .unwrap()
        .connection
        .execute(
            "UPDATE library_tracks SET file_path=?1",
            [mix.dir.join("missing.wav").to_string_lossy()],
        )
        .unwrap();
    let eq = serde_json::from_value(serde_json::json!({
        "highPassHz":20, "lowPassHz":20000, "gainDb":-3.5
    }))
    .unwrap();
    let result = edit_with_playback(
        &library,
        &playback,
        &transport,
        |db| timeline::save_clip_eq(db, id, &eq),
        |_| None,
    )
    .unwrap();
    let response = serde_json::to_value(result).unwrap();
    assert_eq!(response["snapshot"]["gainDb"], -3.5);
    assert!(response["snapshot"].get("clips").is_none());
    assert_eq!(response["transport"]["status"], "paused");
    assert!(
        response["playbackError"]
            .as_str()
            .unwrap()
            .contains("Playback stopped")
    );
    let saved = timeline::snapshot(&library.lock().unwrap().connection).unwrap();
    assert_eq!(saved.clips[0].eq_settings.as_ref(), Some(&eq));
}

#[test]
fn clip_eq_close_snapshot_reopen_and_cached_audio_agree() {
    let mix = Mix::new();
    let db = &mix.store.connection;
    let id = timeline::snapshot(db).unwrap().clips[0].id;
    let mut engine = TimelinePlaybackEngine::default();
    let mut samples = || {
        let plan = timeline::render_plan(db).unwrap();
        engine.update_cache(&plan, RATE, CacheUpdate::Play).unwrap();
        engine
            .cached_ref()
            .unwrap()
            .source
            .clone()
            .take(16_384)
            .collect::<Vec<_>>()
    };
    let original = samples();
    assert!(original.iter().any(|x| x.abs() > 0.01));
    for gain in [3.0, -4.5] {
        let eq = serde_json::from_value(serde_json::json!({
            "highPassHz":20, "lowPassHz":20000, "gainDb":gain, "enabled":true
        }))
        .unwrap();
        let saved = timeline::save_clip_eq(db, id, &eq).unwrap();
        let reopened = timeline::snapshot(db).unwrap();
        assert_eq!(saved, eq);
        assert_eq!(reopened.clips[0].eq_settings.as_ref(), Some(&eq));
        let current = samples();
        assert_eq!(current.len(), original.len());
        let scale = 10.0_f32.powf(gain as f32 / 20.0);
        assert!(
            current
                .iter()
                .zip(&original)
                .all(|(a, b)| (a - b * scale).abs() < 1e-5)
        );
    }
}

#[test]
fn clip_eq_close_rejects_a_missing_clip_and_rolls_back_a_failed_confirmation() {
    let mix = Mix::new();
    let db = &mix.store.connection;
    let id = timeline::snapshot(db).unwrap().clips[0].id;
    let eq = serde_json::from_value(serde_json::json!({
        "highPassHz":20, "lowPassHz":20000, "gainDb":5
    }))
    .unwrap();
    assert!(timeline::save_clip_eq(db, -1, &eq).is_err());
    db.execute_batch(
        "CREATE TEMP TRIGGER damage_eq AFTER UPDATE OF eq_settings ON timeline_clips
         WHEN NEW.eq_settings <> 'broken' BEGIN
             UPDATE timeline_clips SET eq_settings = 'broken' WHERE id = NEW.id;
         END;",
    )
    .unwrap();
    assert!(timeline::save_clip_eq(db, id, &eq).is_err());
    let stored: Option<String> = db
        .query_row(
            "SELECT eq_settings FROM timeline_clips WHERE id=?1",
            [id],
            |row| row.get(0),
        )
        .unwrap();
    assert!(stored.is_none());
}

fn seek_plan(mix: &Mix) -> TimelineRenderPlan {
    let mut plan = timeline::render_plan(&mix.store.connection).unwrap();
    plan.compressor_enabled = true;
    plan.limiter_enabled = true;
    plan.clips[0].eq_settings = Some(
        serde_json::from_value(serde_json::json!({
            "highPassHz":90.0, "lowPassHz":4200.0, "peakHz":440.0,
            "peakGainDb":6.0, "peakQ":1.3, "enabled":true
        }))
        .unwrap(),
    );
    for (id, beat, value) in [(1, 0.0, -0.7), (2, 0.6, -0.7), (3, 1.0, 0.0)] {
        plan.filter_nodes.push(timeline::TimelineFilterNode {
            id,
            beat,
            lane: 0,
            value,
            tension: 0.0,
        });
    }
    plan
}

fn seek_peak_delta(
    source: &mut super::TimelineMixSource,
    reference: &mut super::TimelineMixSource,
) -> f32 {
    let expected: Vec<_> = reference.by_ref().take(16_384).collect();
    let actual: Vec<_> = source.by_ref().take(expected.len()).collect();
    assert_eq!(actual.len(), 16_384);
    assert!(expected.iter().any(|s| s.abs() > 0.01));
    source.check_read_errors().unwrap();
    reference.check_read_errors().unwrap();
    actual
        .iter()
        .zip(expected)
        .map(|(a, b)| (a - b).abs())
        .fold(0.0, f32::max)
}

#[test]
fn seek_state_jump_to_dry_matches_a_fresh_start() {
    let mix = Mix::new();
    let plan = seek_plan(&mix);
    for rate in [RATE, 48_000] {
        let mut source = super::prepare_timeline(&plan, true, rate).unwrap();
        let mut cold = super::prepare_timeline(&plan, true, rate).unwrap();
        source.set_reverb_keys(1);
        source.set_delay_keys(1);
        source.set_bitcrush_keys(1);
        source.set_flanger_keys(1);
        assert_eq!(source.by_ref().take(22_050).count(), 22_050);
        source.set_reverb_keys(0);
        source.set_delay_keys(0);
        source.set_bitcrush_keys(0);
        source.set_flanger_keys(0);
        let target = Duration::from_millis(600);
        source
            .jump_requested
            .store(true, std::sync::atomic::Ordering::Relaxed);
        source.try_seek(target).unwrap();
        cold.try_seek(target).unwrap();
        assert_eq!(seek_peak_delta(&mut source, &mut cold), 0.0, "{rate} Hz");
    }
}

fn primed_delay(plan: &TimelineRenderPlan) -> TimelinePlaybackEngine {
    let mut engine = TimelinePlaybackEngine::default();
    engine.update_cache(plan, RATE, CacheUpdate::Play).unwrap();
    engine.set_delay_keys(1);
    let queued = engine.cached_ref().unwrap().source.clone();
    assert_eq!(queued.take(22_050).count(), 22_050);
    engine.set_delay_keys(0);
    assert!(
        engine
            .tails
            .as_ref()
            .unwrap()
            .1
            .lock()
            .unwrap()
            .delay_frames
            > 0
    );
    engine
}

#[test]
fn seek_state_rodio_jump_drops_old_returns_before_first_destination_frame() {
    use std::sync::atomic::{AtomicBool, Ordering};
    let mix = Mix::new();
    let plan = timeline::render_plan(&mix.store.connection).unwrap();
    let mut engine = primed_delay(&plan);
    let (player, mut queue) = rodio::Player::new();
    player.pause();
    player.append(engine.cached_ref().unwrap().source.clone());
    engine.player = Some(player);
    // Drive the parked queue in memory: Rodio acknowledges a seek from its
    // consumer. Keep consuming until it acknowledges, without using a DAC.
    let done = AtomicBool::new(false);
    std::thread::scope(|scope| {
        scope.spawn(|| {
            let deadline = std::time::Instant::now() + Duration::from_secs(5);
            while !done.load(Ordering::Acquire) {
                assert!(std::time::Instant::now() < deadline, "seek timed out");
                queue.next().unwrap();
                std::thread::yield_now();
            }
        });
        let result = engine.seek_if_current(1.2, &plan.tempo_map, plan.end_beat);
        done.store(true, Ordering::Release);
        assert_eq!(result.unwrap(), Some(Duration::from_millis(600)));
    });
    assert!(engine.player_ref().unwrap().is_paused());
    assert_eq!(
        engine
            .cached_ref()
            .unwrap()
            .source
            .tails
            .lock()
            .unwrap()
            .delay_frames,
        0
    );
    engine.player_ref().unwrap().play();
    let mut cold = super::prepare_timeline(&plan, true, RATE).unwrap();
    cold.try_seek(Duration::from_millis(600)).unwrap();
    // Ignore only the pause adapter's zeros while waiting for Play.
    let expected = cold.skip_while(|x| *x == 0.0).take(16_384);
    let actual = queue.take(20_000).skip_while(|x| *x == 0.0).take(16_384);
    assert!(actual.eq(expected));
}

#[test]
fn seek_state_same_rate_project_replacement_discards_the_previous_rack() {
    use crate::{project, replace_timeline_session, transport::TimelineTransport};
    use std::sync::Mutex;

    let mix = Mix::new();
    let plan = timeline::render_plan(&mix.store.connection).unwrap();
    let file = project::collect(&mix.store.connection).unwrap();
    let library = Mutex::new(LibraryStore::open(Path::new(":memory:")).unwrap());
    project::apply(&mut library.lock().unwrap().connection, &file).unwrap();
    let playback = Mutex::new(primed_delay(&plan));
    playback.lock().unwrap().set_reverb_keys(1);
    let transport = Mutex::new(TimelineTransport::default());
    transport.lock().unwrap().seek(1.0, plan.end_beat).unwrap();
    replace_timeline_session(&library, &playback, &transport, |store| {
        project::apply(&mut store.connection, &file)
    })
    .unwrap();
    let new_plan = timeline::render_plan(&library.lock().unwrap().connection).unwrap();
    let mut engine = playback.lock().unwrap();
    assert!(engine.cached.is_none() && engine.tails.is_none());
    assert_eq!(
        transport
            .lock()
            .unwrap()
            .position_beat(&new_plan.tempo_map, new_plan.end_beat)
            .unwrap(),
        0.0
    );
    engine
        .update_cache(&new_plan, RATE, CacheUpdate::Play)
        .unwrap();
    let mut actual = engine.cached_ref().unwrap().source.clone();
    let mut cold = super::prepare_timeline(&new_plan, true, RATE).unwrap();
    assert_eq!(seek_peak_delta(&mut actual, &mut cold), 0.0);
}

#[test]
fn seek_state_live_release_rings_but_a_jump_during_preview_clears_it() {
    let mix = Mix::new();
    let plan = timeline::render_plan(&mix.store.connection).unwrap();
    let mut engine = primed_delay(&plan);
    // A live edit hands the old rack to a fresh queue at the same beat.
    engine
        .update_cache(&plan, RATE, CacheUpdate::LiveEdit)
        .unwrap();
    let mut queued = engine.cached_ref().unwrap().source.clone();
    let mut cold = super::prepare_timeline(&plan, true, RATE).unwrap();
    for source in [&mut queued, &mut cold] {
        source.try_seek(Duration::from_millis(250)).unwrap();
    }
    assert!(seek_peak_delta(&mut queued, &mut cold) > 0.001);
    drop(queued);
    engine.release_output();
    assert!(
        engine
            .tails
            .as_ref()
            .unwrap()
            .1
            .lock()
            .unwrap()
            .delay_frames
            > 0
    );
    assert!(
        engine
            .seek_if_current(1.2, &plan.tempo_map, plan.end_beat)
            .unwrap()
            .is_none()
    );
    assert!(!engine.update_cache(&plan, RATE, CacheUpdate::Play).unwrap());
    let mut resumed = engine.cached_ref().unwrap().source.clone();
    for source in [&mut resumed, &mut cold] {
        source.try_seek(Duration::from_millis(600)).unwrap();
    }
    assert_eq!(seek_peak_delta(&mut resumed, &mut cold), 0.0);
}

#[test]
fn seek_state_landing_inside_automation_respects_the_destination() {
    let mix = Mix::new();
    let mut plan = seek_plan(&mix);
    plan.delay_nodes.push(TimelineReverbNode {
        lane: 0,
        id: 1,
        beat: 0.0,
        value: 0.65,
    });
    let mut source = super::prepare_timeline(&plan, true, RATE).unwrap();
    source.try_seek(Duration::from_millis(200)).unwrap();
    source.next().unwrap();
    assert_eq!(source.filter_values[0], -0.7);
    assert_eq!(source.delay_sends[0], 0.65);
}

#[test]
fn muted_session_undo_and_redo_keep_duration_without_playing_old_audio() {
    let mut mix = Mix::new();
    let db = &mut mix.store.connection;
    let id = timeline::snapshot(db).unwrap().clips[0].id;
    timeline::write_effect_span(db, PlayedEffect::Delay, 0, 0.0, 1.9).unwrap();
    let muted = timeline::set_clip_muted(db, id, true).unwrap();
    let audible = timeline::set_clip_muted(db, id, false).unwrap();
    let mut engine = TimelinePlaybackEngine::default();
    let original = timeline::render_plan(db).unwrap();
    engine
        .update_cache(&original, RATE, CacheUpdate::Play)
        .unwrap();
    let mut playing = engine.cached_ref().unwrap().source.clone();
    assert!(playing.by_ref().take(22_050).any(|x| x.abs() > 0.01));
    assert_eq!(playing.take(22_050).count(), 22_050);

    timeline::restore_snapshot(db, &muted).unwrap();
    let silent = timeline::render_plan(db).unwrap();
    assert!(silent.clips.is_empty());
    assert_eq!(silent.end_beat, original.end_beat);
    assert_eq!(silent.end_beat, timeline::project_timing(db).unwrap().1);
    engine
        .update_cache(&silent, RATE, CacheUpdate::LiveEdit)
        .unwrap();
    let mut source = engine.cached_ref().unwrap().source.clone();
    assert_eq!(source.len(), RATE as usize * 2);
    rodio::Source::try_seek(&mut source, std::time::Duration::from_millis(250)).unwrap();
    assert_eq!(source.len(), RATE as usize * 3 / 2);
    assert!(source.all(|x| x == 0.0));
    let mut cold = super::prepare_timeline(&silent, true, RATE).unwrap();
    assert!(cold.all(|x| x == 0.0));

    timeline::restore_snapshot(db, &audible).unwrap();
    engine
        .update_cache(
            &timeline::render_plan(db).unwrap(),
            RATE,
            CacheUpdate::LiveEdit,
        )
        .unwrap();
    let mut resumed = engine.cached_ref().unwrap().source.clone();
    assert!(resumed.any(|x| x.abs() > 0.01));
    timeline::remove_clip(db, id).unwrap();
    assert!(timeline::render_plan(db).is_err());
}

#[test]
fn muted_session_skips_a_missing_source_but_keeps_its_end_and_the_other_clip() {
    let mut mix = Mix::new();
    let db = &mut mix.store.connection;
    let path = mix.dir.join("second.wav");
    fs::copy(mix.dir.join("tone.wav"), &path).unwrap();
    db.execute("INSERT INTO library_tracks
        (file_path,path_key,file_name,duration_ms,sample_rate,channels,bpm,first_beat_ms,beat_count,analysis_status)
        VALUES (?1,?1,'second.wav',1000,44100,2,120,0,2,'analyzed')", [path.to_string_lossy()]).unwrap();
    let added = timeline::add_clip(db, db.last_insert_rowid(), Some(4.0), Some(1)).unwrap();
    let second = added.clips.iter().find(|c| c.lane == 1).unwrap();
    timeline::set_clip_muted(db, second.id, true).unwrap();
    fs::remove_file(path).unwrap();
    let plan = timeline::render_plan(db).unwrap();
    assert_eq!(plan.clips.len(), 1);
    assert_eq!(plan.end_beat, second.visual_end_beat);
    let mut source = super::prepare_timeline(&plan, true, RATE).unwrap();
    assert!(source.any(|x| x.abs() > 0.01));
    timeline::set_clip_muted(db, second.id, false).unwrap();
    assert!(
        timeline::render_plan(db)
            .err()
            .unwrap()
            .contains("second.wav")
    );
}

#[test]
fn muted_session_failed_refresh_stops_old_queue_but_keeps_edit_and_undo() {
    use crate::{edit_timeline, transport::TimelineTransport};
    use std::sync::Mutex;
    let mut mix = Mix::new();
    let db = &mut mix.store.connection;
    let plan = timeline::render_plan(db).unwrap();
    let mut engine = TimelinePlaybackEngine::default();
    engine.update_cache(&plan, RATE, CacheUpdate::Play).unwrap();
    let (player, mut queue) = rodio::Player::new();
    player.append(engine.cached_ref().unwrap().source.clone());
    engine.player = Some(player);
    assert!(queue.by_ref().take(8192).any(|x| x.abs() > 0.01));
    assert_eq!(queue.by_ref().take(4096).count(), 4096);
    let beat = engine.playing_beat().unwrap();
    assert!(beat > 0.0);
    let playback = Mutex::new(engine);
    let transport = Mutex::new(TimelineTransport::default());
    transport
        .lock()
        .unwrap()
        .synchronize_audio(beat, true, plan.end_beat)
        .unwrap();

    // Simulate a missing second file, without disturbing the playing decoder.
    let path = mix.dir.join("unavailable.wav");
    fs::copy(mix.dir.join("tone.wav"), &path).unwrap();
    db.execute("INSERT INTO library_tracks
        (file_path,path_key,file_name,duration_ms,sample_rate,channels,bpm,first_beat_ms,beat_count,analysis_status)
        VALUES (?1,?1,'unavailable.wav',1000,44100,2,120,0,2,'analyzed')", [path.to_string_lossy()]).unwrap();
    let added = timeline::add_clip(db, db.last_insert_rowid(), Some(0.0), Some(1)).unwrap();
    let second = added.clips.iter().find(|c| c.lane == 1).unwrap().id;
    let before = timeline::set_clip_muted(db, second, true).unwrap();
    fs::remove_file(path).unwrap();
    let library = Mutex::new(std::mem::replace(
        &mut mix.store,
        LibraryStore::open(Path::new(":memory:")).unwrap(),
    ));

    assert!(
        edit_timeline(&library, &playback, &transport, |db| {
            timeline::set_clip_muted(db, -1, false)
        })
        .is_err()
    );
    assert_eq!(playback.lock().unwrap().playing_beat(), Some(beat));
    let result = edit_timeline(&library, &playback, &transport, |db| {
        timeline::set_clip_muted(db, second, false)
    })
    .unwrap();
    let response = serde_json::to_value(&result).unwrap();
    assert!(
        response["playbackError"]
            .as_str()
            .unwrap()
            .contains("unavailable.wav")
    );
    assert_eq!(response["transport"]["status"], "paused");
    assert_eq!(response["transport"]["positionBeat"], beat);
    assert!(result.snapshot.clips.iter().all(|c| !c.muted));
    let stored = timeline::snapshot(&library.lock().unwrap().connection).unwrap();
    assert_eq!(response["snapshot"], serde_json::to_value(stored).unwrap());
    {
        let stopped = playback.lock().unwrap();
        assert!(stopped.player.is_none() && stopped.cached.is_none() && stopped.tails.is_none());
    }
    // Rodio reads its stop flag on a 5 ms interval.
    assert!(queue.by_ref().skip(1024).take(4096).all(|x| x == 0.0));
    let undone = edit_timeline(&library, &playback, &transport, |db| {
        timeline::restore_snapshot(db, &before)
    })
    .unwrap();
    assert!(undone.playback_error.is_none());
    assert!(
        undone
            .snapshot
            .clips
            .iter()
            .any(|c| c.id == second && c.muted)
    );
    assert!(timeline::render_plan(&library.lock().unwrap().connection).is_ok());

    let empty = edit_timeline(&library, &playback, &transport, |db| {
        timeline::clear_timeline(db)
    })
    .unwrap();
    assert!(empty.snapshot.clips.is_empty());
    assert!(empty.playback_error.is_none());
    let response = serde_json::to_value(&empty).unwrap();
    assert_eq!(response["transport"]["status"], "paused");
    assert_eq!(response["transport"]["positionBeat"], 0.0);
}

fn curve(plan: &mut TimelineRenderPlan, effect: PlayedEffect) -> &mut Vec<TimelineReverbNode> {
    match effect {
        PlayedEffect::Reverb => &mut plan.reverb_nodes,
        PlayedEffect::Flanger => &mut plan.flanger_nodes,
        PlayedEffect::Bitcrush => &mut plan.bitcrush_nodes,
        PlayedEffect::Delay => &mut plan.delay_nodes,
    }
}

#[test]
fn signature_tracks_the_family_lane_beat_and_value_of_every_pass() {
    let mix = Mix::new();
    let dry = timeline::render_plan(&mix.store.connection).unwrap();
    let original = playback_signature(&dry);
    let mut families = Vec::new();
    for effect in PlayedEffect::ALL {
        let mut plan = dry.clone();
        let node = TimelineReverbNode {
            id: 1,
            lane: 0,
            beat: 0.5,
            value: 0.4,
        };
        curve(&mut plan, effect).push(node);
        let written = playback_signature(&plan);
        assert_ne!(original, written, "adding {effect:?}");
        // Undo and project reload can recreate a point with a different row id.
        curve(&mut plan, effect)[0].id = 42;
        assert_eq!(written, playback_signature(&plan));
        assert!(
            !families.contains(&written),
            "family {effect:?} must be distinct"
        );
        families.push(written);
        for changed in [
            TimelineReverbNode { lane: 3, ..node },
            TimelineReverbNode {
                beat: 0.5001,
                ..node
            },
            TimelineReverbNode { value: 0.5, ..node },
        ] {
            curve(&mut plan, effect)[0] = changed;
            assert_ne!(
                written,
                playback_signature(&plan),
                "{effect:?}: {changed:?}"
            );
        }
        curve(&mut plan, effect).clear();
        assert_eq!(playback_signature(&plan), original);
    }
}

fn bounce(plan: &TimelineRenderPlan, path: &Path) -> Vec<i16> {
    bounce_timeline(plan, path, BounceFormat::Wav, None, &mut |_| {}).unwrap();
    let bytes = fs::read(path).unwrap();
    assert_eq!(&bytes[36..40], b"data");
    bytes[44..]
        .chunks_exact(2)
        .map(|s| i16::from_le_bytes([s[0], s[1]]))
        .collect()
}

fn compare_to_bounce(engine: &TimelinePlaybackEngine, expected: &[i16], start_ms: u64) {
    let mut source = engine.cached_ref().unwrap().source.clone();
    source
        .try_seek(std::time::Duration::from_millis(start_ms))
        .unwrap();
    let offset = 2 * RATE as usize * start_ms as usize / 1000;
    assert_eq!(source.len(), expected.len() - offset);
    // WAV quantization and triangular dither cost at most 1.5 LSB.
    for (sample, pcm) in source.by_ref().zip(&expected[offset..]) {
        assert!((sample * 32767.0 - f32::from(*pcm)).abs() <= 1.51);
    }
    source.check_read_errors().unwrap();
}

#[test]
fn paused_erase_undo_and_redo_match_the_current_wav() {
    for effect in PlayedEffect::ALL {
        let mut mix = Mix::new();
        let db = &mut mix.store.connection;
        let mut engine = TimelinePlaybackEngine::default();
        let dry = timeline::render_plan(db).unwrap();
        let dry_wav = bounce(&dry, &mix.dir.join("dry.wav"));
        assert!(engine.update_cache(&dry, RATE, CacheUpdate::Play).unwrap());
        let written = timeline::write_effect_span(db, effect, 0, 0.0, 1.9).unwrap();
        let wet = timeline::render_plan(db).unwrap();
        let wet_wav = bounce(&wet, &mix.dir.join("wet.wav"));
        assert!(wet_wav != dry_wav, "{effect:?}");
        assert!(engine.update_cache(&wet, RATE, CacheUpdate::Play).unwrap());
        // Play 250 ms before erasing. The delay line now has audio that
        // would survive the deletion if we only replaced the nodes.
        let mut queued = engine.cached_ref().unwrap().source.clone();
        assert_eq!(
            queued.by_ref().take(RATE as usize / 2).count(),
            RATE as usize / 2
        );
        queued.check_read_errors().unwrap();
        drop(queued);
        let erased = timeline::clear_effect_range(db, Some(effect), 0, 0.0, 2.0).unwrap();
        assert!(
            engine
                .update_cache(&timeline::render_plan(db).unwrap(), RATE, CacheUpdate::Play)
                .unwrap()
        );
        compare_to_bounce(&engine, &dry_wav, 250);

        for (state, expected) in [(&written, &wet_wav), (&erased, &dry_wav)] {
            timeline::restore_snapshot(db, state).unwrap();
            let plan = timeline::render_plan(db).unwrap();
            assert!(engine.update_cache(&plan, RATE, CacheUpdate::Play).unwrap());
            compare_to_bounce(&engine, expected, 0);
            assert!(!engine.update_cache(&plan, RATE, CacheUpdate::Play).unwrap());
        }
    }
}

#[test]
fn live_pads_and_eraser_reach_the_queued_source_without_rebuilding_it() {
    use std::sync::atomic::Ordering;
    let mix = Mix::new();
    let mut engine = TimelinePlaybackEngine::default();
    let plan = timeline::render_plan(&mix.store.connection).unwrap();
    assert!(engine.update_cache(&plan, RATE, CacheUpdate::Play).unwrap());
    let queued = engine.cached_ref().unwrap().source.clone();
    for mask in [1, 0] {
        engine.set_reverb_keys(mask);
        engine.set_flanger_keys(mask);
        engine.set_bitcrush_keys(mask);
        engine.set_delay_keys(mask);
        engine.set_effect_erase(mask);
        assert!(!engine.update_cache(&plan, RATE, CacheUpdate::Play).unwrap());
        for control in [
            &queued.reverb_keys,
            &queued.flanger_keys,
            &queued.bitcrush_keys,
            &queued.delay_keys,
            &queued.effect_erase,
        ] {
            assert_eq!(control.load(Ordering::Relaxed), mask);
        }
    }
}

#[test]
fn live_writes_keep_tails_and_paused_edits_only_clear_affected_returns() {
    let mut mix = Mix::new();
    let db = &mut mix.store.connection;
    let mut engine = TimelinePlaybackEngine::default();
    assert!(
        engine
            .update_cache(&timeline::render_plan(db).unwrap(), RATE, CacheUpdate::Play)
            .unwrap()
    );
    let state = |engine: &TimelinePlaybackEngine| {
        let tails = engine.cached_ref().unwrap().source.tails.lock().unwrap();
        [
            tails.reverb_frames > 0,
            tails.flanger_frames > 0,
            tails.delay_frames > 0,
        ]
    };
    engine.set_reverb_keys(1);
    engine.set_flanger_keys(1);
    engine.set_delay_keys(1);
    let source = engine.cached_ref().unwrap().source.clone();
    assert_eq!(source.take(8192).count(), 8192);
    assert_eq!(state(&engine), [true; 3]);
    timeline::write_effect_span(db, PlayedEffect::Delay, 0, 0.0, 1.0).unwrap();
    let plan = timeline::render_plan(db).unwrap();
    assert!(
        engine
            .update_cache(&plan, RATE, CacheUpdate::LiveEdit)
            .unwrap()
    );
    assert!(!engine.update_cache(&plan, RATE, CacheUpdate::Play).unwrap());
    assert_eq!(state(&engine), [true; 3]);
    timeline::clear_effect_range(db, None, 0, 0.0, 2.0).unwrap();
    assert!(
        engine
            .update_cache(&timeline::render_plan(db).unwrap(), RATE, CacheUpdate::Play)
            .unwrap()
    );
    assert_eq!(state(&engine), [true, true, false]);
    timeline::write_effect_span(db, PlayedEffect::Bitcrush, 0, 0.0, 1.0).unwrap();
    assert!(
        engine
            .update_cache(&timeline::render_plan(db).unwrap(), RATE, CacheUpdate::Play)
            .unwrap()
    );
    assert_eq!(state(&engine), [false; 3]);
}
