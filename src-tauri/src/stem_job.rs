//! Une séparation peut finir plusieurs minutes après le clic. Un numéro
//! SQLite réutilisé n'est pas une preuve que le clip existe encore.
use std::path::{Path, PathBuf};

use rusqlite::Connection;
#[cfg(test)]
use rusqlite::params;

use crate::{
    audio::stems::{self, StemFiles},
    library::{self, database_write_error},
    timeline::{self, TimelineSnapshot},
};

const STALE: &str = "The clip, source or project changed during separation. Please try again.";

#[derive(PartialEq)]
struct Source {
    track: i64,
    path: PathBuf,
    window: Option<(f64, f64)>,
    baked_from_ms: Option<f64>,
    stamp: crate::jobs::SourceStamp,
}

impl Source {
    fn read(db: &Connection, clip_id: i64) -> Result<Self, String> {
        let snapshot = timeline::snapshot(db)?;
        let clip = snapshot
            .clips
            .iter()
            .find(|clip| clip.id == clip_id)
            .ok_or("This clip is no longer on the timeline.")?;
        // Le WAV cuit couvre déjà la fenêtre, effets compris. Le stem doit
        // conserver son décalage dans le morceau pour rester sur la grille.
        let (path, window, baked_from_ms) = if clip.is_baked {
            let (path, from_ms) = timeline::baked_audio_source(db, clip_id)
                .ok_or("The baked audio is missing. Restore it or undo the bake first.")?;
            (PathBuf::from(path), None, Some(from_ms))
        } else {
            let window = timeline::clip_source_window_ms(clip)
                .ok_or("This track needs its BPM analyzed first.")?;
            (PathBuf::from(&clip.file_path), Some(window), None)
        };
        let stamp = crate::jobs::SourceStamp::read(&path)?;
        Ok(Self {
            track: clip.library_track_id,
            path,
            window,
            baked_from_ms,
            stamp,
        })
    }
}

pub(crate) struct StemJob {
    clip_id: i64,
    ticket: crate::jobs::Ticket,
    output_dir: PathBuf,
    source: Source,
}

impl StemJob {
    pub fn start(db: &Connection, clip_id: i64, output_dir: PathBuf) -> Result<Self, String> {
        let source = Source::read(db, clip_id)?;
        let ticket = crate::jobs::Ticket::start(db, "stems", clip_id)?;
        Ok(Self {
            clip_id,
            ticket,
            output_dir,
            source,
        })
    }

    pub fn render(
        &self,
        runtime: &Path,
        model: &Path,
        report: impl FnMut(f64),
    ) -> Result<StemFiles, String> {
        let suffix = if self.source.baked_from_ms.is_some() {
            "-baked"
        } else {
            ""
        };
        stems::separate_track(
            &self.source.path,
            runtime,
            model,
            &self.output_dir,
            self.source.window,
            &format!("clip-{}{suffix}", self.clip_id),
            report,
        )
    }

    pub fn commit(
        self,
        db: &mut Connection,
        output_dir: &Path,
        files: StemFiles,
        stem: &str,
    ) -> Result<TimelineSnapshot, String> {
        let Self {
            clip_id,
            source,
            ticket,
            ..
        } = self;
        let tx = db.transaction().map_err(database_write_error)?;
        if !ticket.take(&tx)?
            || self.output_dir != output_dir
            || source != Source::read(&tx, clip_id)?
        {
            return Err(STALE.to_owned());
        }
        files.verify()?;
        let baked_from_ms = source.baked_from_ms;
        let from_bake = baked_from_ms.is_some();
        for (kind, path, peaks) in [
            ("vocals", &files.vocals.path, &files.vocals_waveform),
            (
                "instrumental",
                &files.instrumental.path,
                &files.instrumental_waveform,
            ),
        ] {
            let changed = tx
                .execute(
                    "INSERT INTO clip_stems
                 (clip_id, kind, file_path, source_from_ms, bucket_count,
                  left_min, left_max, left_rms, right_min, right_max, right_rms,
                  from_bake)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)
                 ON CONFLICT(clip_id, kind, from_bake) DO UPDATE SET
                     file_path = excluded.file_path,
                     source_from_ms = excluded.source_from_ms,
                     bucket_count = excluded.bucket_count,
                     left_min = excluded.left_min,
                     left_max = excluded.left_max,
                     left_rms = excluded.left_rms,
                     right_min = excluded.right_min,
                     right_max = excluded.right_max,
                     right_rms = excluded.right_rms",
                    rusqlite::params![
                        clip_id,
                        kind,
                        path.to_string_lossy(),
                        // Le stem d'un fichier cuit reprend le décalage de ce
                        // fichier : il couvre exactement la même étendue.
                        baked_from_ms.unwrap_or(files.source_from_ms).round() as i64,
                        peaks.left_min.len() as i64,
                        library::encode_waveform_values(&peaks.left_min),
                        library::encode_waveform_values(&peaks.left_max),
                        library::encode_waveform_values(&peaks.left_rms),
                        library::encode_waveform_values(&peaks.right_min),
                        library::encode_waveform_values(&peaks.right_max),
                        library::encode_waveform_values(&peaks.right_rms),
                        i64::from(from_bake),
                    ],
                )
                .map_err(|error| format!("Could not record the stem: {error}"))?;
            if changed != 1 {
                return Err("Could not save both stems.".to_owned());
            }
        }
        let snapshot = timeline::set_clip_stem(&tx, clip_id, stem)?;
        tx.commit().map_err(database_write_error)?;
        files.publish();
        Ok(snapshot)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{library::LibraryStore, media::MediaProject, project};
    use std::fs;

    struct Fixture {
        store: LibraryStore,
        root: PathBuf,
        project: MediaProject,
        dir: PathBuf,
        clip: i64,
    }

    impl Fixture {
        fn new() -> Self {
            let mut store = LibraryStore::open(Path::new(":memory:")).unwrap();
            let root = std::env::temp_dir().join(format!("mixcanvas-job-{}", uuid::Uuid::new_v4()));
            fs::create_dir(&root).unwrap();
            let project = MediaProject::draft().saved_as(&root.join("X.mixcanvas"));
            let dir = root.join(project.folder()).join("stems");
            let db = &mut store.connection;
            for (name, sample) in [("A.wav", 0.25), ("B.wav", 0.5)] {
                let path = root.join(name);
                stems::write_stereo_wav(&path, &[sample; 512], &[sample; 512]).unwrap();
                db.execute(
                    "INSERT INTO library_tracks
                        (file_path, path_key, file_name, duration_ms, sample_rate, channels,
                         bpm, first_beat_ms, beat_count, analysis_status)
                     VALUES (?1, ?1, ?2, 2000, 44100, 2, 120, 0, 4, 'analyzed')",
                    params![path.to_string_lossy(), name],
                )
                .unwrap();
            }
            let clip = timeline::add_clip(db, 1, Some(0.0), Some(0)).unwrap().clips[0].id;
            Self {
                store,
                root,
                project,
                dir,
                clip,
            }
        }

        fn start(&self) -> StemJob {
            StemJob::start(&self.store.connection, self.clip, self.dir.clone()).unwrap()
        }

        fn render(&self, value: f32) -> StemFiles {
            StemFiles::stage(
                &self.dir,
                &format!("clip-{}", self.clip),
                [&[value; 512]; 2],
                [&[-value; 512]; 2],
                0,
                512,
            )
            .unwrap()
        }

        fn publish(&mut self, value: f32, stem: &str) -> [PathBuf; 2] {
            let job = self.start();
            let files = self.render(value);
            let paths = [files.vocals.path.clone(), files.instrumental.path.clone()];
            let snapshot = job
                .commit(&mut self.store.connection, &self.dir, files, stem)
                .unwrap();
            assert_eq!(snapshot.clips[0].stem, stem);
            paths
        }

        fn replace_clip(&mut self, track: i64) {
            let db = &mut self.store.connection;
            timeline::remove_clip(db, self.clip).unwrap();
            let new = timeline::add_clip(db, track, Some(0.0), Some(0)).unwrap();
            assert_eq!(self.clip, new.clips[0].id);
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    fn bytes(paths: &[PathBuf; 2]) -> [Vec<u8>; 2] {
        paths.each_ref().map(|path| fs::read(path).unwrap())
    }

    #[test]
    fn saved_pair_survives_id_reuse_save_as_and_reopen() {
        let mut f = Fixture::new();
        let first = f.publish(0.25, "vocals");
        let original = bytes(&first);
        f.project
            .save(&mut f.store.connection, &f.root, &f.project)
            .unwrap();
        f.replace_clip(2);
        let second = f.publish(0.5, "instrumental");
        assert_ne!(bytes(&second), original);
        assert_eq!(bytes(&first), original);
        let db = &mut f.store.connection;
        let copy = f.project.saved_as(&f.root.join("Y.mixcanvas"));
        f.project.save(db, &f.root, &copy).unwrap();
        let copied = second.each_ref().map(|path| {
            f.root
                .join(copy.folder())
                .join("stems")
                .join(path.file_name().unwrap())
        });
        assert_eq!(bytes(&copied), bytes(&second));
        assert_eq!(
            Path::new(&timeline::render_plan(db).unwrap().clips[0].file_path),
            copied[1]
        );
        project::apply(
            db,
            &project::read_from(&f.root.join("X.mixcanvas")).unwrap(),
        )
        .unwrap();
        assert_eq!(bytes(&first), original);
        assert_eq!(
            Path::new(&timeline::render_plan(db).unwrap().clips[0].file_path),
            first[0]
        );
        let id = timeline::snapshot(db).unwrap().clips[0].id;
        timeline::set_clip_stem(db, id, "instrumental").unwrap();
        assert_eq!(
            Path::new(&timeline::render_plan(db).unwrap().clips[0].file_path),
            first[1]
        );
    }

    #[test]
    fn failed_second_upsert_preserves_both_old_rows_and_removes_new_files() {
        let mut f = Fixture::new();
        let first = f.publish(0.25, "vocals");
        let original = bytes(&first);
        let job = f.start();
        let files = f.render(0.75);
        let db = &mut f.store.connection;
        db.execute_batch(
            "CREATE TEMP TRIGGER fail_second BEFORE INSERT ON clip_stems
             WHEN NEW.kind = 'instrumental' BEGIN SELECT RAISE(ABORT, 'second stem'); END;",
        )
        .unwrap();
        let err = job.commit(db, &f.dir, files, "instrumental").err().unwrap();
        assert!(err.contains("second stem"), "{err}");
        assert_eq!(bytes(&first), original);
        assert_eq!(fs::read_dir(&f.dir).unwrap().count(), 2);
        assert_eq!(
            Path::new(&timeline::render_plan(db).unwrap().clips[0].file_path),
            first[0]
        );
        timeline::set_clip_stem(db, f.clip, "instrumental").unwrap();
        assert_eq!(
            Path::new(&timeline::render_plan(db).unwrap().clips[0].file_path),
            first[1]
        );
    }

    #[test]
    fn rejects_a_late_result_even_for_the_same_song_and_id() {
        let mut f = Fixture::new();
        let job = f.start();
        let files = f.render(0.25);
        f.replace_clip(1);
        assert!(
            job.commit(&mut f.store.connection, &f.dir, files, "vocals")
                .is_err()
        );
        assert!(!timeline::snapshot(&f.store.connection).unwrap().clips[0].has_stems);
        assert_eq!(fs::read_dir(&f.dir).unwrap().count(), 0);
    }

    #[test]
    fn rejects_a_changed_trim_project_or_source_and_an_older_request() {
        let mut f = Fixture::new();
        for case in ["trim", "project", "source", "newer"] {
            let job = f.start();
            let files = f.render(0.25);
            let mut dir = f.dir.clone();
            match case {
                "trim" => {
                    timeline::set_clip_trim(&mut f.store.connection, f.clip, 0.5, 0.0).unwrap();
                }
                "project" => dir = f.root.join("other"),
                "source" => fs::write(f.root.join("A.wav"), b"changed").unwrap(),
                "newer" => {
                    f.start();
                }
                _ => unreachable!(),
            }
            assert!(
                job.commit(&mut f.store.connection, &dir, files, "vocals")
                    .is_err(),
                "{case}"
            );
            assert_eq!(fs::read_dir(&f.dir).unwrap().count(), 0);
        }
    }

    #[test]
    fn an_incomplete_second_wav_cannot_be_published() {
        let mut f = Fixture::new();
        let job = f.start();
        let files = f.render(0.25);
        fs::write(&files.instrumental.path, b"short").unwrap();
        assert!(
            job.commit(&mut f.store.connection, &f.dir, files, "vocals")
                .is_err()
        );
        assert_eq!(fs::read_dir(&f.dir).unwrap().count(), 0);
    }

    #[test]
    fn a_bake_invalidates_the_old_request_and_keeps_both_origins_distinct() {
        let mut f = Fixture::new();
        let raw = f.publish(0.25, "vocals");
        let job = f.start();
        let files = f.render(0.4);
        f.store
            .connection
            .execute(
                "INSERT INTO clip_bakes (clip_id, file_path, source_from_ms, removed)
             VALUES (?1, ?2, 2500, '{}')",
                params![f.clip, f.root.join("B.wav").to_string_lossy()],
            )
            .unwrap();
        assert!(
            job.commit(&mut f.store.connection, &f.dir, files, "instrumental")
                .is_err()
        );
        let cooked = f.publish(0.5, "instrumental");
        let db = &f.store.connection;
        for (origin, offset, paths) in [(0, 0, raw), (1, 2500, cooked)] {
            for (kind, path) in ["vocals", "instrumental"].into_iter().zip(paths) {
                let count: i64 = db.query_row(
                    "SELECT count(*) FROM clip_stems WHERE from_bake=?1 AND source_from_ms=?2 AND kind=?3 AND file_path=?4",
                    params![origin, offset, kind, path.to_string_lossy()], |row| row.get(0)
                ).unwrap();
                assert_eq!(count, 1);
            }
        }
    }
}
