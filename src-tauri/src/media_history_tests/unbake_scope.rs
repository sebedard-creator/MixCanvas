//! Automation et groupes conservés par BAKE, indépendamment du rendu du WAV.
use super::{Session, restore};
use crate::timeline::{self, TimelineSnapshot};

#[test]
fn right_unbake_keeps_left_edits_and_splits_stored_strokes() {
    let mut s = Session::new();
    triangle(&mut s, 11.5);
    s.bake("right.wav", 0.2);
    let cut = timeline::split_timeline_clip(&mut s.store.connection, s.id, 12.0).unwrap();
    let right = cut.clips.iter().find(|c| c.id != s.id).unwrap().id;
    let edited = triangle(&mut s, 8.0);
    let db = &mut s.store.connection;
    let (after, _) = timeline::unbake_clip(db, right).unwrap();
    for node in edited.volume_nodes.iter().filter(|n| n.beat < 12.0) {
        assert!(after.volume_nodes.contains(node));
    }
    let (both, _) = timeline::unbake_clip(db, s.id).unwrap();
    let group = |beat| {
        both.volume_nodes
            .iter()
            .find(|n| n.beat == beat)
            .unwrap()
            .draw_group_id
            .unwrap()
    };
    assert_ne!(group(11.5), group(12.0));
    assert_eq!(group(12.0), group(12.5));
    let kept = timeline::delete_draw_group(db, group(11.5)).unwrap();
    assert!(
        kept.volume_nodes
            .iter()
            .any(|n| n.beat == 12.0 && n.gain_db == Some(-18.0))
    );
}

#[test]
fn moved_bake_recovers_group_after_project_reopen() {
    let mut s = Session::new();
    triangle(&mut s, 7.0);
    s.bake("move.wav", 0.2);
    timeline::move_clip(&mut s.store.connection, s.id, 12.0, 1).unwrap();
    triangle(&mut s, 7.0);
    let path = s.dir.join("test.mixcanvas");
    crate::project::write_to(&s.store.connection, &path, None).unwrap();
    let file = crate::project::read_from(&path).unwrap();
    s.store = super::LibraryStore::open(std::path::Path::new(":memory:")).unwrap();
    let db = &mut s.store.connection;
    let opened = crate::project::apply(db, &file).unwrap();
    let (after, _) = timeline::unbake_clip(db, opened.clips[0].id).unwrap();
    let moved = after.draw_groups.iter().find(|g| g.lane == 1).unwrap();
    assert_eq!((moved.start_beat, moved.end_beat), (15.0, 16.0));
    assert_eq!(
        after
            .volume_nodes
            .iter()
            .filter(|n| n.lane == 1 && n.draw_group_id == Some(moved.id))
            .count(),
        3
    );
    let deleted = timeline::delete_draw_group(db, moved.id).unwrap();
    assert_eq!(deleted.draw_groups, opened.draw_groups);
}

#[test]
fn a_stroke_spanning_the_clip_keeps_independent_outside_sections() {
    let mut s = Session::new();
    let beats = [4.0, 5.0, 6.5, 12.0, 19.5, 20.0];
    let nodes = beats.map(|b| (b, -12.0));
    let original =
        timeline::draw_volume_shape(&mut s.store.connection, 0, 4.0, 20.0, &nodes, "step", 2.0)
            .unwrap();
    let baked = s.bake("long.wav", 0.2);
    assert_eq!(baked.draw_groups.len(), 2);
    assert!(
        baked
            .draw_groups
            .iter()
            .all(|g| g.end_beat < 6.0 || g.start_beat > 19.0)
    );
    let (after, _) = timeline::unbake_clip(&mut s.store.connection, s.id).unwrap();
    let center = after
        .draw_groups
        .iter()
        .find(|g| g.start_beat >= 6.0 && g.end_beat <= 19.0)
        .unwrap();
    let deleted = timeline::delete_draw_group(&mut s.store.connection, center.id).unwrap();
    for n in original
        .volume_nodes
        .iter()
        .filter(|n| n.beat < 6.0 || n.beat > 19.0)
    {
        assert!(
            deleted
                .volume_nodes
                .iter()
                .any(|p| p.id == n.id && p.beat == n.beat && p.gain_db == n.gain_db)
        );
    }
}

#[test]
fn a_failed_restore_is_atomic() {
    let mut s = Session::new();
    triangle(&mut s, 7.0);
    s.bake("rollback.wav", 0.2);
    let edit = triangle(&mut s, 10.0);
    let db = &mut s.store.connection;
    db.execute_batch(
        "CREATE TEMP TRIGGER fail_restore BEFORE INSERT ON timeline_draw_groups
                BEGIN SELECT RAISE(ABORT, 'cannot restore draw'); END;",
    )
    .unwrap();
    assert!(
        timeline::unbake_clip(db, s.id)
            .unwrap_err()
            .contains("cannot restore draw")
    );
    let after = timeline::snapshot(db).unwrap();
    assert!(after.clips[0].is_baked);
    assert_eq!(after.volume_nodes, edit.volume_nodes);
    assert_eq!(after.filter_nodes, edit.filter_nodes);
    assert_eq!(after.pan_nodes, edit.pan_nodes);
    assert_eq!(after.draw_groups, edit.draw_groups);
}

#[test]
fn a_manual_point_in_a_draw_is_not_adopted_by_the_group() {
    let mut s = Session::new();
    triangle(&mut s, 7.0);
    s.store
        .connection
        .execute(
            "UPDATE timeline_volume_nodes SET draw_group_id=NULL WHERE beat=7.5",
            [],
        )
        .unwrap();
    s.bake("manual.wav", 0.2);
    let db = &mut s.store.connection;
    let (restored, _) = timeline::unbake_clip(db, s.id).unwrap();
    let after = timeline::delete_draw_group(db, restored.draw_groups[0].id).unwrap();
    assert!(
        after
            .volume_nodes
            .iter()
            .any(|n| n.beat == 7.5 && n.draw_group_id.is_none() && n.gain_db == Some(-18.0))
    );
}

#[test]
fn legacy_bake_with_wide_handles_and_shared_restore_range_is_bounded() {
    let mut s = Session::new();
    s.bake("legacy.wav", 0.2);
    timeline::split_timeline_clip(&mut s.store.connection, s.id, 12.0).unwrap();
    // Before this change both clips had an identical snapshot including the handles.
    s.store.connection.execute("UPDATE clip_bakes SET removed=?1",
        [r#"{"lane":0,"fromBeat":4,"toBeat":20,"volume":[[5,-15],[8,-9],[12,-5],[16,-8]],"pan":[],"filter":[]}"#]).unwrap();
    triangle(&mut s, 4.5);
    let edited = triangle(&mut s, 12.0);
    let (after, _) = timeline::unbake_clip(&mut s.store.connection, s.id).unwrap();
    assert!(
        after
            .volume_nodes
            .iter()
            .any(|n| n.beat == 8.0 && n.gain_db == Some(-9.0) && n.draw_group_id.is_none())
    );
    assert_eq!(edited.draw_groups, after.draw_groups);
    for node in edited
        .volume_nodes
        .iter()
        .filter(|n| n.beat < 6.0 || n.beat >= 12.0)
    {
        assert!(after.volume_nodes.contains(node));
    }
}

fn triangle(s: &mut Session, start: f64) -> TimelineSnapshot {
    timeline::draw_volume_shape(
        &mut s.store.connection,
        0,
        start,
        start + 1.0,
        &[(start, -4.0), (start + 0.5, -18.0), (start + 1.0, -4.0)],
        "triangle",
        1.0,
    )
    .unwrap()
}

#[test]
fn both_draw_kinds_recover_their_points_and_delete_independently() {
    let mut s = Session::new();
    triangle(&mut s, 7.0);
    timeline::draw_pan_shape(
        &mut s.store.connection,
        0,
        7.0,
        8.0,
        &[(7.0, 0.0), (7.5, -1.0), (8.0, 0.0)],
        "sine",
        0.5,
    )
    .unwrap();
    let baked = s.bake("print.wav", 0.2);
    let (after, _) = timeline::unbake_clip(&mut s.store.connection, s.id).unwrap();
    let vol = after
        .draw_groups
        .iter()
        .find(|g| g.kind == "volume")
        .unwrap();
    let pan = after.draw_groups.iter().find(|g| g.kind == "pan").unwrap();
    assert_eq!(
        after
            .volume_nodes
            .iter()
            .filter(|n| n.draw_group_id == Some(vol.id))
            .count(),
        3
    );
    assert_eq!(
        after
            .pan_nodes
            .iter()
            .filter(|n| n.draw_group_id == Some(pan.id))
            .count(),
        3
    );
    assert_eq!(
        (vol.shape.as_str(), vol.period, vol.start_beat, vol.end_beat),
        ("triangle", 1.0, 7.0, 8.0)
    );
    assert_eq!((pan.shape.as_str(), pan.period), ("sine", 0.5));
    assert!(baked.draw_groups.is_empty());
    let deleted = timeline::delete_draw_group(&mut s.store.connection, vol.id).unwrap();
    assert!(!deleted.volume_nodes.iter().any(|n| n.beat == 7.5));
    assert_eq!(deleted.pan_nodes, after.pan_nodes);
    assert_eq!(deleted.filter_nodes, after.filter_nodes);
}

#[test]
fn audio_handles_do_not_own_automation() {
    let mut s = Session::new(); // Source 4..20, partie visible 6..19.
    let original = triangle(&mut s, 4.5);
    let baked = s.bake("trimmed.wav", 0.2);
    let edited = timeline::add_filter_node(&s.store.connection, 0, 19.5, -0.6).unwrap();
    let (after, _) = timeline::unbake_clip(&mut s.store.connection, s.id).unwrap();
    for node in original
        .volume_nodes
        .iter()
        .filter(|n| n.beat < 6.0 || n.beat > 19.0)
    {
        assert!(baked.volume_nodes.contains(node) && after.volume_nodes.contains(node));
    }
    assert!(
        after
            .filter_nodes
            .contains(edited.filter_nodes.iter().find(|n| n.beat == 19.5).unwrap())
    );
}

#[test]
fn left_unbake_preserves_the_right_halfs_edits_including_the_cut() {
    let mut s = Session::new();
    triangle(&mut s, 7.0);
    s.bake("split.wav", 0.3);
    timeline::split_timeline_clip(&mut s.store.connection, s.id, 12.0).unwrap();
    let edited = triangle(&mut s, 12.0);
    let (after, _) = timeline::unbake_clip(&mut s.store.connection, s.id).unwrap();
    for node in edited.volume_nodes.iter().filter(|n| n.beat >= 12.0) {
        assert!(after.volume_nodes.contains(node), "missing {node:?}");
    }
    assert!(after.clips.iter().any(|c| c.id != s.id && c.is_baked));
    let redo = restore(&mut s.store.connection, &edited);
    assert!(redo.clips.iter().all(|c| c.is_baked));
}
