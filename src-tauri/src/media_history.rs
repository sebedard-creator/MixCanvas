//! Révisions des médias d'Undo/Redo, privées à la connexion de la fenêtre.
//! Les piles JS ne transportent ni chemin de rendu, ni crêtes, ni automation enfouie.
use rusqlite::{Connection, OptionalExtension, Transaction, params};

use crate::{library::database_write_error, timeline::TimelineClip};

const MEDIA: [(&str, &str); 2] = [
    (
        "clip_stems",
        "kind, file_path, source_from_ms, bucket_count,
        left_min, left_max, left_rms, right_min, right_max, right_rms, from_bake",
    ),
    (
        "clip_bakes",
        "file_path, source_from_ms, removed, bucket_count,
        left_min, left_max, left_rms, right_min, right_max, right_rms",
    ),
];

/// Le numéro SQL peut être réutilisé. Chaque insertion crée donc une nouvelle
/// incarnation, y compris si le morceau est identique et le geste très rapide.
pub(crate) fn init(db: &Connection) -> Result<(), String> {
    db.execute_batch(
        "CREATE TEMP TABLE live_history (
             clip_id INTEGER PRIMARY KEY, identity TEXT NOT NULL, revision TEXT
         );
         CREATE INDEX temp.live_history_revision ON live_history(revision);
         CREATE TEMP TABLE history_revisions (
             revision TEXT PRIMARY KEY, identity TEXT NOT NULL,
             clip_id INTEGER NOT NULL, track_id INTEGER NOT NULL, source TEXT NOT NULL
         );
         INSERT INTO live_history SELECT id, hex(randomblob(16)), NULL FROM timeline_clips;
         CREATE TEMP TRIGGER history_new_clip AFTER INSERT ON main.timeline_clips BEGIN
             INSERT INTO live_history VALUES (NEW.id, hex(randomblob(16)), NULL);
         END;
         CREATE TEMP TRIGGER history_delete_clip AFTER DELETE ON main.timeline_clips BEGIN
             DELETE FROM live_history WHERE clip_id=OLD.id;
         END;
         CREATE TEMP TRIGGER history_switch_track AFTER UPDATE OF library_track_id ON main.timeline_clips
         WHEN NEW.library_track_id != OLD.library_track_id BEGIN
             UPDATE live_history SET identity=hex(randomblob(16)), revision=NULL WHERE clip_id=NEW.id;
         END;"
    ).map_err(database_write_error)?;
    for (table, columns) in MEDIA {
        db.execute_batch(&format!(
            "CREATE TEMP TABLE history_{table} AS
                 SELECT '' AS revision, {columns} FROM main.{table} WHERE 0;
             CREATE INDEX temp.history_{table}_revision ON history_{table}(revision);"
        ))
        .map_err(database_write_error)?;
        for (event, row) in [("INSERT", "NEW"), ("UPDATE", "NEW"), ("DELETE", "OLD")] {
            db.execute_batch(&format!(
                "CREATE TEMP TRIGGER dirty_{table}_{event} AFTER {event} ON main.{table} BEGIN
                     UPDATE live_history SET revision=NULL WHERE clip_id={row}.clip_id;
                 END;"
            ))
            .map_err(database_write_error)?;
        }
    }
    // Un seul UPDATE atomique, même à l'intérieur d'une transaction d'édition.
    let copy = MEDIA
        .map(|(table, columns)| {
            format!(
                "INSERT INTO history_{table} SELECT NEW.revision, {columns}
         FROM {table} WHERE clip_id=NEW.clip_id;"
            )
        })
        .join("\n");
    db.execute_batch(&format!(
        "CREATE TEMP TRIGGER capture_revision AFTER UPDATE OF revision ON live_history
         WHEN NEW.revision IS NOT NULL AND NOT EXISTS
             (SELECT 1 FROM history_revisions WHERE revision=NEW.revision)
         BEGIN
             INSERT INTO history_revisions
             SELECT NEW.revision, NEW.identity, NEW.clip_id, c.library_track_id, t.file_path
             FROM timeline_clips c JOIN library_tracks t ON t.id=c.library_track_id
             WHERE c.id=NEW.clip_id;
             {copy}
         END;"
    ))
    .map_err(database_write_error)
}

/// Seuls les clips nouveaux ou dont les médias ont changé sont à capturer.
pub(crate) fn capture(db: &Connection) -> Result<(), String> {
    db.execute(
        "UPDATE live_history SET revision=hex(randomblob(16)) WHERE revision IS NULL",
        [],
    )
    .map_err(database_write_error)?;
    Ok(())
}

pub(crate) fn restore(tx: &Transaction<'_>, clip: &TimelineClip) -> Result<(), String> {
    let current: Option<bool> = tx
        .query_row(
            "SELECT h.revision IS r.revision FROM history_revisions r
         JOIN live_history h ON h.clip_id=r.clip_id
         JOIN library_tracks t ON t.id=r.track_id AND t.file_path=r.source
         WHERE r.revision=?1 AND r.clip_id=?2 AND r.track_id=?3 AND r.source=?4",
            params![
                clip.media_revision,
                clip.id,
                clip.library_track_id,
                clip.file_path
            ],
            |row| row.get(0),
        )
        .optional()
        .map_err(database_write_error)?;
    match current {
        Some(true) => return Ok(()),
        Some(false) => (),
        None => {
            return Err("This history entry no longer matches the clip or its source.".to_owned());
        }
    }
    for (table, columns) in MEDIA {
        tx.execute(&format!("DELETE FROM {table} WHERE clip_id=?1"), [clip.id])
            .map_err(database_write_error)?;
        tx.execute(
            &format!(
                "INSERT INTO {table} (clip_id, {columns})
             SELECT ?1, {columns} FROM history_{table} WHERE revision=?2"
            ),
            params![clip.id, clip.media_revision],
        )
        .map_err(database_write_error)?;
    }
    tx.execute(
        "UPDATE live_history SET identity=(SELECT identity FROM history_revisions WHERE revision=?2),
         revision=?2 WHERE clip_id=?1", params![clip.id, clip.media_revision]
    ).map_err(database_write_error)?;
    Ok(())
}

/// Une branche coupée ou la limite des 50 entrées ne libère que les données
/// temporaires : même hors historique, un projet sur disque peut lire le WAV.
pub(crate) fn release(db: &mut Connection, revisions: &[String]) -> Result<(), String> {
    let tx = db.transaction().map_err(database_write_error)?;
    {
        let mut forget = tx
            .prepare(
                "DELETE FROM history_revisions WHERE revision=?1
             AND NOT EXISTS (SELECT 1 FROM live_history WHERE revision=?1)",
            )
            .map_err(database_write_error)?;
        for revision in revisions {
            if forget.execute([revision]).map_err(database_write_error)? == 1 {
                for (table, _) in MEDIA {
                    tx.execute(
                        &format!("DELETE FROM history_{table} WHERE revision=?1"),
                        [revision],
                    )
                    .map_err(database_write_error)?;
                }
            }
        }
    }
    tx.commit().map_err(database_write_error)
}

/// Même une réimportation au même chemin avec le même ID est une nouvelle
/// entrée. Les anciennes révisions ne doivent plus pouvoir la ressusciter.
pub(crate) fn forget_track(tx: &Transaction<'_>, track_id: i64) -> Result<(), String> {
    for (table, _) in MEDIA {
        tx.execute(
            &format!(
                "DELETE FROM history_{table} WHERE revision IN
                      (SELECT revision FROM history_revisions WHERE track_id=?1)"
            ),
            [track_id],
        )
        .map_err(database_write_error)?;
    }
    tx.execute(
        "DELETE FROM history_revisions WHERE track_id=?1",
        [track_id],
    )
    .map_err(database_write_error)?;
    Ok(())
}

pub(crate) fn clear(db: &Connection) -> Result<(), String> {
    db.execute_batch(
        "DELETE FROM history_clip_stems; DELETE FROM history_clip_bakes;
         DELETE FROM history_revisions; UPDATE live_history SET revision=NULL;",
    )
    .map_err(database_write_error)
}
