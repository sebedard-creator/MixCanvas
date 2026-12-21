//! PACK : instantané autonome. Les copies et la vérification ne prennent
//! ni le verrou SQLite ni celui de la lecture.
use std::{
    collections::{BTreeMap, HashMap},
    fs::{self, File},
    io::{self, BufReader, Read, Write},
    path::{Path, PathBuf},
};

use sha2::{Digest, Sha256};

use super::{PACKED_VERSION, PROJECT_FORMAT, ProjectFile};
use crate::{
    audio::{is_supported_audio_path, open_audio_decoder},
    jobs::SourceStamp,
    media::{PendingFile, plain_directory, plain_file},
};

/// Un SAVE sur une copie de transfert la rendrait dépendante de cette machine.
pub(crate) fn check_save_target(path: &Path) -> Result<(), String> {
    #[derive(serde::Deserialize)]
    struct Header {
        format: String,
        version: u32,
    }
    match File::open(path) {
        Ok(file) => {
            if let Ok(header) = serde_json::from_reader::<_, Header>(BufReader::new(file))
                && header.format == PROJECT_FORMAT
                && header.version >= PACKED_VERSION
            {
                return Err("Keep this packed project intact. SAVE under another name or PACK into a new empty folder.".into());
            }
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err(format!("Cannot check {}: {e}", path.display())),
    }
    Ok(())
}

// Une seule énumération à l'aller et au retour, y compris les stems du BAKE
// et ceux de la source qui ne sont pas actuellement en écoute.
fn paths(project: &mut ProjectFile) -> impl Iterator<Item = &mut String> {
    let originals = project.tracks.iter_mut().map(|t| &mut t.file_path);
    let renders = project.clips.iter_mut().flat_map(|clip| {
        clip.stems
            .iter_mut()
            .map(|s| &mut s.file_path)
            .chain(clip.bake.iter_mut().map(|b| &mut b.file_path))
    });
    originals.chain(renders)
}

/// Calcul sur les octets copiés, sans décoder ou réencoder le signal.
fn stream(path: &Path, mut output: impl Write) -> Result<String, String> {
    let stamp = SourceStamp::read(path)?;
    let mut hash = Sha256::new();
    let mut buffer = vec![0; 256 * 1024];
    let mut transfer = || -> io::Result<()> {
        let mut input = File::open(path)?;
        loop {
            let n = input.read(&mut buffer)?;
            if n == 0 {
                return Ok(());
            }
            hash.update(&buffer[..n]);
            output.write_all(&buffer[..n])?;
        }
    };
    transfer().map_err(|e| format!("Cannot transfer {}: {e}", path.display()))?;
    if !stamp.matches(path) {
        return Err(format!("Audio changed during transfer: {}", path.display()));
    }
    Ok(format!("{:x}", hash.finalize()))
}

pub(crate) fn pack(
    mut project: ProjectFile,
    folder: &Path,
    mut progress: impl FnMut(usize, usize),
) -> Result<PathBuf, String> {
    if !folder.is_absolute()
        || !plain_directory(folder)
        || folder.to_str().is_none()
        || fs::read_dir(folder)
            .map_err(|e| e.to_string())?
            .next()
            .is_some()
    {
        return Err("Choose an empty folder for the packed project.".into());
    }

    // Noms courts générés ici, jamais tirés du nom du morceau ou du JSON.
    // L'affichage conserve le vrai nom dans ProjectTrack.file_name.
    let mut sources = Vec::new();
    let mut names = HashMap::new();
    for reference in paths(&mut project) {
        let source = PathBuf::from(&*reference);
        if !source.is_absolute() || !is_supported_audio_path(&source) {
            return Err(format!("Invalid audio path: {reference}"));
        }
        let name = names.entry(source.clone()).or_insert_with(|| {
            let extension = source.extension().unwrap().to_ascii_lowercase();
            let name = format!("{:06}.{}", sources.len() + 1, extension.to_string_lossy());
            sources.push((source, name.clone()));
            name
        });
        *reference = format!("Audio/{name}");
    }
    project.version = PACKED_VERSION;
    project.media_id = None;
    let audio = folder.join("Audio");
    fs::create_dir(&audio).map_err(|e| format!("Cannot create {}: {e}", audio.display()))?;
    let result = publish(project, folder, &audio, sources, &mut progress);
    if result.is_err() {
        // Les gardes ont retiré leurs propres fichiers, jamais ceux d'un tiers.
        let _ = fs::remove_dir(audio);
    }
    result
}

fn publish(
    mut project: ProjectFile,
    folder: &Path,
    audio: &Path,
    sources: Vec<(PathBuf, String)>,
    progress: &mut impl FnMut(usize, usize),
) -> Result<PathBuf, String> {
    let mut files = Vec::new();
    let mut hashes = BTreeMap::new();
    for (index, (source, name)) in sources.iter().enumerate() {
        progress(index + 1, sources.len());
        open_audio_decoder(source).map_err(|e| format!("{}: {e}", source.display()))?;
        let bytes = fs::metadata(source).map_err(|e| e.to_string())?.len();
        if !plain_directory(audio) {
            return Err("The destination Audio folder changed.".into());
        }
        let copy = PendingFile::create(audio.join(name), bytes)?;
        let digest = stream(source, copy.file())?;
        copy.file().sync_all().map_err(|e| e.to_string())?;
        copy.verify()?;
        if digest != stream(&copy.path, io::sink())? {
            return Err(format!(
                "Audio copy failed verification: {}",
                copy.path.display()
            ));
        }
        hashes.insert(format!("Audio/{name}"), digest);
        files.push(copy);
    }
    project.media_sha256 = Some(hashes);
    let json = serde_json::to_vec_pretty(&project).map_err(|e| e.to_string())?;
    let target = folder.join("Project.mixcanvas");
    let manifest = PendingFile::create(target.clone(), json.len() as u64)?;
    manifest
        .file()
        .write_all(&json)
        .and_then(|_| manifest.file().sync_all())
        .map_err(|e| format!("Cannot write {}: {e}", target.display()))?;
    for file in &files {
        file.verify()?;
    }
    manifest.verify()?;
    for file in files {
        file.publish();
    }
    manifest.publish();
    Ok(target)
}

/// Le format n'accepte que les noms générés par PACK. Aucun chemin absolu,
/// sous-dossier, flux NTFS, alias de casse ou remontée vers un autre dossier.
fn audio_name(key: &str) -> Option<&str> {
    let name = key.strip_prefix("Audio/")?;
    let (number, extension) = name.split_once('.')?;
    if number.len() < 6
        || !number.bytes().all(|b| b.is_ascii_digit())
        || !matches!(extension, "wav" | "mp3" | "flac")
    {
        return None;
    }
    Some(name)
}

pub(super) fn resolve(
    mut project: ProjectFile,
    path: &Path,
    selected: Option<&Path>,
) -> Result<ProjectFile, String> {
    let hashes = project
        .media_sha256
        .take()
        .ok_or("Missing packed audio manifest.")?;
    let mut resolved = HashMap::new();
    for reference in paths(&mut project) {
        if audio_name(reference).is_none() || !hashes.contains_key(reference) {
            return Err("Invalid packed audio reference.".into());
        }
        resolved.insert(reference.clone(), String::new());
    }
    if resolved.len() != hashes.len() {
        return Err("Unreferenced files in packed audio manifest.".into());
    }

    let default = path.with_file_name("Audio");
    let root = selected.unwrap_or(&default);
    let relink = |reason: String| {
        if selected.is_none() {
            format!("RELINK_AUDIO:{reason}")
        } else {
            reason
        }
    };
    if !root.is_absolute() || !plain_directory(root) {
        return Err(relink(format!(
            "Missing or invalid Audio folder: {}",
            root.display()
        )));
    }
    for (key, expected) in hashes {
        let name = audio_name(&key).ok_or("Invalid packed audio path.")?;
        let source = root.join(name);
        if !plain_file(&source) || stream(&source, io::sink()).map_err(relink)? != expected {
            return Err(relink(format!(
                "Missing or mismatched audio: {}",
                source.display()
            )));
        }
        resolved.insert(
            key,
            source
                .to_str()
                .ok_or("Invalid audio folder name.")?
                .to_owned(),
        );
    }
    for reference in paths(&mut project) {
        *reference = resolved[reference].clone();
    }
    Ok(project)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{audio::stems::write_stereo_wav, library::LibraryStore, project, timeline};
    use rusqlite::params;

    struct Session {
        dir: PathBuf,
        store: LibraryStore,
    }

    impl Drop for Session {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.dir);
        }
    }

    impl Session {
        fn new() -> Self {
            let dir = std::env::temp_dir().join(format!("mixcanvas-pack-{}", uuid::Uuid::new_v4()));
            fs::create_dir(&dir).unwrap();
            fs::create_dir(dir.join("copie")).unwrap();
            let mut store = LibraryStore::open(Path::new(":memory:")).unwrap();
            let original = dir.join("originaux");
            let wav = |name: &str, value| {
                let path = original.join(name);
                fs::create_dir_all(path.parent().unwrap()).unwrap();
                write_stereo_wav(&path, &[value; 2048], &[value; 2048]).unwrap();
                path.to_str().unwrap().to_owned()
            };
            let a = wav("A/Été.wav", 0.1);
            let b = wav("B/Été.wav", 0.2);
            store.import_paths(vec![a, b]).unwrap();
            let db = &mut store.connection;
            assert_eq!(
                db.execute(
                    "UPDATE library_tracks SET duration_ms=8000, bpm=120,
                first_beat_ms=0, beat_count=16, analysis_status='analyzed'",
                    []
                )
                .unwrap(),
                2
            );
            let id = timeline::add_clip(db, 1, Some(4.0), Some(0)).unwrap().clips[0].id;
            let spec = timeline::prepare_bake(db, id).unwrap();
            timeline::commit_bake(db, &spec, &wav("BAKE.wav", 0.3), None).unwrap();
            for (baked, path) in [
                (false, wav("VOX.wav", 0.4)),
                (true, wav("BAKE-VOX.wav", 0.5)),
            ] {
                db.execute(
                    "INSERT INTO clip_stems(clip_id,kind,file_path,source_from_ms,from_bake)
                    VALUES (?1,'vocals',?2,0,?3)",
                    params![id, path, baked],
                )
                .unwrap();
            }
            db.execute("UPDATE timeline_clips SET stem='vocals'", [])
                .unwrap();
            Self { dir, store }
        }

        fn snapshot(&self) -> ProjectFile {
            project::collect(&self.store.connection).unwrap()
        }

        fn pack(&self) -> PathBuf {
            pack(self.snapshot(), &self.dir.join("copie"), |_, _| {}).unwrap()
        }
    }

    #[test]
    fn moved_session_preserves_names_audio_routing_and_unbake_without_originals() {
        let s = Session::new();
        let mut original = s.snapshot();
        let expected: Vec<_> = paths(&mut original).map(|p| fs::read(p).unwrap()).collect();
        let file = s.pack();
        assert_eq!(
            s.snapshot().tracks[0].file_path,
            original.tracks[0].file_path
        );
        assert!(!fs::read_to_string(&file).unwrap().contains("originaux"));
        fs::rename(s.dir.join("originaux"), s.dir.join("hors ligne")).unwrap();
        let moved = s.dir.join("Autre PC é");
        fs::rename(file.parent().unwrap(), &moved).unwrap();
        let file = moved.join("Project.mixcanvas");
        let mut opened = project::read_from(&file).unwrap();
        let actual: Vec<_> = paths(&mut opened)
            .map(|p| {
                assert!(Path::new(p).starts_with(moved.join("Audio")));
                fs::read(p).unwrap()
            })
            .collect();
        assert_eq!(actual, expected);
        assert_ne!(actual[0], actual[1]);
        assert_eq!(opened.tracks[0].file_name, "Été.wav");
        assert_eq!(opened.tracks[1].file_name, "Été.wav");
        let mut fresh = LibraryStore::open(Path::new(":memory:")).unwrap();
        let db = &mut fresh.connection;
        let clip = &opened.clips[0];
        let id = project::apply(db, &opened).unwrap().clips[0].id;
        let vox = |baked| {
            &clip
                .stems
                .iter()
                .find(|s| s.from_bake == baked)
                .unwrap()
                .file_path
        };
        assert_eq!(
            &timeline::render_plan(db).unwrap().clips[0].file_path,
            vox(true)
        );
        assert_eq!(
            timeline::clip_audio_source(db, id, "full", "").0,
            clip.bake.as_ref().unwrap().file_path
        );
        timeline::unbake_clip(db, id).unwrap();
        assert_eq!(
            &timeline::clip_audio_source(db, id, "vocals", "").0,
            vox(false)
        );
    }

    #[test]
    fn reused_folder_cannot_restore_another_tracks_metadata_or_analysis() {
        let s = Session::new();
        let file = s.pack();
        let mut fresh = LibraryStore::open(Path::new(":memory:")).unwrap();
        let db = &mut fresh.connection;
        let project = project::read_from(&file).unwrap();
        project::apply(db, &project).unwrap();
        db.execute(
            "UPDATE library_tracks SET file_name='wrong.wav',artist='wrong',bpm=99",
            [],
        )
        .unwrap();
        db.execute("INSERT INTO track_beats(track_id,beat_index,position_ms) SELECT id,0,200 FROM library_tracks", []).unwrap();
        project::apply(db, &project).unwrap();
        let restored = project::collect(db).unwrap();
        assert_eq!(restored.tracks[0].file_name, "Été.wav");
        assert_eq!(restored.tracks[0].artist, project.tracks[0].artist);
        assert_eq!(
            db.query_row("SELECT COUNT(*) FROM track_beats", [], |row| row
                .get::<_, i64>(0))
                .unwrap(),
            0
        );
    }

    #[test]
    fn mp3_flac_and_shared_stems_copy_once_and_reopen_bit_for_bit() {
        let mut s = Session::new();
        let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/audio");
        let music = ["tagged-stereo.mp3", "tagged-stereo.flac"].map(|name| fixtures.join(name));
        s.store
            .import_paths(
                music
                    .iter()
                    .map(|p| p.to_str().unwrap().to_owned())
                    .collect(),
            )
            .unwrap();
        let mut session = s.snapshot();
        let mut duplicate = s.snapshot().clips.remove(0);
        duplicate.lane = 1;
        session.clips.push(duplicate);
        let mut progress = Vec::new();
        let file = pack(session, &s.dir.join("copie"), |n, total| {
            progress.push((n, total))
        })
        .unwrap();
        let packed = project::read_from(&file).unwrap();
        assert_eq!(progress.len(), 7);
        assert_eq!(progress.last(), Some(&(7, 7)));
        for source in music {
            let copy = packed
                .tracks
                .iter()
                .find(|t| t.file_name == source.file_name().unwrap().to_string_lossy())
                .unwrap();
            assert_eq!(
                fs::read(source).unwrap(),
                fs::read(&copy.file_path).unwrap()
            );
        }
        assert_eq!(
            packed.clips[0].stems[0].file_path,
            packed.clips[1].stems[0].file_path
        );
    }

    #[test]
    fn separate_folder_must_match_every_byte_including_unused_library_tracks() {
        let s = Session::new();
        let file = s.pack();
        let audio = s.dir.join("Sons");
        fs::rename(file.with_file_name("Audio"), &audio).unwrap();
        assert!(
            project::read_from(&file)
                .unwrap_err()
                .starts_with("RELINK_AUDIO:")
        );
        let relink = || project::read_with_audio_folder(&file, Some(&audio));
        let opened = relink().unwrap();
        let other = &opened.tracks[1].file_path;
        fs::copy(&opened.tracks[0].file_path, other).unwrap();
        assert!(relink().unwrap_err().contains("mismatched"));
        assert!(project::read_from(&file).is_err());
    }

    #[test]
    fn refused_pack_does_not_replace_files_or_leave_partial_audio() {
        let s = Session::new();
        let folder = s.dir.join("copie");
        let keep = folder.join("Project.mixcanvas");
        fs::write(&keep, b"previous").unwrap();
        assert!(pack(s.snapshot(), &folder, |_, _| {}).is_err());
        assert_eq!(fs::read(&keep).unwrap(), b"previous");
        fs::remove_file(keep).unwrap();
        fs::rename(s.dir.join("originaux/BAKE.wav"), s.dir.join("away.wav")).unwrap();
        assert!(pack(s.snapshot(), &folder, |_, _| {}).is_err());
        assert_eq!(fs::read_dir(folder).unwrap().count(), 0);
    }

    #[test]
    fn only_generated_audio_names_and_manifest_entries_are_allowed() {
        let s = Session::new();
        let file = s.pack();
        let json = fs::read_to_string(&file).unwrap();
        for bad in [
            "../A.wav",
            "Audio/../000001.wav",
            "Audio/000001.wav:stream",
            r"C:/000001.wav",
            "audio/000001.wav",
            "Audio/000001.exe",
            "Audio/000001.wav/extra",
        ] {
            fs::write(&file, json.replace("Audio/000001.wav", bad)).unwrap();
            assert!(
                project::read_from(&file)
                    .unwrap_err()
                    .contains("Invalid packed")
            );
        }
        fs::write(
            &file,
            json.replacen("Audio/000001.wav", "Audio/999999.wav", 1),
        )
        .unwrap();
        assert!(project::read_from(&file).is_err());
    }

    #[test]
    fn ordinary_save_as_preserves_the_package_and_legacy_projects_cannot_relink_blindly() {
        let s = Session::new();
        let file = s.pack();
        let saved = fs::read(&file).unwrap();
        let opened = project::read_from(&file).unwrap();
        let mut fresh = LibraryStore::open(Path::new(":memory:")).unwrap();
        let db = &mut fresh.connection;
        project::apply(db, &opened).unwrap();
        let draft = opened.media_location(&file);
        let root = s.dir.join("work");
        assert!(draft.save(db, &root, &draft.saved_as(&file)).is_err());
        let other = s.dir.join("edit.mixcanvas");
        draft.save(db, &root, &draft.saved_as(&other)).unwrap();
        let edited = project::read_from(&other).unwrap();
        assert_eq!(edited.version, 2);
        assert!(Path::new(&edited.clips[0].bake.as_ref().unwrap().file_path).starts_with(root));
        assert!(
            project::read_with_audio_folder(&other, Some(&file.with_file_name("Audio"))).is_err()
        );
        assert_eq!(fs::read(&file).unwrap(), saved);
        project::read_from(&file).unwrap();
    }
}
