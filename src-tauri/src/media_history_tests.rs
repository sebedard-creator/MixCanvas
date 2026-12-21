mod unbake_scope;

use std::{
    fs,
    path::{Path, PathBuf},
};

use rusqlite::{Connection, params};

use crate::{
    analysis::WaveformPeaks,
    audio::stems::write_stereo_wav,
    library::LibraryStore,
    timeline::{self, TimelineSnapshot},
};

struct Session {
    store: LibraryStore,
    dir: PathBuf,
    id: i64,
}

impl Session {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("mixcanvas-undo-{}", uuid::Uuid::new_v4()));
        fs::create_dir(&dir).unwrap();
        let mut store = LibraryStore::open(Path::new(":memory:")).unwrap();
        let db = &mut store.connection;
        for (name, level) in [("a.wav", 0.2), ("b.wav", 0.4)] {
            let path = dir.join(name);
            write_stereo_wav(&path, &[level; 128], &[level; 128]).unwrap();
            db.execute(
                "INSERT INTO library_tracks
                 (file_path, path_key, file_name, duration_ms, sample_rate, channels,
                  bpm, first_beat_ms, beat_count, analysis_status)
                 VALUES (?1,?1,?2,8000,44100,2,120,0,16,'analyzed')",
                params![path.to_string_lossy(), name],
            )
            .unwrap();
        }
        let id = timeline::add_clip(db, 1, Some(4.0), Some(0)).unwrap().clips[0].id;
        timeline::set_clip_trim(db, id, 2.0, 1.0).unwrap();
        timeline::add_filter_node(db, 0, 8.0, 0.7).unwrap();
        Self { store, dir, id }
    }

    fn bake(&mut self, name: &str, sample: f32) -> TimelineSnapshot {
        let path = self.dir.join(name);
        write_stereo_wav(&path, &[sample; 128], &[sample; 128]).unwrap();
        let db = &mut self.store.connection;
        let spec = timeline::prepare_bake(db, self.id).unwrap();
        let peaks = WaveformPeaks {
            left_min: vec![-sample],
            left_max: vec![sample],
            left_rms: vec![sample],
            right_min: vec![-sample],
            right_max: vec![sample],
            right_rms: vec![sample],
        };
        timeline::commit_bake(db, &spec, &path.to_string_lossy(), Some(&peaks)).unwrap()
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

// Comme les piles JS : pas de waveform mémorisée, passage par JSON.
fn restore(db: &mut Connection, target: &TimelineSnapshot) -> TimelineSnapshot {
    let mut small = target.clone();
    for clip in &mut small.clips {
        clip.waveform = None;
    }
    let json = serde_json::to_string(&small).unwrap();
    timeline::restore_snapshot(db, &serde_json::from_str(&json).unwrap()).unwrap()
}

#[test]
fn async_job_failed_reanalysis_keeps_the_last_success() {
    let mut s = Session::new();
    let db = &s.store.connection;
    db.execute(
        "UPDATE library_tracks SET analysis_version=1 WHERE id=1",
        [],
    )
    .unwrap();
    db.execute("INSERT INTO track_beats VALUES (1,0,0)", [])
        .unwrap();
    let peaks = WaveformPeaks {
        left_min: vec![-1.0],
        left_max: vec![1.0],
        left_rms: vec![0.5],
        right_min: vec![-1.0],
        right_max: vec![1.0],
        right_rms: vec![0.5],
    };
    s.store.save_waveform(1, &peaks).unwrap();
    let target = s.store.analysis_targets(&[1]).unwrap().remove(0);
    let source = crate::jobs::SourceStamp::read(&target.file_path).unwrap();
    assert_eq!(
        s.store
            .finish_analysis(&target, Some(&source), Err("decode failure".into()))
            .unwrap(),
        Some(false)
    );
    let state: (Option<f64>, i64, i64, i64) = s
        .store
        .connection
        .query_row(
            "SELECT bpm, analysis_version, (SELECT count(*) FROM track_beats),
         (SELECT count(*) FROM track_waveforms) FROM library_tracks WHERE id=1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .unwrap();
    assert_eq!(state, (Some(120.0), 1, 1, 1));
}

#[test]
fn async_job_bake_does_not_erase_a_later_edit() {
    let mut s = Session::new();
    let db = &mut s.store.connection;
    let spec = timeline::prepare_bake(db, s.id).unwrap();
    timeline::add_filter_node(db, 0, 9.0, 0.5).unwrap();
    let result = timeline::commit_bake(db, &spec, "out.wav", None);
    let after = timeline::snapshot(db).unwrap();
    let kept = after
        .filter_nodes
        .iter()
        .any(|node| node.beat == 9.0 && node.value == 0.5);
    assert!(
        result.is_err() && !after.clips[0].is_baked && kept,
        "baked={}, edit kept={kept}",
        after.clips[0].is_baked
    );
}

fn analysis(bpm: f64) -> crate::analysis::BeatAnalysis {
    crate::analysis::BeatAnalysis {
        bpm,
        confidence: 0.9,
        first_beat_ms: 0,
        beats_ms: vec![0, (60_000.0 / bpm) as u64],
        waveform: WaveformPeaks {
            left_min: vec![-0.7],
            left_max: vec![0.7],
            left_rms: vec![0.3],
            right_min: vec![-0.7],
            right_max: vec![0.7],
            right_rms: vec![0.3],
        },
    }
}

fn row(store: &LibraryStore) -> serde_json::Value {
    serde_json::to_value(store.track(1).unwrap().unwrap()).unwrap()
}

#[test]
fn async_job_newest_wins_in_both_completion_orders() {
    for old_first in [true, false] {
        let mut s = Session::new();
        let old = s.store.analysis_targets(&[1]).unwrap().remove(0);
        let stamp = crate::jobs::SourceStamp::read(&old.file_path).unwrap();
        let new = s.store.analysis_targets(&[1]).unwrap().remove(0);
        if old_first {
            assert_eq!(
                s.store
                    .finish_analysis(&old, Some(&stamp), Ok(analysis(130.0)))
                    .unwrap(),
                None
            );
            assert_eq!(row(&s.store)["bpm"], 120.0);
        }
        assert_eq!(
            s.store
                .finish_analysis(&new, Some(&stamp), Ok(analysis(125.0)))
                .unwrap(),
            Some(true)
        );
        if !old_first {
            assert_eq!(
                s.store
                    .finish_analysis(&old, Some(&stamp), Err("late error".into()))
                    .unwrap(),
                None
            );
        }
        assert_eq!(row(&s.store)["bpm"], 125.0);
        assert!(row(&s.store)["analysisError"].is_null());
    }
}

#[test]
fn async_job_replacing_file_at_same_path_rejects_both_results() {
    let mut s = Session::new();
    let target = s.store.analysis_targets(&[1]).unwrap().remove(0);
    let waveform = s.store.library_waveform_targets().unwrap().remove(0);
    let stamp = crate::jobs::SourceStamp::read(&target.file_path).unwrap();
    fs::rename(&target.file_path, s.dir.join("old.wav")).unwrap();
    fs::copy(s.dir.join("b.wav"), &target.file_path).unwrap();
    assert_eq!(
        s.store
            .finish_analysis(&target, Some(&stamp), Ok(analysis(125.0)))
            .unwrap(),
        None
    );
    assert!(
        !s.store
            .finish_waveform(&waveform, &stamp, &analysis(125.0).waveform)
            .unwrap()
    );
    assert_eq!(row(&s.store)["bpm"], 120.0);
}

#[test]
fn async_job_project_switch_and_undo_cancel_even_identical_inputs() {
    let mut s = Session::new();
    let target = s.store.analysis_targets(&[1]).unwrap().remove(0);
    let waveform = s.store.library_waveform_targets().unwrap().remove(0);
    let stamp = crate::jobs::SourceStamp::read(&target.file_path).unwrap();
    let project = crate::project::collect(&s.store.connection).unwrap();
    let snapshot = crate::project::apply(&mut s.store.connection, &project).unwrap();
    assert_eq!(
        s.store
            .finish_analysis(&target, Some(&stamp), Ok(analysis(125.0)))
            .unwrap(),
        None
    );
    assert!(
        !s.store
            .finish_waveform(&waveform, &stamp, &analysis(125.0).waveform)
            .unwrap()
    );
    let db = &mut s.store.connection;
    let bake = timeline::prepare_bake(db, snapshot.clips[0].id).unwrap();
    restore(db, &snapshot);
    assert!(timeline::commit_bake(db, &bake, "old.wav", None).is_err());
    assert!(!timeline::snapshot(db).unwrap().clips[0].is_baked);
}

#[test]
fn async_job_overlap_rolls_back_beats_waveform_and_clip_geometry() {
    let mut s = Session::new();
    s.store.save_analysis(1, &analysis(120.0)).unwrap();
    let original = timeline::add_clip(&mut s.store.connection, 2, Some(20.0), Some(0)).unwrap();
    let target = s.store.analysis_targets(&[1]).unwrap().remove(0);
    let stamp = crate::jobs::SourceStamp::read(&target.file_path).unwrap();
    let mut candidate = analysis(160.0);
    candidate.waveform.left_max[0] = 0.99;
    assert_eq!(
        s.store
            .finish_analysis(&target, Some(&stamp), Ok(candidate))
            .unwrap(),
        Some(false)
    );
    let after = timeline::snapshot(&s.store.connection).unwrap();
    assert_eq!(
        serde_json::to_value(after).unwrap(),
        serde_json::to_value(original).unwrap()
    );
    assert_eq!(
        s.store
            .connection
            .query_row(
                "SELECT MAX(position_ms) FROM track_beats WHERE track_id=1",
                [],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
        500
    );
    assert_eq!(row(&s.store)["bpm"], 120.0);
    assert!(row(&s.store)["analysisError"].is_string());
}

#[test]
fn async_job_restart_discards_tickets_not_results_and_retries_interrupted_upgrades() {
    let s = Session::new();
    let path = s.dir.join("restart.sqlite");
    let old = {
        let mut store = LibraryStore::open(&path).unwrap();
        store.connection.execute(
            "INSERT INTO library_tracks (file_path,path_key,file_name,duration_ms,sample_rate,channels,
            bpm,first_beat_ms,analysis_version,analysis_status,id3_scanned)
            VALUES (?1,'a','a.wav',8000,44100,2,120,0,1,'analyzing',1)",
            [s.dir.join("a.wav").to_string_lossy()]).unwrap();
        store.save_waveform(1, &analysis(120.0).waveform).unwrap();
        store.analysis_targets(&[1]).unwrap().remove(0)
    };
    let mut store = LibraryStore::open(&path).unwrap();
    assert!(!old.ticket.current(&store.connection).unwrap());
    assert!(store.library_waveform_targets().unwrap().is_empty());
    let initial = row(&store);
    assert_eq!(initial["analysisStatus"], "analyzed");
    assert_eq!(initial["lastAttemptVersion"], 1);
    let target = store.analysis_targets(&[1]).unwrap().remove(0);
    let stamp = crate::jobs::SourceStamp::read(&target.file_path).unwrap();
    store
        .finish_analysis(&target, Some(&stamp), Err("decode".into()))
        .unwrap();
    drop(store);
    let mut store = LibraryStore::open(&path).unwrap();
    let failed = row(&store);
    assert_eq!(failed["analysisStatus"], "analyzed");
    assert_eq!(failed["analysisVersion"], 1);
    assert_eq!(
        failed["lastAttemptVersion"],
        crate::analysis::ANALYSIS_ALGORITHM_VERSION
    );
    assert_eq!(failed["analysisError"], "decode");
    let retry = store.analysis_targets(&[1]).unwrap().remove(0);
    assert_eq!(
        store
            .finish_analysis(&retry, Some(&stamp), Ok(analysis(124.0)))
            .unwrap(),
        Some(true)
    );
    let success = row(&store);
    assert_eq!(
        success["analysisVersion"],
        crate::analysis::ANALYSIS_ALGORITHM_VERSION
    );
    assert!(success["analysisError"].is_null());
}

#[test]
fn async_job_bake_only_latest_can_publish_and_other_lanes_survive() {
    let mut s = Session::new();
    let db = &mut s.store.connection;
    let old = timeline::prepare_bake(db, s.id).unwrap();
    let new = timeline::prepare_bake(db, s.id).unwrap();
    timeline::add_filter_node(db, 1, 9.0, 0.5).unwrap();
    assert!(timeline::commit_bake(db, &old, "old.wav", None).is_err());
    let path = s.dir.join("new.wav");
    write_stereo_wav(&path, &[0.2; 128], &[0.2; 128]).unwrap();
    let after = timeline::commit_bake(db, &new, &path.to_string_lossy(), None).unwrap();
    assert!(after.clips[0].is_baked);
    assert!(
        after
            .filter_nodes
            .iter()
            .any(|node| node.lane == 1 && node.beat == 9.0)
    );
    assert!(timeline::commit_bake(db, &old, "old.wav", None).is_err());
    assert_eq!(playing(db), path);
}

#[test]
fn async_job_bake_sql_refusal_keeps_automation_and_removes_unpublished_wav() {
    let mut s = Session::new();
    let db = &mut s.store.connection;
    let before = timeline::snapshot(db).unwrap();
    let job = timeline::prepare_bake(db, s.id).unwrap();
    let path = s.dir.join("rejected.wav");
    db.execute_batch(
        "CREATE TEMP TRIGGER refuse_bake BEFORE INSERT ON clip_bakes
        BEGIN SELECT RAISE(IGNORE); END;",
    )
    .unwrap();
    {
        let output = crate::audio::render_bake(&job.spec.plan, path.clone(), &mut |_| {}).unwrap();
        assert!(timeline::commit_bake(db, &job, &output.path.to_string_lossy(), None).is_err());
    }
    assert!(!path.exists());
    assert_eq!(
        serde_json::to_value(timeline::snapshot(db).unwrap()).unwrap(),
        serde_json::to_value(before).unwrap()
    );
}

#[test]
fn async_job_reused_track_id_does_not_accept_a_late_failure_or_snap() {
    let mut s = Session::new();
    let target = s.store.analysis_targets(&[2]).unwrap().remove(0);
    let stamp = crate::jobs::SourceStamp::read(&target.file_path).unwrap();
    let db = &s.store.connection;
    let snap = crate::jobs::Ticket::start(db, "snap", 2).unwrap();
    db.execute_batch(
        "CREATE TEMP TABLE track_copy AS SELECT * FROM library_tracks WHERE id=2;
        DELETE FROM library_tracks WHERE id=2;
        INSERT INTO library_tracks SELECT * FROM track_copy;",
    )
    .unwrap();
    assert!(!snap.take(db).unwrap());
    assert_eq!(
        s.store
            .finish_analysis(&target, Some(&stamp), Err("late".into()))
            .unwrap(),
        None
    );
    assert!(serde_json::to_value(s.store.track(2).unwrap()).unwrap()["analysisError"].is_null());
}

fn playing(db: &Connection) -> PathBuf {
    PathBuf::from(&timeline::render_plan(db).unwrap().clips[0].file_path)
}

#[test]
fn remove_track_refuses_an_in_use_track_and_keeps_undo_working() {
    let mut s = Session::new();
    let baked = s.bake("protected.wav", 0.5);
    let muted = timeline::set_clip_muted(&s.store.connection, s.id, true).unwrap();
    let result = s
        .store
        .remove_track(1, &s.dir.join("a.wav").to_string_lossy());
    let after = timeline::snapshot(&s.store.connection).unwrap();
    assert_eq!(after.clips.len(), 1, "Remove Track deleted a muted clip");
    assert!(result.unwrap_err().contains("timeline"));
    assert_eq!(
        serde_json::to_value(after).unwrap(),
        serde_json::to_value(muted).unwrap()
    );
    assert_eq!(s.store.list_tracks().unwrap().len(), 2);
    restore(&mut s.store.connection, &baked);
    assert_eq!(playing(&s.store.connection), s.dir.join("protected.wav"));
}

#[test]
fn remove_track_invalidates_only_its_revisions_even_when_an_import_reuses_the_id() {
    let mut s = Session::new();
    let a = s.bake("kept.wav", 0.5);
    let db = &mut s.store.connection;
    let both = timeline::add_clip(db, 2, Some(4.0), Some(1)).unwrap();
    let other_id = both
        .clips
        .iter()
        .find(|c| c.library_track_id == 2)
        .unwrap()
        .id;
    timeline::remove_clip(db, other_id).unwrap();
    let old_path = s.dir.join("b.wav");
    let original = fs::read(&old_path).unwrap();
    let remaining = s
        .store
        .remove_track(2, &old_path.to_string_lossy())
        .unwrap();
    assert_eq!(remaining.len(), 1);
    assert_eq!(fs::read(&old_path).unwrap(), original);

    for path in [s.dir.join("replacement.wav"), old_path.clone()] {
        if path != old_path {
            fs::copy(&old_path, &path).unwrap();
        }
        s.store
            .import_paths(vec![path.to_string_lossy().into_owned()])
            .unwrap();
        assert_eq!(s.store.track_path(2).unwrap(), path.to_string_lossy());
        if path != old_path {
            assert!(
                s.store
                    .remove_track(2, &old_path.to_string_lossy())
                    .is_err()
            );
            assert_eq!(s.store.list_tracks().unwrap().len(), 2);
        }
        let db = &mut s.store.connection;
        assert!(timeline::restore_snapshot(db, &both).is_err());
        assert_eq!(timeline::snapshot(db).unwrap().clips.len(), 1);
        timeline::set_clip_muted(db, s.id, true).unwrap();
        restore(db, &a);
        assert_eq!(playing(db), s.dir.join("kept.wav"));
        s.store.remove_track(2, &path.to_string_lossy()).unwrap();
    }
}

#[test]
fn undo_bake_restores_source_and_redo_restores_the_render() {
    let mut s = Session::new();
    let before = timeline::snapshot(&s.store.connection).unwrap();
    let baked = s.bake("cooked.wav", 0.5);
    let db = &mut s.store.connection;
    for _ in 0..2 {
        let raw = restore(db, &before);
        assert_eq!(playing(db), s.dir.join("a.wav"));
        assert!(!raw.clips[0].is_baked);
        assert!(
            raw.filter_nodes
                .iter()
                .any(|n| n.beat == 8.0 && n.value == 0.7)
        );
        let again = restore(db, &baked);
        assert_eq!(playing(db), s.dir.join("cooked.wav"));
        assert_eq!(again.clips[0].waveform.as_ref().unwrap().left_max, [0.5]);
        assert!(!again.filter_nodes.iter().any(|n| n.value == 0.7));
    }
}

#[test]
fn undo_delete_twice_keeps_the_bake() {
    let mut s = Session::new();
    let baked = s.bake("cooked.wav", 0.5);
    let db = &mut s.store.connection;
    let empty = timeline::remove_clip(db, s.id).unwrap();
    for _ in 0..2 {
        restore(db, &baked);
        assert_eq!(playing(db), s.dir.join("cooked.wav"));
        assert!(restore(db, &empty).clips.is_empty());
    }
}

#[test]
fn undo_mute_on_replacement_never_plays_the_deleted_clips_bake() {
    let mut s = Session::new();
    let baked = s.bake("cooked.wav", 0.5);
    let db = &mut s.store.connection;
    let deleted = timeline::remove_clip(db, s.id).unwrap();
    let b = timeline::add_clip(db, 2, Some(4.0), Some(0)).unwrap();
    assert_eq!(b.clips[0].id, s.id);
    let muted = timeline::set_clip_muted(db, s.id, true).unwrap();
    for _ in 0..2 {
        restore(db, &b);
        assert_eq!(playing(db), s.dir.join("b.wav"));
        restore(db, &deleted);
        restore(db, &baked);
        assert_eq!(playing(db), s.dir.join("cooked.wav"));
        restore(db, &deleted);
        restore(db, &b);
        assert_eq!(playing(db), s.dir.join("b.wav"));
        assert!(restore(db, &muted).clips[0].muted);
    }
}

// Vrais WAV synthétiques et vraies requêtes de publication, sans relancer ONNX.
fn separate(db: &mut Connection, dir: &Path, id: i64, sample: f32) -> (TimelineSnapshot, PathBuf) {
    let job = crate::stem_job::StemJob::start(db, id, dir.to_owned()).unwrap();
    let pair = crate::audio::stems::StemFiles::stage(
        dir,
        "clip-1",
        [&[sample; 128]; 2],
        [&[-sample; 128]; 2],
        0,
        128,
    )
    .unwrap();
    let vocals = pair.vocals.path.clone();
    let snapshot = job.commit(db, dir, pair, "vocals").unwrap();
    (snapshot, vocals)
}

#[test]
fn undo_unbake_separation_and_second_bake_keep_their_own_audio() {
    let mut s = Session::new();
    let id = s.id;
    let source = timeline::snapshot(&s.store.connection).unwrap();
    let (raw, vox) = separate(&mut s.store.connection, &s.dir, id, 0.25);
    let baked = s.bake("first.wav", 0.5);
    let (with_effects, cooked_vox) = separate(&mut s.store.connection, &s.dir, id, 0.75);
    let (unbaked, _) = timeline::unbake_clip(&mut s.store.connection, id).unwrap();
    let second = s.bake("second.wav", 0.125);
    let db = &mut s.store.connection;
    let steps = [
        (&source, s.dir.join("a.wav")),
        (&raw, vox.clone()),
        (&baked, s.dir.join("first.wav")),
        (&with_effects, cooked_vox),
        (&unbaked, vox),
        (&second, s.dir.join("second.wav")),
    ];
    for _ in 0..2 {
        for (state, path) in steps.iter().rev().skip(1).chain(steps.iter().skip(1)) {
            let actual = restore(db, state);
            assert_eq!(&playing(db), path);
            assert_eq!(
                serde_json::to_value(&actual).unwrap(),
                serde_json::to_value(state).unwrap()
            );
        }
    }
    restore(db, &with_effects);
    let mus = timeline::set_clip_stem(db, id, "instrumental").unwrap();
    assert!(mus.clips[0].has_bake_stems);
    assert!(
        playing(db)
            .to_string_lossy()
            .ends_with("[instrumental].wav")
    );
    let (recovered, _) = timeline::unbake_clip(db, id).unwrap();
    assert!(
        recovered
            .filter_nodes
            .iter()
            .any(|n| n.beat == 8.0 && n.value == 0.7)
    );
    assert!(!recovered.clips[0].has_bake_stems);
}

#[test]
fn split_clip_mute_survives_history_and_reopen_and_is_independent() {
    let mut s = Session::new();
    let db = &mut s.store.connection;
    timeline::set_sidechain_role(db, s.id, timeline::SidechainRole::Ducked).unwrap();
    let before = timeline::set_clip_muted(db, s.id, true).unwrap();
    let cut = timeline::split_timeline_clip(db, s.id, 12.0).unwrap();
    assert_eq!(cut.clips.len(), 2);
    assert!(cut.clips.iter().all(|c| c.muted && c.ducks_under_key));
    let right = cut.clips.iter().find(|c| c.id != s.id).unwrap().id;
    let silent = |db: &Connection| {
        let plan = timeline::render_plan(db).unwrap();
        assert!(plan.clips.is_empty());
        assert_eq!(plan.end_beat, 19.0);
    };
    silent(db);
    let playing = timeline::set_clip_muted(db, right, false).unwrap();
    assert!(playing.clips.iter().find(|c| c.id == s.id).unwrap().muted);
    assert_eq!(
        timeline::render_plan(db)
            .unwrap()
            .clips
            .iter()
            .map(|c| c.id)
            .collect::<Vec<_>>(),
        [right]
    );
    for state in [&cut, &before, &cut] {
        let restored = restore(db, state);
        assert_eq!(restored.clips.len(), state.clips.len());
        assert!(restored.clips.iter().all(|c| c.muted));
        silent(db);
    }
    let path = s.dir.join("mute.mixcanvas");
    crate::project::write_to(db, &path, None).unwrap();
    let file = crate::project::read_from(&path).unwrap();
    let mut fresh = LibraryStore::open(Path::new(":memory:")).unwrap();
    let reopened = crate::project::apply(&mut fresh.connection, &file).unwrap();
    assert_eq!(reopened.clips.len(), 2);
    assert!(reopened.clips.iter().all(|c| c.muted && c.ducks_under_key));
    silent(&fresh.connection);
    let left = reopened
        .clips
        .iter()
        .find(|c| c.visual_start_beat == 6.0)
        .unwrap()
        .id;
    timeline::set_clip_muted(&fresh.connection, left, false).unwrap();
    let plan = timeline::render_plan(&fresh.connection).unwrap();
    assert_eq!(plan.clips.len(), 1);
    assert_eq!(plan.clips[0].id, left);
}

#[test]
fn split_clip_preserves_tempo_curve_and_keeps_only_one_key() {
    for anchor in [8.0, 12.0, 16.0] {
        let mut s = Session::new();
        let db = &mut s.store.connection;
        timeline::set_sidechain_role(db, s.id, timeline::SidechainRole::Key).unwrap();
        timeline::move_tempo_point(db, s.id, anchor).unwrap();
        timeline::set_clip_tempo_target(db, s.id, Some(128.0)).unwrap();
        timeline::add_clip(db, 2, Some(24.0), Some(1)).unwrap();
        let before = timeline::project_timing(db).unwrap().0;
        let cut = timeline::split_timeline_clip(db, s.id, 12.0).unwrap();
        assert!(
            cut.clips
                .iter()
                .all(|c| c.is_sidechain_key == (c.id == s.id) && !c.muted)
        );
        let (after, _) = timeline::project_timing(db).unwrap();
        for beat in 0..=24 {
            let t = beat as f64;
            assert!(
                (before.bpm_at_beat(t) - after.bpm_at_beat(t)).abs() < 1e-9,
                "target at {anchor}, beat {t}: {} -> {}",
                before.bpm_at_beat(t),
                after.bpm_at_beat(t)
            );
        }
        assert_eq!(
            after.signature(),
            timeline::render_plan(db).unwrap().tempo_map.signature()
        );
    }
}

#[test]
fn split_clip_does_not_reactivate_a_target_hidden_by_another_lane() {
    let mut s = Session::new();
    let db = &mut s.store.connection;
    timeline::move_tempo_point(db, s.id, 16.0).unwrap();
    timeline::set_clip_tempo_target(db, s.id, Some(128.0)).unwrap();
    let added = timeline::add_clip(db, 2, Some(16.0), Some(1)).unwrap();
    let other = added.clips.iter().find(|c| c.lane == 1).unwrap().id;
    timeline::set_clip_tempo_target(db, other, Some(132.0)).unwrap();
    let cut = timeline::split_timeline_clip(db, s.id, 12.0).unwrap();
    let active = cut.tempo_points.iter().find(|p| p.beat == 16.0).unwrap();
    assert_eq!((active.clip_id, active.bpm), (Some(other), 132.0));
    assert!(
        cut.clips
            .iter()
            .any(|c| c.id == s.id && c.tempo_target_bpm == Some(128.0))
    );
}

#[test]
fn split_and_clear_keep_the_real_playback_windows_after_two_cycles() {
    let mut s = Session::new();
    s.bake("first.wav", 0.5);
    let db = &mut s.store.connection;
    let (one, vox) = separate(db, &s.dir, s.id, 0.75);
    let split = timeline::split_timeline_clip(db, s.id, 12.0).unwrap();
    let windows = |db: &Connection| {
        timeline::render_plan(db)
            .unwrap()
            .clips
            .into_iter()
            .map(|c| {
                (
                    PathBuf::from(c.file_path),
                    c.visual_start_beat,
                    c.duration_beats,
                    c.trim_start_beats,
                    c.trim_end_beats,
                )
            })
            .collect::<Vec<_>>()
    };
    let expected = windows(db);
    assert_eq!(expected.len(), 2);
    assert!(expected.iter().all(|c| c.0 == vox));
    let empty = timeline::clear_timeline(db).unwrap();
    for _ in 0..2 {
        for state in [&split, &one, &split, &empty] {
            let actual = restore(db, state);
            assert_eq!(
                serde_json::to_value(actual).unwrap(),
                serde_json::to_value(state).unwrap()
            );
            if state.clips.len() == 2 {
                assert_eq!(windows(db), expected);
            }
        }
    }
}

#[test]
fn first_save_retargets_undo_only_media_and_reopening_invalidates_old_revisions() {
    use crate::media::MediaProject;
    let mut s = Session::new();
    let draft = MediaProject::draft();
    let dir = s.dir.join(draft.folder()).join("stems");
    let db = &mut s.store.connection;
    let (with_vox, vox) = separate(db, &dir, s.id, 0.75);
    let empty = timeline::clear_timeline(db).unwrap();
    assert!(
        crate::media::sweep_orphans(db, &s.dir, &draft)
            .unwrap()
            .is_empty()
    );
    assert!(vox.exists());
    let saved = draft.saved_as(&s.dir.join("x.mixcanvas"));
    draft.save(db, &s.dir, &saved).unwrap();
    for _ in 0..2 {
        restore(db, &with_vox);
        assert_eq!(
            playing(db),
            s.dir
                .join(saved.folder())
                .join("stems")
                .join(vox.file_name().unwrap())
        );
        restore(db, &empty);
    }
    restore(db, &with_vox);
    let project = crate::project::collect(db).unwrap();
    crate::project::apply(db, &project).unwrap();
    let before = playing(db);
    assert!(timeline::restore_snapshot(db, &with_vox).is_err());
    assert_eq!(playing(db), before);
}

#[test]
fn mismatched_revision_rolls_back_the_entire_edit() {
    let mut s = Session::new();
    let mut before = timeline::snapshot(&s.store.connection).unwrap();
    let cooked = s.bake("first.wav", 0.5);
    let db = &mut s.store.connection;
    before.clips[0].library_track_id = 2;
    before.project_bpm = 80.0;
    assert!(timeline::restore_snapshot(db, &before).is_err());
    assert_eq!(
        serde_json::to_value(timeline::snapshot(db).unwrap()).unwrap(),
        serde_json::to_value(cooked).unwrap()
    );
    assert_eq!(playing(db), s.dir.join("first.wav"));
}

#[test]
fn fifty_mutes_share_one_bake_and_retiring_it_does_not_delete_the_wav() {
    let mut s = Session::new();
    let baked = s.bake("first.wav", 0.5);
    let db = &mut s.store.connection;
    let revision = &baked.clips[0].media_revision;
    for i in 0..50 {
        let next = timeline::set_clip_muted(db, s.id, i % 2 == 0).unwrap();
        assert_eq!(&next.clips[0].media_revision, revision);
    }
    let count = |db: &Connection| {
        db.query_row("SELECT count(*) FROM history_clip_bakes", [], |r| {
            r.get::<_, i64>(0)
        })
        .unwrap()
    };
    crate::media_history::release(db, std::slice::from_ref(revision)).unwrap();
    assert_eq!(count(db), 1);
    timeline::unbake_clip(db, s.id).unwrap();
    crate::media_history::release(db, std::slice::from_ref(revision)).unwrap();
    assert_eq!(count(db), 0);
    assert!(s.dir.join("first.wav").is_file());
    assert!(timeline::restore_snapshot(db, &baked).is_err());
    assert_eq!(playing(db), s.dir.join("a.wav"));
}
