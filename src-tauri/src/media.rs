//! Où vivent les fichiers que le programme fabrique.
//!
//! Les projets et les brouillons ont des espaces distincts, indépendants
//! du nom choisi. Les anciens chemins, notamment Scratch, restent lisibles.

use std::{
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
};

use rusqlite::{Connection, params};

/// Le dossier qui contient un sous-dossier par projet.
pub const MEDIA_ROOT_NAME: &str = "MixCanvas Files";
/// Ancien dossier de travail, toujours utilisé pour le cache du bounce.
pub const SCRATCH_PROJECT: &str = "Scratch";

/// Un brouillon ne porte jamais un nom issu du fichier de projet. Son UUID
/// n'est valable que pour cette exécution : on ne balaie ni les anciennes
/// sessions (la base rouvre leurs clips), ni les projets que l'on a quittés.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct MediaProject {
    id: uuid::Uuid,
    path: Option<PathBuf>,
}

impl MediaProject {
    pub fn draft() -> Self {
        Self {
            id: uuid::Uuid::new_v4(),
            path: None,
        }
    }

    pub fn opened(path: &Path, id: Option<uuid::Uuid>) -> Self {
        Self {
            id: id.unwrap_or_else(uuid::Uuid::new_v4),
            path: Some(path.to_owned()),
        }
    }

    pub fn saved_as(&self, path: &Path) -> Self {
        // Deux projets de même titre ne partagent pas leur dossier. Une
        // sauvegarde répétée du même fichier conserve, elle, son identité.
        if self.path.as_deref().is_some_and(|current| {
            crate::library::normalize_path_key(current) == crate::library::normalize_path_key(path)
        }) {
            self.clone()
        } else {
            Self::opened(path, None)
        }
    }

    pub fn folder(&self) -> String {
        if self.path.is_none() {
            format!(".draft-{}", self.id)
        } else {
            format!("Project-{}", self.id)
        }
    }

    pub fn save(&self, db: &mut Connection, root: &Path, target: &Self) -> Result<(), String> {
        let path = target.path.as_deref().ok_or("Choose a project file.")?;
        if !path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("mixcanvas"))
        {
            return Err("Choose a .mixcanvas project file.".to_owned());
        }
        crate::project::portable::check_save_target(path)?;
        relocate_project_media(db, root, &self.folder(), &target.folder(), |tx| {
            if self != target {
                crate::jobs::cancel_all(tx)?;
            }
            crate::project::pin_new_grids(tx)?;
            crate::project::write_to(tx, path, Some(target.id))
        })
        .map(|_| ())
        .map_err(|error| format!("{}: {error}", path.display()))
    }
}

/// Photographie légère des chemins à protéger, y compris les médias d'Undo.
/// Les comparaisons sur disque se feront hors du verrou de la bibliothèque.
pub(crate) struct BounceMedia {
    pub root: PathBuf,
    pub protected: Vec<PathBuf>,
}

impl BounceMedia {
    pub fn collect(connection: &Connection, root: PathBuf) -> Result<Self, String> {
        Ok(Self {
            root,
            protected: protected_paths(connection)?,
        })
    }
}

/// L'export et le nettoyage préservent les mêmes sources, même si aucun clip
/// actif ne les désigne.
fn protected_paths(connection: &Connection) -> Result<Vec<PathBuf>, String> {
    let mut statement = connection
        .prepare(
            "SELECT file_path FROM library_tracks
                 UNION SELECT file_path FROM clip_stems
                 UNION SELECT file_path FROM clip_bakes
                 UNION SELECT file_path FROM history_clip_stems
                 UNION SELECT file_path FROM history_clip_bakes
                 UNION SELECT file_path FROM removed_clip_stems
                 UNION SELECT file_path FROM removed_clip_bakes",
        )
        .map_err(crate::library::database_read_error)?;
    statement
        .query_map([], |row| row.get::<_, String>(0).map(PathBuf::from))
        .map_err(crate::library::database_read_error)?
        .collect::<Result<_, _>>()
        .map_err(crate::library::database_read_error)
}

/// Ce que l'enregistrement doit faire des médias du projet précédent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Relocation {
    /// Le dossier de départ n'appartient à aucun projet enregistré : personne
    /// d'autre ne pointe vers ses fichiers, ils suivent.
    Move,
    /// Le dossier de départ appartient à un projet qui existe sur le disque.
    /// Ses fichiers doivent rester là où son fichier de projet les attend, donc
    /// on duplique. « Enregistrer sous » sert justement à garder une variante :
    /// déplacer casserait l'original, et c'est le geste qu'on fait pour ne
    /// surtout pas le casser.
    Copy,
    /// Même dossier des deux côtés : il n'y a rien à faire.
    None,
}

/// Ce qu'un enregistrement fera, avant de le faire.
pub fn relocation_for(from: &str, to: &str) -> Relocation {
    if from == to {
        Relocation::None
    } else if from.starts_with(".draft-") {
        Relocation::Move
    } else {
        Relocation::Copy
    }
}

/// La racine des médias, et un mot pour dire d'où elle vient.
///
/// À côté de l'exécutable d'abord : c'est ce qui rend le portable vraiment
/// portable, puisqu'on emporte alors le programme et ses médias ensemble. Mais
/// un exécutable posé dans `Program Files`, sur un partage réseau ou sur une
/// clé protégée n'a pas le droit d'écrire à côté de lui, et l'application ne
/// doit pas mourir d'une installation qu'on n'avait pas prévue : on retombe
/// alors sur le dossier de données, qui est toujours à nous.
///
/// Le test est une **écriture réelle**, pas une lecture de permissions : sous
/// Windows, un dossier peut se déclarer accessible et refuser le fichier.
pub fn media_root(beside_executable: Option<&Path>, app_data: &Path) -> PathBuf {
    if let Some(folder) = beside_executable {
        let candidate = folder.join(MEDIA_ROOT_NAME);
        if is_writable(&candidate) {
            return candidate;
        }
    }
    app_data.join(MEDIA_ROOT_NAME)
}

fn is_writable(folder: &Path) -> bool {
    if fs::create_dir_all(folder).is_err() {
        return false;
    }
    let probe = folder.join(".write-probe");
    let written = fs::write(&probe, b"").is_ok();
    let _ = fs::remove_file(&probe);
    written
}

/// Le dossier d'un projet, prêt à recevoir ses médias.
pub fn project_media_folder(root: &Path, project: &str, kind: &str) -> Result<PathBuf, String> {
    let folder = root.join(project).join(kind);
    fs::create_dir_all(&folder)
        .map_err(|error| format!("Could not prepare the media folder: {error}"))?;
    Ok(folder)
}

pub(crate) type PendingWav = PendingFile;

/// Chaque nouveau fichier reste privé jusqu'à sa publication. Ne jamais effacer
/// un fichier préexistant (collision) ni son éventuel remplaçant.
pub(crate) struct PendingFile {
    pub path: PathBuf,
    identity: same_file::Handle,
    length: u64,
    published: bool,
}

impl PendingFile {
    pub(crate) fn create(path: PathBuf, length: u64) -> Result<Self, String> {
        let file = fs::File::create_new(&path)
            .map_err(|error| format!("Could not create {}: {error}", path.display()))?;
        let identity = same_file::Handle::from_file(file).map_err(|error| {
            let _ = std::fs::remove_file(&path);
            format!("Could not identify {}: {error}", path.display())
        })?;
        Ok(Self {
            path,
            identity,
            length,
            published: false,
        })
    }

    pub(crate) fn file(&self) -> &fs::File {
        self.identity.as_file()
    }

    pub(crate) fn publish(mut self) {
        self.published = true;
    }

    fn owns_path(&self) -> bool {
        same_file::Handle::from_path(&self.path).is_ok_and(|file| file == self.identity)
    }

    pub(crate) fn verify(&self) -> Result<(), String> {
        if !self.owns_path()
            || !self
                .identity
                .as_file()
                .metadata()
                .is_ok_and(|m| m.len() == self.length)
        {
            return Err(format!(
                "Missing or incomplete audio file: {}",
                self.path.display()
            ));
        }
        Ok(())
    }
}

impl Drop for PendingFile {
    fn drop(&mut self) {
        if !self.published && self.owns_path() {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

#[derive(PartialEq)]
struct MediaRow {
    table: &'static str,
    id: i64,
    path: String,
}

/// Un même rendu peut servir à deux clips et à plusieurs révisions d'Undo.
fn media_rows(db: &Connection) -> Result<Vec<MediaRow>, String> {
    use crate::library::database_read_error;
    let mut rows = Vec::new();
    for table in [
        "clip_stems",
        "clip_bakes",
        "history_clip_stems",
        "history_clip_bakes",
    ] {
        let mut statement = db
            .prepare(&format!(
                "SELECT rowid, file_path FROM {table} ORDER BY rowid"
            ))
            .map_err(database_read_error)?;
        let found = statement
            .query_map([], |row| {
                Ok(MediaRow {
                    table,
                    id: row.get(0)?,
                    path: row.get(1)?,
                })
            })
            .map_err(database_read_error)?;
        for row in found {
            rows.push(row.map_err(database_read_error)?);
        }
    }
    Ok(rows)
}

fn open_render(path: &Path) -> Result<(fs::File, u64), String> {
    let error = |e: std::io::Error| format!("Cannot read {}: {e}", path.display());
    let file = fs::File::open(path).map_err(error)?;
    let meta = file.metadata().map_err(error)?;
    if !meta.is_file() || meta.len() == 0 {
        return Err(format!("Missing or empty audio file: {}", path.display()));
    }
    Ok((file, meta.len()))
}

fn prepare_directory(path: &Path) -> Result<(), String> {
    if let Err(error) = fs::create_dir(path)
        && error.kind() != std::io::ErrorKind::AlreadyExists
    {
        return Err(format!("Cannot create {}: {error}", path.display()));
    }
    if !plain_directory(path) {
        return Err(format!("Not a local media directory: {}", path.display()));
    }
    Ok(())
}

struct Transfer {
    copy: PendingWav,
    draft_source: Option<same_file::Handle>,
}

fn prepare_transfer(
    source: &Path,
    kind: &str,
    root: &Path,
    from: &str,
    to: &str,
) -> Result<Transfer, String> {
    let (mut input, length) = open_render(source)?;
    // Même les anciens rendus (Scratch, brouillon d'une autre exécution) ont
    // leur copie. Ne jamais réutiliser les répertoires tirés du JSON.
    let name = source.file_name().ok_or("Invalid audio filename.")?;
    let folder = root.join(to);
    prepare_directory(&folder)?;
    let folder = folder.join(kind);
    prepare_directory(&folder)?;
    let copy = PendingWav::create(folder.join(name), length)?;
    let copied = std::io::copy(&mut input, &mut copy.file())
        .and_then(|bytes| {
            copy.file().sync_all()?;
            Ok(bytes)
        })
        .map_err(|error| format!("Cannot copy {}: {error}", source.display()))?;
    if copied != length || !input.metadata().is_ok_and(|m| m.len() == length) {
        return Err(format!("Incomplete copy of {}", source.display()));
    }
    let draft_source = if relocation_for(from, to) == Relocation::Move
        && source.parent() == Some(root.join(from).join(kind).as_path())
        && source
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("wav"))
    {
        same_file::Handle::from_file(input).ok()
    } else {
        None
    };
    Ok(Transfer { copy, draft_source })
}

/// Tant que le renommage du projet n'a pas réussi, la transaction et les
/// PendingWav annulent ensemble toute tentative incomplète.
fn relocate_project_media(
    connection: &mut Connection,
    root: &Path,
    from: &str,
    to: &str,
    publish: impl FnOnce(&Connection) -> Result<(), String>,
) -> Result<usize, String> {
    use crate::library::database_write_error;
    let mode = relocation_for(from, to);
    let tx = connection.transaction().map_err(database_write_error)?;
    let mut rows = media_rows(&tx)?;
    if mode == Relocation::None {
        for source in rows.iter().map(|row| &row.path).collect::<HashSet<_>>() {
            open_render(Path::new(source))?;
        }
        publish(&tx)?;
        commit_saved_project(tx)?;
        return Ok(0);
    }

    if !rows.is_empty() {
        fs::create_dir_all(root).map_err(|e| format!("Cannot create {}: {e}", root.display()))?;
    }
    let mut transfers = HashMap::new();
    for row in &rows {
        let source = PathBuf::from(&row.path);
        if let std::collections::hash_map::Entry::Vacant(entry) = transfers.entry(source) {
            let kind = if row.table.ends_with("_stems") {
                "stems"
            } else {
                "bakes"
            };
            let transfer = prepare_transfer(entry.key(), kind, root, from, to)?;
            entry.insert(transfer);
        }
    }
    for row in &mut rows {
        let target = &transfers[Path::new(&row.path)].copy.path;
        let path = target.to_str().ok_or("Invalid media path.")?;
        let changed = tx
            .execute(
                &format!(
                    "UPDATE {} SET file_path = ?1 WHERE rowid = ?2 AND file_path = ?3",
                    row.table
                ),
                params![path, row.id, row.path],
            )
            .map_err(database_write_error)?;
        if changed != 1 {
            return Err(format!("Cannot update the reference to {}", row.path));
        }
        row.path = path.to_owned();
    }
    if media_rows(&tx)? != rows {
        return Err("The project media changed while saving. Please try again.".into());
    }
    for transfer in transfers.values() {
        transfer.copy.verify()?;
    }
    publish(&tx)?;

    // Le fichier sur disque a désormais besoin des copies, même si le
    // dernier COMMIT échoue. Dans ce cas les originaux restent en place.
    let count = transfers.len();
    let mut originals = Vec::new();
    for (source, transfer) in transfers {
        transfer.copy.publish();
        if let Some(identity) = transfer.draft_source {
            originals.push((source, identity));
        }
    }
    commit_saved_project(tx)?;
    if !originals.is_empty() {
        clean_saved_draft(connection, &root.join(from), originals);
    }
    Ok(count)
}

fn commit_saved_project(tx: rusqlite::Transaction<'_>) -> Result<(), String> {
    tx.commit().map_err(|error| format!(
        "The project was saved, but the session could not switch to it. Reopen the saved file before continuing. ({error})"
    ))
}

fn clean_saved_draft(db: &Connection, draft: &Path, originals: Vec<(PathBuf, same_file::Handle)>) {
    let Ok(protected) = protected_paths(db) else {
        return;
    };
    if !plain_directory(draft) {
        return;
    }
    let referenced: HashSet<_> = protected.iter().map(|p| comparable(p)).collect();
    for (source, identity) in originals {
        if !referenced.contains(&comparable(&source))
            && source.parent().is_some_and(plain_directory)
            && fs::symlink_metadata(&source).is_ok_and(|m| m.is_file())
            && same_file::Handle::from_path(&source).is_ok_and(|file| file == identity)
        {
            let _ = fs::remove_file(source);
        }
    }
    for kind in ["stems", "bakes"] {
        let folder = draft.join(kind);
        if plain_directory(&folder) {
            let _ = fs::remove_dir(folder);
        }
    }
    let _ = fs::remove_dir(draft);
}

/// Aucun dossier déduit d'un titre ne peut être nettoyé en toute sécurité.
/// Ne visiter que le brouillon privé de cette exécution, jamais Scratch, un
/// ancien brouillon, un projet enregistré, ni le cache PCM d'un bounce.
pub fn sweep_orphans(
    connection: &Connection,
    root: &Path,
    project: &MediaProject,
) -> Result<Vec<PathBuf>, String> {
    if project.path.is_some() {
        return Ok(Vec::new());
    }
    let draft = root.join(project.folder());
    if !plain_directory(&draft) {
        return Ok(Vec::new());
    }
    let referenced: HashSet<_> = protected_paths(connection)?
        .into_iter()
        .map(|path| comparable(&path))
        .collect();
    let mut removed = Vec::new();
    for kind in ["stems", "bakes"] {
        let folder = draft.join(kind);
        if !plain_directory(&folder) {
            continue;
        }
        let Ok(entries) = fs::read_dir(&folder) else {
            continue;
        };
        for entry in entries.flatten() {
            let file = entry.path();
            if entry.file_type().is_ok_and(|t| t.is_file())
                && file
                    .file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| name.starts_with("clip-") && name.ends_with(".wav"))
                && !referenced.contains(&comparable(&file))
                && fs::remove_file(&file).is_ok()
            {
                removed.push(file);
            }
        }
        let _ = fs::remove_dir(folder);
    }
    let _ = fs::remove_dir(draft);
    Ok(removed)
}

pub(crate) fn plain_directory(path: &Path) -> bool {
    plain_entry(path, fs::Metadata::is_dir)
}

pub(crate) fn plain_file(path: &Path) -> bool {
    plain_entry(path, fs::Metadata::is_file)
}

fn plain_entry(path: &Path, expected: fn(&fs::Metadata) -> bool) -> bool {
    let Ok(metadata) = fs::symlink_metadata(path) else {
        return false;
    };
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        // FILE_ATTRIBUTE_REPARSE_POINT : inclut les jonctions Windows.
        if metadata.file_attributes() & 0x400 != 0 {
            return false;
        }
    }
    expected(&metadata)
}

/// De quoi comparer deux chemins qui désignent le même fichier.
///
/// Windows ne distingue pas la casse, et les séparateurs se mélangent dès qu'un
/// chemin a transité par du JSON. Comparer les chaînes brutes ferait passer
/// pour orphelin un fichier bel et bien référencé — donc l'effacerait.
pub fn comparable(path: &Path) -> String {
    let key = crate::library::normalize_path_key(path);
    if cfg!(windows) {
        key
    } else {
        key.to_lowercase()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_projects_never_use_the_scratch_folder_or_their_title_as_an_id() {
        let draft = MediaProject::draft();
        for name in [
            "Scratch.mixcanvas",
            "sCrAtCh.mixcanvas",
            ".mixcanvas",
            ".hidden.mixcanvas",
            "Soirée.mixcanvas",
        ] {
            let path = Path::new(name);
            let project = draft.saved_as(path);
            assert!(project.folder().starts_with("Project-"));
            assert_ne!(project.folder(), draft.folder());
            assert_eq!(project.saved_as(path).id, project.id);
            assert_ne!(
                project.saved_as(&Path::new("other").join(name)).id,
                project.id
            );
        }
    }
    #[test]
    fn only_new_drafts_move_on_first_save() {
        assert_eq!(
            relocation_for(&MediaProject::draft().folder(), "Soirée"),
            Relocation::Move
        );
        assert_eq!(relocation_for("Scratch", "Soirée"), Relocation::Copy);
        assert_eq!(relocation_for("Soirée", "Soirée v2"), Relocation::Copy);
        assert_eq!(relocation_for("Soirée", "Soirée"), Relocation::None);
    }

    #[test]
    fn save_as_copies_legacy_renders_without_removing_the_originals() {
        let root = scratch_root("legacy-copy");
        let draft = MediaProject::draft();
        let (mut store, bake, stem) = session_with_media(&root, "Scratch");
        let saved = draft.saved_as(&root.join("copy.mixcanvas"));
        let db = &mut store.connection;
        draft.save(db, &root, &saved).unwrap();
        assert!(stem.is_file() && bake.is_file());
        for row in media_rows(db).unwrap() {
            assert!(Path::new(&row.path).starts_with(root.join(saved.folder())));
            assert!(Path::new(&row.path).is_file());
        }
        fs::remove_dir_all(root).unwrap();
    }

    fn scratch_root(label: &str) -> PathBuf {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("system clock should be after the Unix epoch")
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "mixcanvas-media-{}-{label}-{stamp}",
            std::process::id()
        ));
        fs::create_dir_all(&root).expect("root should be created");
        root
    }

    fn memory_db() -> Connection {
        let connection = Connection::open_in_memory().expect("database should open");
        connection
            .execute_batch(
                "CREATE TABLE library_tracks (id INTEGER PRIMARY KEY, file_path TEXT NOT NULL);
                 CREATE TABLE clip_stems (id INTEGER PRIMARY KEY, file_path TEXT NOT NULL);
                 CREATE TABLE clip_bakes (id INTEGER PRIMARY KEY, file_path TEXT NOT NULL);
                 CREATE TEMP TABLE history_clip_bakes (file_path TEXT NOT NULL);
                 CREATE TEMP TABLE history_clip_stems (file_path TEXT NOT NULL);
                 CREATE TABLE removed_clip_stems (id INTEGER PRIMARY KEY, file_path TEXT NOT NULL);
                 CREATE TABLE removed_clip_bakes (id INTEGER PRIMARY KEY, file_path TEXT NOT NULL);",
            )
            .expect("tables should be created");
        connection
    }

    /// Le balayage ne prend pas ce que l'annulation s'apprête à rendre.
    ///
    /// Les tables d'attente gardent les médias d'un clip supprimé le temps qu'on
    /// puisse annuler. Les ignorer ici ferait effacer le fichier que
    /// l'annulation va réclamer — le clip reviendrait avec sa ligne et sans son
    /// WAV, ce qui est le défaut qu'on vient de fermer, repris par l'autre bout.
    #[test]
    fn the_sweep_spares_media_an_undo_could_still_want() {
        let root = scratch_root("held");
        let draft = MediaProject::draft();
        let folder = project_media_folder(&root, &draft.folder(), "bakes").expect("folder");
        let held = folder.join("clip-1-1.wav");
        let orphan = folder.join("clip-2-2.wav");
        fs::write(&held, b"audio").expect("held should be written");
        fs::write(&orphan, b"audio").expect("orphan should be written");

        let connection = memory_db();
        connection
            .execute(
                "INSERT INTO removed_clip_bakes (file_path) VALUES (?1)",
                params![held.to_string_lossy()],
            )
            .expect("the held row should be written");

        let removed = sweep_orphans(&connection, &root, &draft).expect("the sweep should run");

        assert!(held.is_file(), "un média en attente d'annulation reste");
        assert!(!orphan.is_file(), "un vrai orphelin part");
        assert_eq!(removed.len(), 1);

        let _ = fs::remove_dir_all(&root);
    }

    /// Un fichier partagé par deux clips garde ses deux références.
    ///
    /// La scission et la duplication recopient le **chemin** d'un stem ou d'une
    /// cuisson, pas son contenu : deux lignes désignent alors le même fichier.
    /// En traitant les lignes une à une, la première déplaçait le fichier et la
    /// seconde repartait sans rien faire, sa source ayant disparu — elle
    /// continuait donc de pointer un emplacement vide. La première sauvegarde
    /// cassait ainsi la moitié des références, sans rien signaler.
    #[test]
    fn a_file_two_clips_share_keeps_both_references() {
        let root = scratch_root("shared");
        let draft = MediaProject::draft();
        let folder = project_media_folder(&root, &draft.folder(), "stems").expect("folder");
        let shared = folder.join("shared.wav");
        fs::write(&shared, b"audio").expect("the shared file should be written");

        let mut connection = memory_db();
        for _ in 0..2 {
            connection
                .execute(
                    "INSERT INTO clip_stems (file_path) VALUES (?1)",
                    params![shared.to_string_lossy()],
                )
                .expect("stem row");
        }

        let carried =
            relocate_project_media(&mut connection, &root, &draft.folder(), "Saved", |_| Ok(()))
                .expect("the media should move");

        // Un seul fichier porté, même si deux lignes le désignaient.
        assert_eq!(
            carried, 1,
            "le compte porte sur les fichiers, pas les lignes"
        );

        let paths: Vec<String> = connection
            .prepare("SELECT file_path FROM clip_stems ORDER BY id")
            .expect("statement")
            .query_map([], |row| row.get::<_, String>(0))
            .expect("query")
            .collect::<Result<Vec<_>, _>>()
            .expect("rows");
        assert_eq!(paths.len(), 2);
        for path in &paths {
            assert!(
                Path::new(path).is_file(),
                "chaque référence doit désigner un fichier qui existe : {path}"
            );
            assert!(
                path.contains("Saved"),
                "et pointer la nouvelle place : {path}"
            );
        }
        assert_eq!(paths[0], paths[1], "les deux désignent toujours le même");
        assert!(!shared.is_file(), "l'ancien emplacement est libéré");

        let _ = fs::remove_dir_all(&root);
    }

    /// Le premier enregistrement emmène les médias, et la base suit.
    #[test]
    fn the_first_save_carries_the_media_and_rewrites_the_paths() {
        let root = scratch_root("move");
        let draft = MediaProject::draft();
        let from = project_media_folder(&root, &draft.folder(), "stems").expect("folder");
        let stem = from.join("clip-1 [vocals].wav");
        fs::write(&stem, b"audio").expect("stem should be written");
        let baked_folder = project_media_folder(&root, &draft.folder(), "bakes").expect("folder");
        let bake = baked_folder.join("clip-1-42.wav");
        fs::write(&bake, b"audio").expect("bake should be written");

        let mut connection = memory_db();
        connection
            .execute(
                "INSERT INTO clip_stems (file_path) VALUES (?1)",
                params![stem.to_string_lossy()],
            )
            .expect("stem row");
        connection
            .execute(
                "INSERT INTO clip_bakes (file_path) VALUES (?1)",
                params![bake.to_string_lossy()],
            )
            .expect("bake row");

        let carried =
            relocate_project_media(&mut connection, &root, &draft.folder(), "Soirée", |_| {
                Ok(())
            })
            .expect("the media should move");

        assert_eq!(carried, 2);
        assert!(!stem.is_file(), "l'original est parti");
        assert!(
            root.join("Soirée/stems/clip-1 [vocals].wav").is_file(),
            "et il est arrivé"
        );
        assert!(root.join("Soirée/bakes/clip-1-42.wav").is_file());
        let stored: String = connection
            .query_row("SELECT file_path FROM clip_stems", [], |row| row.get(0))
            .expect("path should read");
        assert!(
            stored.contains("Soirée"),
            "la base désigne l'arrivée, pas le départ : {stored}"
        );

        let _ = fs::remove_dir_all(&root);
    }

    /// « Enregistrer sous » depuis un projet nommé duplique : l'original doit
    /// continuer de trouver ses fichiers là où son projet les attend.
    #[test]
    fn saving_under_a_new_name_leaves_the_first_project_playable() {
        let root = scratch_root("copy");
        let from = project_media_folder(&root, "Soirée", "stems").expect("folder");
        let stem = from.join("clip-1 [vocals].wav");
        fs::write(&stem, b"audio").expect("stem should be written");

        let mut connection = memory_db();
        connection
            .execute(
                "INSERT INTO clip_stems (file_path) VALUES (?1)",
                params![stem.to_string_lossy()],
            )
            .expect("stem row");

        relocate_project_media(&mut connection, &root, "Soirée", "Soirée v2", |_| Ok(()))
            .expect("the media should copy");

        assert!(stem.is_file(), "l'original reste : son projet en dépend");
        assert!(root.join("Soirée v2/stems/clip-1 [vocals].wav").is_file());

        let _ = fs::remove_dir_all(&root);
    }

    fn session_with_media(
        root: &Path,
        folder: &str,
    ) -> (crate::library::LibraryStore, PathBuf, PathBuf) {
        use crate::{library::LibraryStore, timeline};
        let mut store = LibraryStore::open(Path::new(":memory:")).unwrap();
        let db = &mut store.connection;
        let track = root.join("source.wav");
        fs::write(&track, b"source").unwrap();
        db.execute(
            "INSERT INTO library_tracks
             (file_path, path_key, file_name, duration_ms, sample_rate, channels,
              bpm, first_beat_ms, beat_count, analysis_status)
             VALUES (?1, ?1, 'source.wav', 2000, 44100, 2, 120, 0, 4, 'analyzed')",
            [track.to_string_lossy()],
        )
        .unwrap();
        let id = timeline::add_clip(db, 1, Some(0.0), Some(0)).unwrap().clips[0].id;
        let bake = project_media_folder(root, folder, "bakes")
            .unwrap()
            .join("clip-1-42.wav");
        let stem = project_media_folder(root, folder, "stems")
            .unwrap()
            .join("clip-1 [vocals].wav");
        fs::write(&bake, b"baked audio").unwrap();
        fs::write(&stem, b"separated audio").unwrap();
        db.execute(
            "INSERT INTO clip_bakes (clip_id, file_path, source_from_ms, removed)
                    VALUES (?1, ?2, 0, '{}')",
            params![id, bake.to_string_lossy()],
        )
        .unwrap();
        db.execute(
            "INSERT INTO clip_stems (clip_id, kind, file_path, source_from_ms)
                    VALUES (?1, 'vocals', ?2, 0)",
            params![id, stem.to_string_lossy()],
        )
        .unwrap();
        (store, bake, stem)
    }

    #[test]
    fn save_as_refuses_a_blocked_second_copy_without_publishing() {
        let root = scratch_root("blocked-copy");
        let draft = MediaProject::draft();
        let (mut store, bake, stem) = session_with_media(&root, &draft.folder());
        let path = root.join("mix.mixcanvas");
        let saved = draft.saved_as(&path);
        let blocked = root
            .join(saved.folder())
            .join("bakes")
            .join(bake.file_name().unwrap());
        fs::create_dir_all(blocked.parent().unwrap()).unwrap();
        fs::write(&blocked, b"already here").unwrap();
        fs::write(&path, b"previous project").unwrap();
        let result = draft.save(&mut store.connection, &root, &saved);
        let was_published = fs::read(&path).unwrap() != b"previous project";
        let original_ok = bake.is_file() && stem.is_file();
        assert_eq!(fs::read(&blocked).unwrap(), b"already here");
        assert!(
            !root
                .join(saved.folder())
                .join("stems")
                .join(stem.file_name().unwrap())
                .exists()
        );
        fs::remove_dir_all(root).unwrap();
        assert!(
            result.is_err() && !was_published && original_ok,
            "save={result:?}, published={was_published}, original_ok={original_ok}"
        );
    }

    #[test]
    fn save_as_project_failure_leaves_the_draft_playable_at_its_original_paths() {
        let root = scratch_root("blocked-project");
        let draft = MediaProject::draft();
        let (mut store, bake, stem) = session_with_media(&root, &draft.folder());
        let path = root.join("blocked.mixcanvas");
        fs::create_dir(&path).unwrap();
        let saved = draft.saved_as(&path);
        let db = &mut store.connection;
        let before = protected_paths(db).unwrap();
        let result = draft.save(db, &root, &saved);
        let intact = before == protected_paths(db).unwrap()
            && bake.is_file()
            && stem.is_file()
            && Path::new(&crate::timeline::render_plan(db).unwrap().clips[0].file_path) == bake;
        fs::remove_dir_all(root).unwrap();
        assert!(
            result.is_err() && intact,
            "save={result:?}, intact={intact}"
        );
    }

    fn check_reopened(root: &Path, project: &MediaProject, clips: usize) {
        use crate::{library::LibraryStore, project as projects, timeline};
        let file = projects::read_from(project.path.as_ref().unwrap()).unwrap();
        assert_eq!(file.media_id, Some(project.id));
        let mut store = LibraryStore::open(Path::new(":memory:")).unwrap();
        let db = &mut store.connection;
        projects::apply(db, &file).unwrap();
        let plan = timeline::render_plan(db).unwrap();
        assert_eq!(plan.clips.len(), clips);
        for clip in plan.clips {
            assert!(
                Path::new(&clip.file_path).starts_with(root.join(project.folder()).join("bakes"))
            );
            assert_eq!(fs::read(clip.file_path).unwrap(), b"baked audio");
        }
        let rows = media_rows(db).unwrap();
        for (kind, bytes) in [
            ("stems", b"separated audio".as_slice()),
            ("bakes", b"baked audio".as_slice()),
        ] {
            let folder = root.join(project.folder()).join(kind);
            assert_eq!(fs::read_dir(&folder).unwrap().count(), 1);
            for table in [format!("clip_{kind}"), format!("history_clip_{kind}")] {
                let references = rows
                    .iter()
                    .filter(|row| row.table == table)
                    .collect::<Vec<_>>();
                assert_eq!(references.len(), clips, "{table}");
                for row in references {
                    assert!(Path::new(&row.path).starts_with(&folder));
                    assert_eq!(fs::read(&row.path).unwrap(), bytes);
                }
            }
        }
    }

    #[test]
    fn save_as_shared_audio_survives_delete_undo_and_independent_reopen() {
        use crate::timeline;
        let root = scratch_root("shared-undo");
        let draft = MediaProject::draft();
        let (mut store, _, _) = session_with_media(&root, &draft.folder());
        let db = &mut store.connection;
        let both = timeline::duplicate_clip(db, 1).unwrap();
        assert_eq!(both.clips.len(), 2);
        timeline::remove_clip(db, both.clips[1].id).unwrap();
        let x = draft.saved_as(&root.join("X.mixcanvas"));
        draft.save(db, &root, &x).unwrap();
        timeline::restore_snapshot(db, &both).unwrap();
        let y = x.saved_as(&root.join("Y.mixcanvas"));
        x.save(db, &root, &y).unwrap();
        for (project, other, clips) in [(&x, &y, 1), (&y, &x, 2)] {
            let hidden = root.join("unavailable");
            fs::rename(root.join(other.folder()), &hidden).unwrap();
            check_reopened(&root, project, clips);
            fs::rename(&hidden, root.join(other.folder())).unwrap();
        }
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn save_as_sql_refusal_rolls_back_every_reference_and_allows_retry() {
        let root = scratch_root("sql-refusal");
        let draft = MediaProject::draft();
        let (mut store, bake, stem) = session_with_media(&root, &draft.folder());
        let db = &mut store.connection;
        let path = root.join("X.mixcanvas");
        fs::write(&path, b"previous").unwrap();
        let saved = draft.saved_as(&path);
        crate::timeline::snapshot(db).unwrap();
        let before = protected_paths(db).unwrap();
        db.execute_batch(
            "CREATE TEMP TRIGGER refuse BEFORE UPDATE OF file_path ON history_clip_bakes
                          BEGIN SELECT RAISE(IGNORE); END;",
        )
        .unwrap();
        let err = draft.save(db, &root, &saved).unwrap_err();
        assert!(err.contains("Cannot update"), "{err}");
        assert_eq!(fs::read(&path).unwrap(), b"previous");
        assert_eq!(protected_paths(db).unwrap(), before);
        assert!(bake.is_file() && stem.is_file());
        db.execute_batch("DROP TRIGGER refuse").unwrap();
        draft.save(db, &root, &saved).unwrap();
        check_reopened(&root, &saved, 1);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn save_as_failed_commit_keeps_the_published_copy_and_the_live_draft() {
        let root = scratch_root("late-failure");
        let draft = MediaProject::draft();
        let (mut store, bake, stem) = session_with_media(&root, &draft.folder());
        let db = &mut store.connection;
        let before = protected_paths(db).unwrap();
        let saved = draft.saved_as(&root.join("X.mixcanvas"));
        db.execute_batch(
            "PRAGMA foreign_keys = ON;
            CREATE TABLE parent (id INTEGER PRIMARY KEY);
            CREATE TABLE child (id INTEGER REFERENCES parent(id) DEFERRABLE INITIALLY DEFERRED);
            CREATE TEMP TRIGGER fail_commit AFTER UPDATE OF file_path ON main.clip_bakes
                BEGIN INSERT INTO child VALUES (1); END;",
        )
        .unwrap();
        let err = draft.save(db, &root, &saved).unwrap_err();
        assert!(err.contains("Reopen the saved file"), "{err}");
        assert!(db.is_autocommit());
        assert_eq!(protected_paths(db).unwrap(), before);
        assert!(bake.is_file() && stem.is_file());
        check_reopened(&root, &saved, 1);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn save_as_refuses_missing_active_or_undo_only_renders() {
        for undo_only in [false, true] {
            let root = scratch_root("missing");
            let draft = MediaProject::draft();
            let (mut store, bake, stem) = session_with_media(&root, &draft.folder());
            let db = &mut store.connection;
            let path = root.join("X.mixcanvas");
            let saved = draft.saved_as(&path);
            let before = crate::timeline::snapshot(db).unwrap();
            if undo_only {
                crate::timeline::clear_timeline(db).unwrap();
            }
            fs::remove_file(&bake).unwrap();
            let err = draft.save(db, &root, &saved).unwrap_err();
            assert!(err.contains("clip-1-42.wav"), "{err}");
            assert!(!path.exists() && stem.exists());
            fs::write(&bake, b"baked audio").unwrap();
            if undo_only {
                crate::timeline::restore_snapshot(db, &before).unwrap();
            }
            draft.save(db, &root, &saved).unwrap();
            check_reopened(&root, &saved, 1);
            fs::remove_dir_all(root).unwrap();
        }
    }

    #[test]
    fn save_as_spares_a_draft_render_also_imported_in_the_library() {
        let root = scratch_root("imported-draft");
        let draft = MediaProject::draft();
        let (mut store, bake, stem) = session_with_media(&root, &draft.folder());
        let db = &mut store.connection;
        db.execute(
            "INSERT INTO library_tracks (file_path, path_key, file_name, duration_ms, sample_rate, channels)
             VALUES (?1, ?1, 'clip-1-42.wav', 2000, 44100, 2)",
            [bake.to_string_lossy()],
        )
        .unwrap();
        let saved = draft.saved_as(&root.join("X.mixcanvas"));
        draft.save(db, &root, &saved).unwrap();
        assert_eq!(fs::read(&bake).unwrap(), b"baked audio");
        assert!(!stem.exists());
        check_reopened(&root, &saved, 1);
        fs::remove_dir_all(root).unwrap();
    }

    fn empty_project() -> crate::project::ProjectFile {
        let store = crate::library::LibraryStore::open(Path::new(":memory:")).unwrap();
        crate::project::collect(&store.connection).unwrap()
    }

    #[test]
    fn saved_scratch_keeps_its_id_and_media_across_reopen_and_save_as() {
        use crate::{project, timeline};
        let root = scratch_root("homonyms");
        let draft = MediaProject::draft();
        let (mut store, bake, stem) = session_with_media(&root, &draft.folder());
        let db = &mut store.connection;
        let path = root.join("Scratch.mixcanvas");
        let saved = draft.saved_as(&path);
        draft.save(db, &root, &saved).unwrap();
        let first_bake = root
            .join(saved.folder())
            .join("bakes")
            .join(bake.file_name().unwrap());
        let first_stem = root
            .join(saved.folder())
            .join("stems")
            .join(stem.file_name().unwrap());
        let other = empty_project();
        project::apply(db, &other).unwrap();
        assert!(sweep_orphans(db, &root, &saved).unwrap().is_empty());
        let file = project::read_from(&path).unwrap();
        let reopened = MediaProject::opened(&path, file.media_id);
        assert_eq!(reopened.id, saved.id);
        project::apply(db, &file).unwrap();
        let plan = timeline::render_plan(db).unwrap();
        assert_eq!(Path::new(&plan.clips[0].file_path), first_bake);

        fs::create_dir(root.join("second")).unwrap();
        let second = root.join("second/Scratch.mixcanvas");
        let copy = reopened.saved_as(&second);
        reopened.save(db, &root, &copy).unwrap();
        assert_ne!(saved.id, copy.id);
        assert_eq!(project::read_from(&second).unwrap().media_id, Some(copy.id));
        let second_bake = timeline::render_plan(db).unwrap().clips[0]
            .file_path
            .clone();
        assert_ne!(Path::new(&second_bake), first_bake);
        assert_eq!(fs::read(second_bake).unwrap(), b"baked audio");
        assert_eq!(fs::read(first_bake).unwrap(), b"baked audio");
        assert_eq!(fs::read(first_stem).unwrap(), b"separated audio");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn legacy_scratch_survives_switching_projects_and_closing() {
        use crate::{project, timeline};
        let root = scratch_root("legacy");
        let path = root.join("Scratch.mixcanvas");
        let (mut store, bake, stem) = session_with_media(&root, "Scratch");
        let db = &mut store.connection;
        let other = empty_project();
        project::write_to(db, &path, None).unwrap();
        project::apply(db, &other).unwrap();
        assert!(timeline::snapshot(db).unwrap().clips.is_empty());
        let removed = sweep_orphans(db, &root, &MediaProject::draft()).unwrap();
        let legacy = project::read_from(&path).unwrap();
        assert!(legacy.media_id.is_none());
        project::apply(db, &legacy).unwrap();
        let plan = timeline::render_plan(db).unwrap();
        assert_eq!(Path::new(&plan.clips[0].file_path), bake);
        let restored = fs::read(&bake).is_ok_and(|b| b == b"baked audio")
            && fs::read(&stem).is_ok_and(|b| b == b"separated audio");
        fs::remove_dir_all(&root).unwrap();
        assert!(restored, "saved media lost on close: {removed:?}");
    }

    #[test]
    fn the_sweep_must_not_take_a_saved_project_s_media() {
        let root = scratch_root("saved");
        let folder = project_media_folder(&root, "Soirée", "bakes").expect("folder");
        let baked = folder.join("clip-1-42.wav");
        fs::write(&baked, b"audio").expect("bake should be written");

        // La session a été vidée : plus une seule ligne ne désigne ce fichier.
        // Le projet « Soirée », lui, existe toujours sur le disque et le
        // réclamera à la prochaine ouverture.
        let connection = memory_db();
        let removed = sweep_orphans(&connection, &root, &MediaProject::draft()).unwrap();

        assert!(
            baked.is_file(),
            "le fichier d'un projet nommé a été effacé — le projet ne le retrouvera plus"
        );
        assert!(removed.is_empty());

        let _ = fs::remove_dir_all(&root);
    }

    /// Le balayage n'efface que ce vers quoi plus rien ne pointe.
    #[test]
    fn the_sweep_only_takes_what_nothing_refers_to() {
        let root = scratch_root("sweep");
        let draft = MediaProject::draft();
        let folder = project_media_folder(&root, &draft.folder(), "stems").expect("folder");
        let kept = folder.join("clip-1 [vocals].wav");
        let orphan = folder.join("clip-1 [instrumental].wav");
        fs::write(&kept, b"audio").expect("kept should be written");
        fs::write(&orphan, b"audio").expect("orphan should be written");

        let connection = memory_db();
        connection
            .execute(
                // La casse et les séparateurs diffèrent volontairement : un
                // chemin passé par du JSON revient rarement tel quel, et le
                // comparer brut ferait effacer un fichier bel et bien utilisé.
                "INSERT INTO clip_stems (file_path) VALUES (?1)",
                params![kept.to_string_lossy().to_uppercase().replace('/', "\\")],
            )
            .expect("stem row");

        let removed = sweep_orphans(&connection, &root, &draft).expect("the sweep should run");

        assert!(kept.is_file(), "un fichier référencé ne bouge pas");
        assert!(!orphan.is_file(), "un orphelin part");
        assert_eq!(removed.len(), 1);

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn cleanup_spares_previous_drafts_imported_audio_and_unrelated_files() {
        let root = scratch_root("drafts");
        let draft = MediaProject::draft();
        let other = MediaProject::draft();
        let folder = project_media_folder(&root, &draft.folder(), "bakes").unwrap();
        let old = project_media_folder(&root, &other.folder(), "bakes")
            .unwrap()
            .join("clip-1-42.wav");
        let imported = folder.join("clip-2-42.wav");
        let unknown = folder.join("recording.wav");
        let orphan = folder.join("clip-3-42.wav");
        for path in [&old, &imported, &unknown, &orphan] {
            fs::write(path, b"audio").unwrap();
        }
        let db = memory_db();
        db.execute(
            "INSERT INTO library_tracks (file_path) VALUES (?1)",
            [imported.to_string_lossy()],
        )
        .unwrap();
        assert_eq!(sweep_orphans(&db, &root, &draft).unwrap(), vec![orphan]);
        for path in [&old, &imported, &unknown] {
            assert_eq!(fs::read(path).unwrap(), b"audio");
        }
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn paths_that_differ_only_in_case_or_separator_are_the_same_file() {
        // Sinon un fichier référencé passerait pour orphelin, et le balayage
        // l'effacerait.
        assert_eq!(
            comparable(Path::new(r"C:\App\Files\Scratch\stems\A.wav")),
            comparable(Path::new("c:/app/files/scratch/stems/a.wav"))
        );
    }
}
