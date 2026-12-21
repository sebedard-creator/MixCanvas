//! Publication du bounce : aucune écriture à travers le nom choisi par
//! l'utilisateur. La destination n'est remplacée qu'à la toute fin.
use std::{
    fs::{self, File, OpenOptions},
    io::ErrorKind,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use same_file::Handle;

use crate::media::{BounceMedia, SCRATCH_PROJECT};
use crate::timeline::TimelineRenderPlan;

pub(super) struct TemporaryFile {
    pub path: PathBuf,
}

impl TemporaryFile {
    pub fn create(folder: &Path, suffix: &str) -> Result<(Self, File), String> {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|error| format!("Could not name the temporary file: {error}"))?
            .as_nanos();
        for attempt in 0..16 {
            let path = folder.join(format!(
                ".mixcanvas-{}-{stamp}-{attempt}.{suffix}",
                std::process::id()
            ));
            match OpenOptions::new().write(true).create_new(true).open(&path) {
                Ok(file) => return Ok((Self { path }, file)),
                Err(error) if error.kind() == ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(format!("Could not create the temporary file: {error}")),
            }
        }
        Err("Could not find a free name for the temporary file.".to_owned())
    }
}

impl Drop for TemporaryFile {
    fn drop(&mut self) {
        if !self.path.as_os_str().is_empty() {
            let _ = fs::remove_file(&self.path);
        }
    }
}

pub(super) struct Destination {
    path: PathBuf,
    previous: Option<Handle>,
}

fn existing_file(path: &Path) -> Result<Option<Handle>, String> {
    match fs::symlink_metadata(path) {
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Ok(metadata) if !metadata.is_file() => {
            Err("Choose a regular file, not a link or folder.".to_owned())
        }
        Ok(_) => Handle::from_path(path)
            .map(Some)
            .map_err(|error| format!("Could not check the destination: {error}")),
        Err(error) => Err(format!("Could not check the destination: {error}")),
    }
}

impl Destination {
    pub fn check(
        path: &Path,
        plan: &TimelineRenderPlan,
        media: Option<&BounceMedia>,
    ) -> Result<Self, String> {
        let filename = path.file_name().ok_or("Choose a file name for the mix.")?;
        let parent = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let folder = parent
            .canonicalize()
            .map_err(|error| format!("Could not open the destination folder: {error}"))?;
        // Réserver les dossiers de travail même pour les projets fermés, dont
        // les médias ne figurent plus dans la base. BAKE interne : media = None.
        if let Some(media) = media {
            let root = media
                .root
                .canonicalize()
                .map_err(|error| format!("Could not check the media folder: {error}"))?;
            if let Ok(relative) = folder.strip_prefix(root) {
                let mut parts = relative.iter();
                let scratch = parts
                    .next()
                    .is_some_and(|s| s.eq_ignore_ascii_case(SCRATCH_PROJECT));
                let managed = parts.next().is_some_and(|s| {
                    s.eq_ignore_ascii_case("stems") || s.eq_ignore_ascii_case("bakes")
                });
                if scratch || managed {
                    return Err(
                        "Choose a folder outside MixCanvas scratch, stems and bakes.".to_owned(),
                    );
                }
            }
        }
        let destination = folder.join(filename);
        let previous = existing_file(&destination)?;
        let protected = plan
            .clips
            .iter()
            .map(|clip| Path::new(&clip.file_path))
            .chain(
                media
                    .into_iter()
                    .flat_map(|m| m.protected.iter().map(PathBuf::as_path)),
            );
        let key = crate::library::normalize_path_key(path);
        for input in protected {
            let collision = || {
                format!(
                    "This file is used by MixCanvas: {}. Choose another name for the mix.",
                    input.display()
                )
            };
            // Le nom aussi est réservé quand la source est temporairement absente.
            if input == destination || crate::library::normalize_path_key(input) == key {
                return Err(collision());
            }
            // Ne pas ouvrir toute la bibliothèque pour une nouvelle destination.
            if let Some(target) = &previous {
                match Handle::from_path(input) {
                    Ok(source) if &source == target => return Err(collision()),
                    Ok(_) => {}
                    Err(error) if error.kind() == ErrorKind::NotFound => {}
                    Err(error) => {
                        return Err(format!(
                            "Could not check {} before replacing the mix: {error}. Choose a new name.",
                            input.display()
                        ));
                    }
                }
            }
        }
        Ok(Self {
            path: destination,
            previous,
        })
    }

    pub fn write<T>(self, render: impl FnOnce(&File) -> Result<T, String>) -> Result<T, String> {
        let folder = self.path.parent().expect("canonical destination folder");
        let (mut temporary, file) = TemporaryFile::create(folder, "bounce-tmp")?;
        let result = render(&file)?;
        file.sync_all()
            .map_err(|error| format!("Could not finish the mix: {error}"))?;
        drop(file);
        // L'export peut durer des minutes. Ne pas écraser un nouveau fichier
        // apparu à cette adresse depuis la boîte de dialogue.
        if existing_file(&self.path)? != self.previous {
            return Err(
                "The destination changed during the bounce. Choose another name.".to_owned(),
            );
        }
        drop(self.previous);
        fs::rename(&temporary.path, &self.path)
            .map_err(|error| format!("Could not replace the destination: {error}"))?;
        temporary.path.clear();
        Ok(result)
    }
}
