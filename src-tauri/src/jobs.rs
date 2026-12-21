//! Les tickets sont privés à la connexion. Une révision périmée ne peut
//! publier ni un résultat ni une erreur dans une autre session.
use std::{path::Path, time::SystemTime};

use rusqlite::{Connection, params};

use crate::library::{database_read_error, database_write_error};

pub(crate) fn init(db: &Connection) -> Result<(), String> {
    db.execute_batch(
        "CREATE TEMP TABLE pending_jobs (
            kind TEXT NOT NULL, subject INTEGER NOT NULL, ticket TEXT NOT NULL,
            PRIMARY KEY(kind,subject)
         );
         CREATE TEMP TRIGGER forget_track_jobs AFTER DELETE ON main.library_tracks BEGIN
            DELETE FROM pending_jobs WHERE subject=OLD.id AND kind IN ('analysis','waveform','snap');
         END;
         CREATE TEMP TRIGGER revise_track_jobs AFTER UPDATE OF file_path, manual_bpm,
           manual_first_beat_ms, bpm, first_beat_ms, duration_ms ON main.library_tracks
         BEGIN
            DELETE FROM pending_jobs WHERE subject=OLD.id AND kind IN ('analysis','waveform','snap');
         END;
         CREATE TEMP TRIGGER forget_clip_jobs AFTER DELETE ON main.timeline_clips BEGIN
            DELETE FROM pending_jobs WHERE subject=OLD.id AND kind IN ('bake','stems');
         END;
         CREATE TEMP TRIGGER revise_clip_jobs AFTER UPDATE ON main.timeline_clips BEGIN
            DELETE FROM pending_jobs WHERE subject=OLD.id AND kind IN ('bake','stems');
         END;
         CREATE TEMP TRIGGER attach_bake AFTER INSERT ON main.clip_bakes BEGIN
            DELETE FROM pending_jobs WHERE subject=NEW.clip_id AND kind IN ('bake','stems');
         END;
         CREATE TEMP TRIGGER detach_bake AFTER DELETE ON main.clip_bakes BEGIN
            DELETE FROM pending_jobs WHERE subject=OLD.clip_id AND kind IN ('bake','stems');
         END;"
    ).map_err(database_write_error)
}

pub(crate) fn cancel_all(db: &Connection) -> Result<(), String> {
    db.execute("DELETE FROM temp.pending_jobs", [])
        .map_err(database_write_error)?;
    Ok(())
}

#[derive(Debug)]
pub(crate) struct Ticket {
    kind: &'static str,
    id: i64,
    token: String,
}

impl Ticket {
    pub fn start(db: &Connection, kind: &'static str, id: i64) -> Result<Self, String> {
        let token = uuid::Uuid::new_v4().to_string();
        db.execute(
            "INSERT OR REPLACE INTO temp.pending_jobs VALUES (?1,?2,?3)",
            params![kind, id, token],
        )
        .map_err(database_write_error)?;
        Ok(Self { kind, id, token })
    }

    pub fn current(&self, db: &Connection) -> Result<bool, String> {
        db.query_row(
            "SELECT EXISTS(SELECT 1 FROM temp.pending_jobs
            WHERE kind=?1 AND subject=?2 AND ticket=?3)",
            params![self.kind, self.id, self.token],
            |row| row.get(0),
        )
        .map_err(database_read_error)
    }

    pub fn take(&self, db: &Connection) -> Result<bool, String> {
        db.execute(
            "DELETE FROM temp.pending_jobs WHERE kind=?1 AND subject=?2 AND ticket=?3",
            params![self.kind, self.id, self.token],
        )
        .map(|n| n == 1)
        .map_err(database_write_error)
    }
}

#[derive(Debug, PartialEq)]
pub(crate) struct SourceStamp {
    identity: same_file::Handle,
    bytes: u64,
    modified: SystemTime,
}

impl SourceStamp {
    pub fn read(path: &Path) -> Result<Self, String> {
        let error = |e| format!("Cannot check {}: {e}", path.display());
        let identity = same_file::Handle::from_path(path).map_err(error)?;
        let meta = identity.as_file().metadata().map_err(error)?;
        Ok(Self {
            identity,
            bytes: meta.len(),
            modified: meta.modified().map_err(error)?,
        })
    }

    pub fn matches(&self, path: &Path) -> bool {
        Self::read(path).is_ok_and(|now| now == *self)
    }
}
