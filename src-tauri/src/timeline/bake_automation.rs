//! A WAV can extend well beyond the visible clip. Only the visible interval
//! owns lane edits. The old tuple arrays remain readable in both directions.
use rusqlite::{Transaction, params};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

use super::{
    DEFAULT_TRACK_GAIN_DB, PAN_CENTRE, RemovedAutomation, TimelineClip, TimelineSnapshot,
    database_read_error, database_write_error, snapshot, validate_draw_metadata,
    validate_restored_beat,
};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct SavedDraw {
    kind: String,
    shape: String,
    period: f64,
    start: f64,
    end: f64,
    // The values are in volume/pan. Membership is exact, not a range:
    // a manually replaced point in a stroke must stay a manual node.
    beats: Vec<f64>,
}

impl RemovedAutomation {
    pub(super) fn shift_draws(&mut self, delta: f64) -> Result<(), String> {
        for draw in &mut self.draws {
            draw.start += delta;
            draw.end += delta;
            validate_restored_beat(draw.start)?;
            validate_restored_beat(draw.end)?;
            for beat in &mut draw.beats {
                *beat += delta;
                validate_restored_beat(*beat)?;
            }
        }
        Ok(())
    }

    fn contains(&self, beat: f64) -> bool {
        beat >= self.from_beat
            && (beat < self.to_beat || (!self.exclusive_end && beat == self.to_beat))
    }

    fn clip_to(&mut self, from: f64, to: f64, exclusive: bool) {
        // A duplicate took no automation.
        if self.from_beat > self.to_beat {
            return;
        }
        self.from_beat = self.from_beat.max(from);
        if to < self.to_beat {
            self.to_beat = to;
            self.exclusive_end = exclusive;
        } else if self.to_beat == to {
            self.exclusive_end |= exclusive;
        }
        let (start, end, open) = (self.from_beat, self.to_beat, self.exclusive_end);
        let inside = |b: f64| b >= start && (b < end || (!open && b == end));
        self.volume.retain(|n| inside(n.0));
        self.pan.retain(|n| inside(n.0));
        self.filter.retain(|n| inside(n.0));
        self.draws.retain_mut(|draw| {
            draw.beats.retain(|&b| inside(b));
            draw.start = draw.start.max(start);
            draw.end = draw.end.min(end);
            // Hit testing in the editor includes both ends. Don't let the
            // left fragment claim a right-click exactly on the cut.
            if open
                && draw.end == end
                && let Some(&last) = draw.beats.last()
            {
                draw.end = last;
            }
            !draw.beats.is_empty()
        });
    }

    fn limit_to_clip(
        &mut self,
        timeline: &TimelineSnapshot,
        clip: &TimelineClip,
    ) -> Result<(), String> {
        if self.from_beat > self.to_beat {
            return Ok(());
        }
        if self.lane != clip.lane {
            return Err("The stored automation belongs to another track.".into());
        }
        let (mut from, mut to) = (clip.visual_start_beat, clip.visual_end_beat);
        let mut open = false;
        // A cut belongs to the clip starting there. Also protect the tiny
        // overlaps tolerated by the timeline's musical snap.
        for other in timeline
            .clips
            .iter()
            .filter(|c| c.id != clip.id && c.lane == clip.lane)
        {
            if other.visual_start_beat < clip.visual_start_beat {
                from = from.max(other.visual_end_beat);
            } else if other.visual_start_beat <= to {
                to = other.visual_start_beat;
                open = true;
            }
        }
        self.clip_to(from, to, open);
        Ok(())
    }
}

pub(super) fn capture(
    timeline: &TimelineSnapshot,
    clip: &TimelineClip,
) -> Result<RemovedAutomation, String> {
    let lane = clip.lane;
    let mut saved = RemovedAutomation {
        lane,
        from_beat: clip.visual_start_beat,
        to_beat: clip.visual_end_beat,
        ..Default::default()
    };
    saved.limit_to_clip(timeline, clip)?;
    if saved.from_beat >= saved.to_beat {
        return Err("No exclusive clip range to bake.".into());
    }
    let mut members = HashMap::<i64, Vec<f64>>::new();
    for n in &timeline.volume_nodes {
        if n.lane == lane && saved.contains(n.beat) {
            saved.volume.push((n.beat, n.gain_db));
            if let Some(id) = n.draw_group_id {
                members.entry(id).or_default().push(n.beat);
            }
        }
    }
    for n in &timeline.pan_nodes {
        if n.lane == lane && saved.contains(n.beat) {
            saved.pan.push((n.beat, n.value));
            if let Some(id) = n.draw_group_id {
                members.entry(id).or_default().push(n.beat);
            }
        }
    }
    for n in &timeline.filter_nodes {
        if n.lane == lane && saved.contains(n.beat) {
            saved.filter.push((n.beat, n.value, n.tension));
        }
    }
    for group in &timeline.draw_groups {
        if let Some(beats) = members.remove(&group.id) {
            saved.draws.push(SavedDraw {
                kind: group.kind.clone(),
                shape: group.shape.clone(),
                period: group.period,
                start: group.start_beat.max(saved.from_beat),
                end: group.end_beat.min(saved.to_beat),
                beats,
            });
        }
    }
    Ok(saved)
}

fn decode(raw: &str) -> Result<RemovedAutomation, String> {
    serde_json::from_str(raw).map_err(|e| format!("The stored automation could not be read: {e}"))
}

// A lane is continuous even when the audio is split. Keep the value on each
// side so restoring one half cannot pull the other half into a long ramp.
#[derive(Clone, Copy)]
struct Edge {
    gain: Option<f64>,
    pan: f64,
    filter: f64,
    tension: f64,
}

impl Edge {
    fn sample(data: &RemovedAutomation, map: &super::TempoMap, beat: f64) -> Self {
        let interpolate = |a: f64, b: f64, tension: f64| {
            let start = map.seconds_at_beat(a);
            let end = map.seconds_at_beat(b);
            let progress = (map.seconds_at_beat(beat) - start) / (end - start);
            progress.clamp(0.0, 1.0).powf(2.0_f64.powf(2.0 * tension))
        };
        let (lo, hi) = data
            .volume
            .split_at(data.volume.partition_point(|n| n.0 <= beat));
        let gain = match (lo.last(), hi.first()) {
            (Some(&(a, x)), Some(&(b, y))) if a != beat => {
                super::volume_segment_db(x, y, interpolate(a, b, 0.0))
            }
            (Some(n), _) | (None, Some(n)) => n.1,
            _ => Some(DEFAULT_TRACK_GAIN_DB),
        };
        let (lo, hi) = data.pan.split_at(data.pan.partition_point(|n| n.0 <= beat));
        let pan = match (lo.last(), hi.first()) {
            (Some(&(a, x)), Some(&(b, y))) => x + (y - x) * interpolate(a, b, 0.0),
            (Some(n), _) | (None, Some(n)) => n.1,
            _ => PAN_CENTRE,
        };
        let (lo, hi) = data
            .filter
            .split_at(data.filter.partition_point(|n| n.0 <= beat));
        let (filter, tension) = match (lo.last(), hi.first()) {
            (Some(&(a, x, t)), Some(&(b, y, _))) => (x + (y - x) * interpolate(a, b, t), t),
            (Some(&(_, x, t)), None) => (x, t),
            _ => (0.0, 0.0),
        };
        Self {
            gain,
            pan,
            filter,
            tension,
        }
    }

    fn anchor(self, data: &mut RemovedAutomation, beat: f64) {
        macro_rules! insert {
            ($nodes:expr, $point:expr) => {
                if let Err(i) = $nodes.binary_search_by(|n| n.0.total_cmp(&beat)) {
                    $nodes.insert(i, $point);
                }
            };
        }
        insert!(data.volume, (beat, self.gain));
        insert!(data.pan, (beat, self.pan));
        insert!(data.filter, (beat, self.filter, self.tension));
    }
}

fn isolate_cut(
    tx: &Transaction<'_>,
    saved: &mut RemovedAutomation,
    cut: f64,
) -> Result<(), String> {
    let lane = saved.lane;
    let (map, _) = super::project_timing(tx)?;
    let live = RemovedAutomation {
        volume: super::volume_nodes(tx)?
            .into_iter()
            .filter(|n| n.lane == lane)
            .map(|n| (n.beat, n.gain_db))
            .collect(),
        pan: super::pan_nodes(tx)?
            .into_iter()
            .filter(|n| n.lane == lane)
            .map(|n| (n.beat, n.value))
            .collect(),
        filter: super::filter_nodes(tx)?
            .into_iter()
            .filter(|n| n.lane == lane)
            .map(|n| (n.beat, n.value, n.tension))
            .collect(),
        ..Default::default()
    };
    // The last frame of the left side and the first frame of the right side
    // must be distinct, including under a tempo ramp.
    const PRINT_SAMPLE_RATE: f64 = 44_100.0;
    let left = map.beat_at_seconds((map.seconds_at_beat(cut) - 1.0 / PRINT_SAMPLE_RATE).max(0.0));
    for beat in [left, cut] {
        if !saved.contains(beat) {
            continue;
        }
        let edge = Edge::sample(&live, &map, beat);
        Edge::sample(saved, &map, beat).anchor(saved, beat);
        tx.execute(
            "INSERT INTO timeline_volume_nodes (lane,beat,gain_db)
             VALUES (?1,?2,?3) ON CONFLICT(lane,beat) DO NOTHING",
            params![lane, beat, edge.gain],
        )
        .map_err(database_write_error)?;
        tx.execute(
            "INSERT INTO timeline_pan_nodes (lane,beat,value)
             VALUES (?1,?2,?3) ON CONFLICT(lane,beat) DO NOTHING",
            params![lane, beat, edge.pan],
        )
        .map_err(database_write_error)?;
        tx.execute(
            "INSERT INTO timeline_filter_nodes (lane,beat,value,tension)
             VALUES (?1,?2,?3,?4) ON CONFLICT(lane,beat) DO NOTHING",
            params![lane, beat, edge.filter, edge.tension],
        )
        .map_err(database_write_error)?;
    }
    Ok(())
}

pub(super) fn split(tx: &Transaction<'_>, left: i64, right: i64, cut: f64) -> Result<(), String> {
    let raw: String = tx
        .query_row(
            "SELECT removed FROM clip_bakes WHERE clip_id=?1",
            [left],
            |r| r.get(0),
        )
        .map_err(database_read_error)?;
    let mut saved = decode(&raw)?;
    if saved.from_beat > saved.to_beat {
        return Ok(());
    }
    if cut > saved.from_beat && cut < saved.to_beat {
        isolate_cut(tx, &mut saved, cut)?;
    }
    for (id, from, to, open) in [
        (left, saved.from_beat, cut, true),
        (right, cut, saved.to_beat, false),
    ] {
        let mut part = saved.clone();
        part.clip_to(from, to, open);
        let text = serde_json::to_string(&part).map_err(|e| e.to_string())?;
        tx.execute(
            "UPDATE clip_bakes SET removed=?2 WHERE clip_id=?1",
            params![id, text],
        )
        .map_err(database_write_error)?;
    }
    Ok(())
}

const TABLES: [(&str, &str, f64); 3] = [
    ("timeline_volume_nodes", "gain_db", DEFAULT_TRACK_GAIN_DB),
    ("timeline_pan_nodes", "value", PAN_CENTRE),
    ("timeline_filter_nodes", "value", 0.0),
];

// Keep the hit area for Delete Draw on the surviving points only. If a
// stroke crosses both edges, the two tails must not share a Delete action.
fn trim_live_draws(
    tx: &Transaction<'_>,
    table: &str,
    saved: &RemovedAutomation,
    end_op: &str,
) -> Result<(), String> {
    let mut query = tx
        .prepare(&format!(
            "SELECT draw_group_id, MAX(CASE WHEN beat < ?2 THEN beat END),
                 MIN(CASE WHEN NOT (beat {end_op} ?3) THEN beat END)
         FROM {table} WHERE lane=?1 AND draw_group_id IS NOT NULL
         GROUP BY draw_group_id HAVING MAX(beat>=?2 AND beat {end_op} ?3)"
        ))
        .map_err(database_read_error)?;
    let groups = query
        .query_map(params![saved.lane, saved.from_beat, saved.to_beat], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, Option<f64>>(1)?,
                row.get::<_, Option<f64>>(2)?,
            ))
        })
        .map_err(database_read_error)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(database_read_error)?;

    for (id, left, right) in groups {
        if let (Some(_), Some(start)) = (left, right) {
            let inserted = tx
                .execute(
                    "INSERT INTO timeline_draw_groups (kind,lane,start_beat,end_beat,shape,period)
                 SELECT kind,lane,?2,end_beat,shape,period FROM timeline_draw_groups WHERE id=?1",
                    params![id, start],
                )
                .map_err(database_write_error)?;
            if inserted != 1 {
                return Err("A Draw group is missing.".into());
            }
            tx.execute(
                &format!("UPDATE {table} SET draw_group_id=?1 WHERE lane=?2 AND draw_group_id=?3 AND beat>=?4"),
                params![tx.last_insert_rowid(), saved.lane, id, start],
            ).map_err(database_write_error)?;
        }
        match (left, right) {
            (Some(end), _) => tx.execute(
                "UPDATE timeline_draw_groups SET end_beat=?2 WHERE id=?1",
                params![id, end],
            ),
            (None, Some(start)) => tx.execute(
                "UPDATE timeline_draw_groups SET start_beat=?2 WHERE id=?1",
                params![id, start],
            ),
            (None, None) => tx.execute("DELETE FROM timeline_draw_groups WHERE id=?1", [id]),
        }
        .map_err(database_write_error)?;
    }
    Ok(())
}

fn erase(tx: &Transaction<'_>, saved: &RemovedAutomation) -> Result<(), String> {
    let end_op = if saved.exclusive_end { "<" } else { "<=" };
    for (table, _, _) in TABLES {
        if table != "timeline_filter_nodes" {
            trim_live_draws(tx, table, saved, end_op)?;
        }
        tx.execute(
            &format!("DELETE FROM {table} WHERE lane=?1 AND beat>=?2 AND beat {end_op} ?3"),
            params![saved.lane, saved.from_beat, saved.to_beat],
        )
        .map_err(database_write_error)?;
    }
    Ok(())
}

pub(super) fn flatten(tx: &Transaction<'_>, saved: &RemovedAutomation) -> Result<(), String> {
    erase(tx, saved)?;
    let end = if saved.exclusive_end {
        saved.to_beat - 0.00001_f64.min((saved.to_beat - saved.from_beat) / 2.0)
    } else {
        saved.to_beat
    };
    for (table, column, rest) in TABLES {
        for beat in [saved.from_beat, end] {
            tx.execute(
                &format!("INSERT INTO {table} (lane,beat,{column}) VALUES (?1,?2,?3)"),
                params![saved.lane, beat, rest],
            )
            .map_err(database_write_error)?;
        }
    }
    Ok(())
}

pub(super) fn restore(
    tx: &Transaction<'_>,
    id: i64,
    raw: &str,
) -> Result<RemovedAutomation, String> {
    let mut saved = decode(raw)?;
    let timeline = snapshot(tx)?;
    let clip = timeline
        .clips
        .iter()
        .find(|c| c.id == id)
        .ok_or("The baked clip no longer exists.")?;
    // Recheck at publication too: trimming, moving a neighbour, or reopening
    // an older project may have changed what is safe to replace.
    saved.limit_to_clip(&timeline, clip)?;
    if saved.from_beat >= saved.to_beat {
        return Ok(saved);
    }
    erase(tx, &saved)?;
    let mut groups = HashMap::new();
    for draw in &saved.draws {
        validate_draw_metadata(&draw.shape, draw.period)?;
        tx.execute(
            "INSERT INTO timeline_draw_groups (kind,lane,start_beat,end_beat,shape,period)
            VALUES (?1,?2,?3,?4,?5,?6)",
            params![
                draw.kind,
                saved.lane,
                draw.start,
                draw.end,
                draw.shape,
                draw.period
            ],
        )
        .map_err(database_write_error)?;
        let group_id = tx.last_insert_rowid();
        for beat in &draw.beats {
            groups.insert((draw.kind.as_str(), beat.to_bits()), group_id);
        }
    }
    let mut volume = tx
        .prepare(
            "INSERT INTO timeline_volume_nodes (lane,beat,gain_db,draw_group_id)
         VALUES (?1,?2,?3,?4)",
        )
        .map_err(database_write_error)?;
    let mut pan = tx
        .prepare(
            "INSERT INTO timeline_pan_nodes (lane,beat,value,draw_group_id)
         VALUES (?1,?2,?3,?4)",
        )
        .map_err(database_write_error)?;
    let mut filter = tx
        .prepare(
            "INSERT INTO timeline_filter_nodes (lane,beat,value,tension)
         VALUES (?1,?2,?3,?4)",
        )
        .map_err(database_write_error)?;
    for (beat, gain) in &saved.volume {
        volume
            .execute(params![
                saved.lane,
                beat,
                gain,
                groups.remove(&("volume", beat.to_bits()))
            ])
            .map_err(database_write_error)?;
    }
    for (beat, value) in &saved.pan {
        pan.execute(params![
            saved.lane,
            beat,
            value,
            groups.remove(&("pan", beat.to_bits()))
        ])
        .map_err(database_write_error)?;
    }
    if !groups.is_empty() {
        return Err("Stored Draw points do not match the automation.".into());
    }
    for (beat, value, tension) in &saved.filter {
        filter
            .execute(params![saved.lane, beat, value, tension])
            .map_err(database_write_error)?;
    }
    Ok(saved)
}
