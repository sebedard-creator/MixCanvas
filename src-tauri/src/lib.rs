pub mod analysis;
mod audio;
mod jobs;
mod library;
mod media;
mod media_history;
#[cfg(test)]
mod media_history_tests;
mod project;
#[cfg(test)]
mod session_reference;
mod stem_job;
mod tempo;
mod timeline;
mod transport;

use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

use analysis::{BatchAnalyzer, BeatModelPaths, analyze_audio_near, analyze_waveform};
use audio::{
    BounceFormat, BounceSummary, PreviewEngine, PreviewSnapshot, TimelinePlaybackEngine,
    bounce_timeline_with_normalization,
};
use library::{AnalysisBatchResult, LibraryImportResult, LibraryStore, LibraryTrack};
use tauri::{Emitter, Manager, State};
use timeline::{PlayedEffect, TimelineSnapshot};
use transport::{TimelineTransport, TimelineTransportSnapshot};

type AudioState = Arc<Mutex<PreviewEngine>>;
type LibraryState = Arc<Mutex<LibraryStore>>;
// Un seul décodage d'analyse à la fois, sans réserver la bibliothèque.
// Attendre entre deux fichiers ne bloque ni la lecture ni les commandes.
type AnalysisState = Arc<Mutex<()>>;
type TimelineTransportState = Arc<Mutex<TimelineTransport>>;
type TimelinePlaybackState = Arc<Mutex<TimelinePlaybackEngine>>;
/// Seul un brouillon créé pendant cette exécution est éligible au nettoyage.
struct MediaLocation {
    root: PathBuf,
    project: media::MediaProject,
}

type MediaState = Arc<Mutex<MediaLocation>>;

fn with_audio_engine(
    state: &State<'_, AudioState>,
    operation: impl FnOnce(&mut PreviewEngine) -> Result<PreviewSnapshot, String>,
) -> Result<PreviewSnapshot, String> {
    let mut engine = state
        .lock()
        .map_err(|_| "The audio engine is in an invalid state.".to_owned())?;

    operation(&mut engine)
}

#[tauri::command]
fn load_preview(
    path: String,
    state: State<'_, AudioState>,
    library_state: State<'_, LibraryState>,
    playback_state: State<'_, TimelinePlaybackState>,
    transport_state: State<'_, TimelineTransportState>,
) -> Result<PreviewSnapshot, String> {
    suspend_timeline_audio(&library_state, &playback_state, &transport_state)?;
    with_audio_engine(&state, |engine| engine.load(path))
}

fn suspend_timeline_audio(
    library_state: &State<'_, LibraryState>,
    playback_state: &State<'_, TimelinePlaybackState>,
    transport_state: &State<'_, TimelineTransportState>,
) -> Result<(), String> {
    with_playback_timing(
        library_state,
        playback_state,
        transport_state,
        |player, transport, map, end| {
            player.pause_if_playing();
            player.release_output();
            transport.pause(map, end)
        },
    )?;
    Ok(())
}

#[tauri::command]
fn play_preview(
    state: State<'_, AudioState>,
    library_state: State<'_, LibraryState>,
    playback_state: State<'_, TimelinePlaybackState>,
    transport_state: State<'_, TimelineTransportState>,
) -> Result<PreviewSnapshot, String> {
    suspend_timeline_audio(&library_state, &playback_state, &transport_state)?;
    with_audio_engine(&state, PreviewEngine::play)
}

#[tauri::command]
fn pause_preview(state: State<'_, AudioState>) -> Result<PreviewSnapshot, String> {
    with_audio_engine(&state, PreviewEngine::pause)
}

#[tauri::command]
fn stop_preview(state: State<'_, AudioState>) -> Result<PreviewSnapshot, String> {
    with_audio_engine(&state, PreviewEngine::stop)
}

#[tauri::command]
fn seek_preview(position_ms: u64, state: State<'_, AudioState>) -> Result<PreviewSnapshot, String> {
    with_audio_engine(&state, |engine| engine.seek(position_ms))
}

#[tauri::command]
fn set_preview_speed(speed: f32, state: State<'_, AudioState>) -> Result<PreviewSnapshot, String> {
    with_audio_engine(&state, |engine| engine.set_speed(speed))
}

#[tauri::command]
fn preview_snapshot(state: State<'_, AudioState>) -> Result<PreviewSnapshot, String> {
    with_audio_engine(&state, |engine| Ok(engine.snapshot()))
}

fn with_library(
    state: &State<'_, LibraryState>,
    operation: impl FnOnce(&mut LibraryStore) -> Result<Vec<LibraryTrack>, String>,
) -> Result<Vec<LibraryTrack>, String> {
    let mut library = state
        .lock()
        .map_err(|_| "The library is in an invalid state.".to_owned())?;

    operation(&mut library)
}

#[tauri::command]
fn list_library_tracks(state: State<'_, LibraryState>) -> Result<Vec<LibraryTrack>, String> {
    with_library(&state, |library| library.list_tracks())
}

/// Les préférences du programme, lues d'un bloc au démarrage.
///
/// Rust ne fait que ranger et rendre des chaînes : ce qu'elles signifient
/// regarde l'interface, qui est seule à le savoir. Une préférence ajoutée ne
/// demande donc ni migration ni commande de plus.
#[tauri::command]
fn read_app_preferences(
    state: State<'_, LibraryState>,
) -> Result<std::collections::HashMap<String, String>, String> {
    let library = state
        .lock()
        .map_err(|_| "The library is in an invalid state.".to_owned())?;
    library::read_app_preferences(&library.connection)
}

#[tauri::command]
fn write_app_preference(
    key: String,
    value: String,
    state: State<'_, LibraryState>,
) -> Result<(), String> {
    let library = state
        .lock()
        .map_err(|_| "The library is in an invalid state.".to_owned())?;
    library::write_app_preference(&library.connection, &key, &value)
}

#[tauri::command]
async fn import_library_paths(
    paths: Vec<String>,
    state: State<'_, LibraryState>,
) -> Result<LibraryImportResult, String> {
    let library = Arc::clone(state.inner());
    let job = library
        .lock()
        .map_err(|_| "The library is in an invalid state.")?
        .start_import()?;
    tauri::async_runtime::spawn_blocking(move || {
        let prepared = job.inspect(paths);
        let result = library
            .lock()
            .map_err(|_| "The library is in an invalid state.".to_owned())?
            .finish_import(prepared)?;
        Ok(result.check_files())
    })
    .await
    .map_err(|error| format!("The library import failed: {error}"))?
}

#[tauri::command]
fn remove_library_track(
    id: i64,
    file_path: String,
    state: State<'_, LibraryState>,
) -> Result<Vec<LibraryTrack>, String> {
    with_library(&state, |library| library.remove_track(id, &file_path))
}

/// Tourne la grille d'un morceau d'un temps, sans toucher à son tempo.
///
/// Le geste répond à un défaut précis de l'analyse : elle pose parfois le
/// premier temps sur le deux ou le trois de la mesure. La grille est bonne,
/// elle est seulement tournée, et corriger cela dans l'éditeur demandait de
/// lire une position en millisecondes pour en retrancher un temps.
#[tauri::command]
fn shift_track_downbeat(
    id: i64,
    beats: i32,
    state: State<'_, LibraryState>,
) -> Result<Vec<LibraryTrack>, String> {
    with_grid_edit(&state, |library| library.shift_downbeat(id, beats))
}

#[tauri::command]
fn update_track_beatgrid(
    id: i64,
    bpm: f64,
    first_beat_ms: u64,
    state: State<'_, LibraryState>,
) -> Result<Vec<LibraryTrack>, String> {
    with_grid_edit(&state, |library| {
        library.update_beatgrid_correction(id, bpm, first_beat_ms)
    })
}

fn with_grid_edit(
    state: &State<'_, LibraryState>,
    edit: impl FnOnce(&LibraryStore) -> Result<Vec<LibraryTrack>, String>,
) -> Result<Vec<LibraryTrack>, String> {
    with_library(state, |library| {
        let transaction = library
            .connection
            .unchecked_transaction()
            .map_err(|error| format!("Could not update the beatgrid: {error}"))?;
        let tracks = edit(library)?;
        timeline::validate_clip_layout(&transaction)?;
        transaction
            .commit()
            .map_err(|error| format!("Could not save the beatgrid: {error}"))?;
        Ok(tracks)
    })
}

fn with_timeline(
    state: &State<'_, LibraryState>,
    operation: impl FnOnce(&mut rusqlite::Connection) -> Result<TimelineSnapshot, String>,
) -> Result<TimelineSnapshot, String> {
    let mut library = state
        .lock()
        .map_err(|_| "The library is in an invalid state.".to_owned())?;

    operation(&mut library.connection)
}

/// Rend le mix complet dans un fichier WAV ou MP3, hors ligne.
///
/// Le verrou de la bibliothèque n'est tenu que le temps de construire le plan :
/// le rendu lui-même peut durer des minutes, et l'interface doit rester
/// vivante. Il part sur un fil bloquant pour la même raison.
#[tauri::command]
async fn bounce_mix(
    path: String,
    format: BounceFormat,
    // Absent, le rendu garde le garde-fou du moteur et rien d'autre.
    mastering: Option<crate::audio::mastering::MasteringSettings>,
    normalize: bool,
    app: tauri::AppHandle,
    library_state: State<'_, LibraryState>,
    media_state: State<'_, MediaState>,
) -> Result<BounceSummary, String> {
    let cache_root = media_state
        .lock()
        .map_err(|_| "The media folder is in an invalid state.".to_owned())?
        .root
        .clone();
    let library = Arc::clone(library_state.inner());

    tauri::async_runtime::spawn_blocking(move || {
        let (plan, media) = {
            let library = library
                .lock()
                .map_err(|_| "The library is in an invalid state.".to_owned())?;
            (
                timeline::render_plan(&library.connection)?,
                media::BounceMedia::collect(&library.connection, cache_root)?,
            )
        };
        let mut report = |fraction: f64| {
            // Un échec d'émission ne doit pas interrompre un rendu de plusieurs
            // minutes : au pire la barre cesse d'avancer.
            let _ = app.emit("bounce-progress", fraction);
        };
        bounce_timeline_with_normalization(
            &plan,
            std::path::Path::new(&path),
            format,
            mastering,
            normalize,
            Some(&media),
            &mut report,
        )
    })
    .await
    .map_err(|error| format!("The bounce was interrupted: {error}"))?
}

/// Où trouver la bibliothèque ONNX et le modèle.
///
/// Trois endroits possibles, dans cet ordre : le dossier de ressources du
/// paquet installé, celui de l'exécutable, et l'arborescence du dépôt pendant
/// le développement. Une seule de ces pistes marche selon la façon dont le
/// programme a été lancé, et se tromper donnait « This install is missing its
/// resources folder » — un message qui accuse l'installation alors que rien
/// n'est cassé.
///
/// L'erreur énumère ce qui a été cherché et où : un chemin manquant se diagnostique
/// en le lisant, pas en le devinant.
/// Les deux fichiers lourds, emportés dans l'exécutable.
///
/// Compilés seulement avec `--features embed-resources`, pour le paquet
/// portable : un utilisateur copie un fichier et il fonctionne, sans dossier
/// à garder à côté ni rien à installer.
#[cfg(feature = "embed-resources")]
mod embedded {
    pub const RUNTIME: &[u8] = include_bytes!("../resources/onnxruntime.dll");
    pub const PROVIDERS: &[u8] = include_bytes!("../resources/onnxruntime_providers_shared.dll");
    pub const MODEL: &[u8] = include_bytes!("../resources/models/open-unmix-vocals-fp16.onnx");
    pub const BEAT_MODEL: &[u8] = include_bytes!("../resources/models/beat_this_small.onnx");
    pub const MEL_MODEL: &[u8] = include_bytes!("../resources/models/mel_spectrogram.onnx");
}

/// Dépose les fichiers embarqués à côté de la base, une fois pour toutes.
///
/// Écrits une seule fois : les relire à chaque lancement coûterait trente-cinq
/// mégaoctets de copie pour rien. La taille sert de contrôle — un fichier
/// tronqué par un disque plein serait réécrit au lancement suivant plutôt que
/// de faire échouer la séparation sans explication.
#[cfg(feature = "embed-resources")]
fn unpack_embedded_resources(folder: &Path) -> Result<(), String> {
    fs::create_dir_all(folder.join("models"))
        .map_err(|error| format!("Could not prepare the resources folder: {error}"))?;
    for (relative, bytes) in [
        ("onnxruntime.dll", embedded::RUNTIME),
        ("onnxruntime_providers_shared.dll", embedded::PROVIDERS),
        ("models/open-unmix-vocals-fp16.onnx", embedded::MODEL),
        ("models/beat_this_small.onnx", embedded::BEAT_MODEL),
        ("models/mel_spectrogram.onnx", embedded::MEL_MODEL),
    ] {
        let target = folder.join(relative);
        if target
            .metadata()
            .is_ok_and(|data| data.len() == bytes.len() as u64)
        {
            continue;
        }
        fs::write(&target, bytes)
            .map_err(|error| format!("Could not unpack {relative}: {error}"))?;
    }
    Ok(())
}

fn resource_folder_candidates(app: &tauri::AppHandle) -> Vec<std::path::PathBuf> {
    let mut candidates = Vec::new();
    if let Ok(resources) = app.path().resource_dir() {
        candidates.push(resources.clone());
        candidates.push(resources.join("resources"));
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(folder) = exe.parent()
    {
        candidates.push(folder.to_path_buf());
        candidates.push(folder.join("resources"));
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(target) = exe.parent().and_then(|folder| folder.parent())
        && let Some(root) = target.parent()
    {
        candidates.push(root.join("resources"));
    }
    candidates.push(Path::new(env!("CARGO_MANIFEST_DIR")).join("resources"));
    candidates.sort();
    candidates.dedup();
    candidates
}

fn beat_analysis_resources(app: &tauri::AppHandle) -> Result<BeatModelPaths, String> {
    const MEL_MODEL: &str = "mel_spectrogram.onnx";
    const BEAT_MODEL: &str = "beat_this_small.onnx";
    let candidates = resource_folder_candidates(app);
    for folder in &candidates {
        let mel = folder.join("models").join(MEL_MODEL);
        let beats = folder.join("models").join(BEAT_MODEL);
        if mel.is_file() && beats.is_file() {
            return Ok(BeatModelPaths { mel, beats });
        }
    }

    #[cfg(feature = "embed-resources")]
    if let Some(folder) = unpacked_resources_folder(app) {
        unpack_embedded_resources(&folder)?;
        let mel = folder.join("models").join(MEL_MODEL);
        let beats = folder.join("models").join(BEAT_MODEL);
        if mel.is_file() && beats.is_file() {
            return Ok(BeatModelPaths { mel, beats });
        }
    }

    let looked = candidates
        .iter()
        .map(|folder| folder.to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join(", ");
    Err(format!(
        "BPM analysis needs models/{MEL_MODEL} and models/{BEAT_MODEL}. Looked in: {looked}"
    ))
}

fn separation_resources(
    app: &tauri::AppHandle,
) -> Result<(std::path::PathBuf, std::path::PathBuf), String> {
    const RUNTIME: &str = "onnxruntime.dll";
    const MODEL: &str = "open-unmix-vocals-fp16.onnx";

    let mut candidates: Vec<std::path::PathBuf> = Vec::new();
    if let Ok(resources) = app.path().resource_dir() {
        candidates.push(resources.clone());
        candidates.push(resources.join("resources"));
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(folder) = exe.parent()
    {
        candidates.push(folder.to_path_buf());
        candidates.push(folder.join("resources"));
    }
    // Le dépôt, pendant le développement : l'exécutable est dans
    // `src-tauri/target/debug`, les ressources trois niveaux plus haut.
    if let Ok(exe) = std::env::current_exe()
        && let Some(target) = exe.parent().and_then(|folder| folder.parent())
        && let Some(root) = target.parent()
    {
        candidates.push(root.join("resources"));
    }

    for folder in &candidates {
        let runtime = folder.join(RUNTIME);
        let model = folder.join("models").join(MODEL);
        if runtime.is_file() && model.is_file() {
            return Ok((runtime, model));
        }
    }

    // Rien à côté de l'exécutable : le portable d'un seul fichier dépose ce
    // qu'il porte, puis se sert dedans.
    #[cfg(feature = "embed-resources")]
    if let Some(folder) = unpacked_resources_folder(app) {
        unpack_embedded_resources(&folder)?;
        let runtime = folder.join(RUNTIME);
        let model = folder.join("models").join(MODEL);
        if runtime.is_file() && model.is_file() {
            return Ok((runtime, model));
        }
    }

    let looked = candidates
        .iter()
        .map(|folder| folder.to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join(", ");
    Err(format!(
        "Stem separation needs {RUNTIME} and models/{MODEL}. Looked in: {looked}"
    ))
}

/// Le calcul s'effectue sans verrou. Le changement de source et la publication
/// des deux fichiers sont un seul geste, sur le clip qui a lancé le calcul.
#[tauri::command]
async fn separate_clip_stems(
    clip_id: i64,
    stem: String,
    app: tauri::AppHandle,
    library_state: State<'_, LibraryState>,
    media_state: State<'_, MediaState>,
    playback_state: State<'_, TimelinePlaybackState>,
    transport_state: State<'_, TimelineTransportState>,
) -> Result<TimelineEdit, String> {
    let (runtime, model) = separation_resources(&app)?;
    let job = {
        let library = library_state
            .lock()
            .map_err(|_| "The library is in an invalid state.".to_owned())?;
        stem_job::StemJob::start(
            &library.connection,
            clip_id,
            media_folder(&media_state, "stems")?,
        )?
    };
    let reporter = app.clone();
    let (job, files) = tauri::async_runtime::spawn_blocking(move || {
        let files = job.render(&runtime, &model, |fraction| {
            let _ = reporter.emit("stems-progress", fraction * 0.99);
        })?;
        Ok::<_, String>((job, files))
    })
    .await
    .map_err(|error| format!("The separation was interrupted: {error}"))??;

    let result = edit_timeline(&library_state, &playback_state, &transport_state, |db| {
        job.commit(db, &media_folder(&media_state, "stems")?, files, &stem)
    })?;
    let _ = app.emit("stems-progress", 1.0);
    Ok(result)
}

/// Cuit un clip : ses effets passent dans un fichier à lui.
///
/// Le verrou de la bibliothèque n'est tenu que pour préparer puis pour ranger.
/// Entre les deux, le rendu tourne seul — il dure des secondes sur un clip
/// court, mais l'interface doit rester vivante, et la lecture aussi.
#[tauri::command]
async fn bake_clip(
    clip_id: i64,
    app: tauri::AppHandle,
    library_state: State<'_, LibraryState>,
    media_state: State<'_, MediaState>,
    playback_state: State<'_, TimelinePlaybackState>,
    transport_state: State<'_, TimelineTransportState>,
) -> Result<TimelineEdit, String> {
    let (job, folder) = {
        let library = library_state
            .lock()
            .map_err(|_| "The library is in an invalid state.".to_owned())?;
        (
            timeline::prepare_bake(&library.connection, clip_id)?,
            media_folder(&media_state, "bakes")?,
        )
    };
    let path = folder.join(format!("clip-{clip_id}-{}.wav", uuid::Uuid::new_v4()));
    let reporter = app.clone();
    let (job, output, waveform) = tauri::async_runtime::spawn_blocking(move || {
        let mut report = |fraction: f64| {
            let _ = reporter.emit("bake-progress", fraction * 0.99);
        };
        let output = audio::render_bake(&job.spec.plan, path, &mut report)?;
        let waveform = analyze_waveform(&output.path)?;
        Ok::<_, String>((job, output, waveform))
    })
    .await
    .map_err(|error| format!("The bake was interrupted: {error}"))??;

    let result = edit_timeline(&library_state, &playback_state, &transport_state, |db| {
        if folder != media_folder(&media_state, "bakes")? {
            return Err("The project changed during BAKE.".to_owned());
        }
        output.verify()?;
        timeline::commit_bake(db, &job, &output.path.to_string_lossy(), Some(&waveform))
    })?;
    output.publish();
    let _ = app.emit("bake-progress", 1.0);
    Ok(result)
}

/// Décuit le clip sans supprimer le WAV : un projet fermé peut encore le lire.
#[tauri::command]
fn unbake_clip(
    clip_id: i64,
    library_state: State<'_, LibraryState>,
    playback_state: State<'_, TimelinePlaybackState>,
    transport_state: State<'_, TimelineTransportState>,
) -> Result<TimelineEdit, String> {
    edit_timeline(&library_state, &playback_state, &transport_state, |db| {
        timeline::unbake_clip(db, clip_id).map(|(snapshot, _)| snapshot)
    })
}

/// Le dossier où écrire un média du projet courant.
fn media_folder(media_state: &State<'_, MediaState>, kind: &str) -> Result<PathBuf, String> {
    let location = media_state
        .lock()
        .map_err(|_| "The media folder is in an invalid state.".to_owned())?;
    media::project_media_folder(&location.root, &location.project.folder(), kind)
}

#[tauri::command]
fn save_project(
    path: String,
    library_state: State<'_, LibraryState>,
    media_state: State<'_, MediaState>,
    playback_state: State<'_, TimelinePlaybackState>,
    transport_state: State<'_, TimelineTransportState>,
) -> Result<(), String> {
    let target = std::path::Path::new(&path);
    let current = media_state
        .lock()
        .map_err(|_| "The media folder is in an invalid state.".to_owned())?
        .project
        .clone();

    // Libérer les décodeurs avant un changement de dossier.
    let project = current.saved_as(target);
    if current.folder() != project.folder() {
        suspend_timeline_audio(&library_state, &playback_state, &transport_state)?;
    }

    let mut library = library_state
        .lock()
        .map_err(|_| "The library is in an invalid state.".to_owned())?;
    // Même ordre de verrous que lors de l'ouverture et de la séparation.
    // Une fois la sauvegarde publiée, le basculement ne doit plus échouer.
    let mut location = media_state
        .lock()
        .map_err(|_| "The media folder is in an invalid state.".to_owned())?;
    if location.project != current {
        return Err("The active project changed. Please try saving again.".to_owned());
    }
    current.save(&mut library.connection, &location.root, &project)?;
    location.project = project;
    Ok(())
}

#[tauri::command]
async fn pack_project(
    folder: String,
    app: tauri::AppHandle,
    library_state: State<'_, LibraryState>,
) -> Result<String, String> {
    let library = Arc::clone(library_state.inner());
    tauri::async_runtime::spawn_blocking(move || {
        let session = {
            let library = library
                .lock()
                .map_err(|_| "The library is in an invalid state.")?;
            project::collect(&library.connection)?
        };
        let path = project::portable::pack(session, Path::new(&folder), |done, total| {
            let _ = app.emit("pack-progress", (done, total));
        })?;
        Ok(path.to_string_lossy().into_owned())
    })
    .await
    .map_err(|error| format!("Packing was interrupted: {error}"))?
}

/// Remplace la session courante par celle d'un fichier de projet.
///
/// Le moteur audio est arrêté avant l'écriture : reconstruire la timeline sous
/// une lecture en cours reviendrait à changer le plan pendant qu'il est joué.
#[tauri::command]
async fn load_project(
    path: String,
    audio_folder: Option<String>,
    library_state: State<'_, LibraryState>,
    media_state: State<'_, MediaState>,
    playback_state: State<'_, TimelinePlaybackState>,
    transport_state: State<'_, TimelineTransportState>,
) -> Result<TimelineSnapshot, String> {
    let source = PathBuf::from(&path);
    let file = tauri::async_runtime::spawn_blocking(move || match audio_folder {
        Some(folder) => project::read_with_audio_folder(&source, Some(Path::new(&folder))),
        None => project::read_from(&source),
    })
    .await
    .map_err(|error| format!("Opening the project was interrupted: {error}"))??;
    replace_timeline_session(
        &library_state,
        &playback_state,
        &transport_state,
        |library| {
            let mut location = media_state
                .lock()
                .map_err(|_| "The media folder is in an invalid state.".to_owned())?;
            let snapshot = project::apply(&mut library.connection, &file)?;
            location.project = file.media_location(Path::new(&path));
            Ok(snapshot)
        },
    )
}

#[tauri::command]
fn timeline_snapshot(state: State<'_, LibraryState>) -> Result<TimelineSnapshot, String> {
    with_timeline(&state, |connection| timeline::snapshot(connection))
}

#[tauri::command]
fn add_timeline_clip(
    library_track_id: i64,
    anchor_beat: Option<f64>,
    lane: Option<i64>,
    insertion: Option<timeline::TimelineInsertion>,
    library_state: State<'_, LibraryState>,
    playback_state: State<'_, TimelinePlaybackState>,
    transport_state: State<'_, TimelineTransportState>,
) -> Result<TimelineEdit, String> {
    edit_timeline(
        &library_state,
        &playback_state,
        &transport_state,
        |connection| {
            if let Some(insertion) = insertion {
                timeline::insert_clip(
                    connection,
                    library_track_id,
                    insertion.clip_id,
                    insertion.position,
                )
            } else {
                timeline::add_clip(connection, library_track_id, anchor_beat, lane)
            }
        },
    )
}

#[tauri::command]
fn set_track_tempo_matching(
    id: i64,
    enabled: bool,
    library_state: State<'_, LibraryState>,
    playback_state: State<'_, TimelinePlaybackState>,
    transport_state: State<'_, TimelineTransportState>,
) -> Result<TimelineEdit, String> {
    edit_timeline(
        &library_state,
        &playback_state,
        &transport_state,
        |connection| timeline::set_track_tempo_matching(connection, id, enabled),
    )
}

#[tauri::command]
fn move_timeline_clip(
    clip_id: i64,
    anchor_beat: f64,
    lane: i64,
    library_state: State<'_, LibraryState>,
    playback_state: State<'_, TimelinePlaybackState>,
    transport_state: State<'_, TimelineTransportState>,
) -> Result<TimelineEdit, String> {
    edit_timeline(
        &library_state,
        &playback_state,
        &transport_state,
        |connection| timeline::move_clip(connection, clip_id, anchor_beat, lane),
    )
}

#[tauri::command]
fn trim_timeline_clip(
    clip_id: i64,
    trim_start_beats: f64,
    trim_end_beats: f64,
    library_state: State<'_, LibraryState>,
    playback_state: State<'_, TimelinePlaybackState>,
    transport_state: State<'_, TimelineTransportState>,
) -> Result<TimelineEdit, String> {
    edit_timeline(
        &library_state,
        &playback_state,
        &transport_state,
        |connection| timeline::set_clip_trim(connection, clip_id, trim_start_beats, trim_end_beats),
    )
}

/// Le tempo visé à l'ancre de ce clip. `None` lui rend la vitesse de son
/// morceau. Voir `timeline::set_clip_tempo_target` : ceci ne touche jamais la
/// bibliothèque.
#[tauri::command]
fn set_timeline_clip_tempo_target(
    clip_id: i64,
    target_bpm: Option<f64>,
    library_state: State<'_, LibraryState>,
    playback_state: State<'_, TimelinePlaybackState>,
    transport_state: State<'_, TimelineTransportState>,
) -> Result<TimelineEdit, String> {
    edit_timeline(
        &library_state,
        &playback_state,
        &transport_state,
        |connection| timeline::set_clip_tempo_target(connection, clip_id, target_bpm),
    )
}

#[tauri::command]
fn move_timeline_tempo_point(
    clip_id: i64,
    tempo_anchor_beat: f64,
    library_state: State<'_, LibraryState>,
    playback_state: State<'_, TimelinePlaybackState>,
    transport_state: State<'_, TimelineTransportState>,
) -> Result<TimelineEdit, String> {
    edit_timeline(
        &library_state,
        &playback_state,
        &transport_state,
        |connection| timeline::move_tempo_point(connection, clip_id, tempo_anchor_beat),
    )
}

#[tauri::command]
fn remove_timeline_clip(
    clip_id: i64,
    library_state: State<'_, LibraryState>,
    playback_state: State<'_, TimelinePlaybackState>,
    transport_state: State<'_, TimelineTransportState>,
) -> Result<TimelineEdit, String> {
    edit_timeline(&library_state, &playback_state, &transport_state, |db| {
        timeline::remove_clip(db, clip_id)
    })
}

/// No queue rebuild for these atomic controls. Acquire both locks before
/// writing so a lock failure cannot turn a committed change into an IPC error.
fn edit_mix_control(
    library: &Mutex<LibraryStore>,
    playback: &Mutex<TimelinePlaybackEngine>,
    edit: impl FnOnce(&rusqlite::Connection) -> Result<TimelineSnapshot, String>,
    apply: impl FnOnce(&TimelinePlaybackEngine, &TimelineSnapshot),
) -> Result<TimelineEdit, String> {
    let library = library
        .lock()
        .map_err(|_| "The library is in an invalid state.".to_owned())?;
    let playback = playback
        .lock()
        .map_err(|_| "The timeline audio engine is in an invalid state.".to_owned())?;
    let snapshot = edit(&library.connection)?;
    apply(&playback, &snapshot);
    Ok(TimelineEdit::committed(snapshot))
}

#[tauri::command]
fn set_timeline_lane_muted(
    lane: i64,
    is_muted: bool,
    library_state: State<'_, LibraryState>,
    playback_state: State<'_, TimelinePlaybackState>,
) -> Result<TimelineEdit, String> {
    edit_mix_control(
        &library_state,
        &playback_state,
        |connection| timeline::set_lane_muted(connection, lane, is_muted),
        |player, snapshot| player.set_audible_lane_mask(timeline::audible_lane_mask(snapshot)),
    )
}

/// Quelles pistes tiennent le bouton d'un effet enfoncé, un bit par piste.
///
/// Rien n'est écrit en base : c'est un geste joué, pas un réglage. Il passe
/// donc directement au moteur par un atomique, sans reconstruire le plan —
/// autrement l'appui arriverait trop tard pour tomber sur le temps.
///
/// L'effet est un paramètre plutôt qu'une commande par effet : le geste est le
/// même, et le jour du delay et du bitcrush cette frontière compterait seize
/// commandes au lieu de quatre.
#[tauri::command]
fn set_timeline_effect_keys(
    effect: PlayedEffect,
    keys: u8,
    playback_state: State<'_, TimelinePlaybackState>,
) -> Result<(), String> {
    let engine = playback_state
        .lock()
        .map_err(|_| "The timeline audio engine is in an invalid state.".to_owned())?;
    match effect {
        PlayedEffect::Reverb => engine.set_reverb_keys(keys),
        PlayedEffect::Flanger => engine.set_flanger_keys(keys),
        PlayedEffect::Bitcrush => engine.set_bitcrush_keys(keys),
        PlayedEffect::Delay => engine.set_delay_keys(keys),
    }
    Ok(())
}

/// Quelles pistes ont la gomme tenue au-dessus d'elles, un bit par piste.
///
/// La gomme n'écrit dans la base qu'au relâchement — c'est un balayage, et sa
/// longueur n'est connue qu'à la fin. Le plan en cours porte donc encore la
/// passe qu'on retire, et ce masque la fait taire pendant le geste : sinon on
/// entend la reverb continuer sous la gomme, et l'on ne sait ce qu'on a effacé
/// qu'après avoir levé le doigt.
#[tauri::command]
fn set_timeline_effect_erase(
    lanes: u8,
    playback_state: State<'_, TimelinePlaybackState>,
) -> Result<(), String> {
    playback_state
        .lock()
        .map_err(|_| "The timeline audio engine is in an invalid state.".to_owned())?
        .set_effect_erase(lanes);
    Ok(())
}

/// Le défilement rapide vers l'avant, tenu au bouton.
///
/// Écrit une passe d'effet jouée à la main, entre deux beats.
///
/// Appelée au **relâchement** du bouton : le geste est fini, on connaît ses deux
/// bouts. Contrairement au masque tenu, ceci est une édition — elle s'écrit en
/// base, elle s'annule, et elle apparaît sur la timeline.
#[tauri::command]
fn write_timeline_effect_span(
    effect: PlayedEffect,
    lane: i64,
    start_beat: f64,
    end_beat: f64,
    library_state: State<'_, LibraryState>,
    playback_state: State<'_, TimelinePlaybackState>,
    transport_state: State<'_, TimelineTransportState>,
) -> Result<TimelineEdit, String> {
    edit_timeline(
        &library_state,
        &playback_state,
        &transport_state,
        |connection| timeline::write_effect_span(connection, effect, lane, start_beat, end_beat),
    )
}

/// Efface l'automation d'un effet — ou de tous — sur une plage.
///
/// `effect` absent emporte tout : c'est la gomme de l'écran des effets, un seul
/// geste, donc une seule édition et un seul `Ctrl+Z`. Un clic droit sur une
/// région, lui, nomme l'effet de cette région.
#[tauri::command]
fn clear_timeline_effect_range(
    effect: Option<PlayedEffect>,
    lane: i64,
    start_beat: f64,
    end_beat: f64,
    library_state: State<'_, LibraryState>,
    playback_state: State<'_, TimelinePlaybackState>,
    transport_state: State<'_, TimelineTransportState>,
) -> Result<TimelineEdit, String> {
    edit_timeline(
        &library_state,
        &playback_state,
        &transport_state,
        |connection| timeline::clear_effect_range(connection, effect, lane, start_beat, end_beat),
    )
}

#[tauri::command]
fn set_timeline_limiter_enabled(
    limiter_enabled: bool,
    library_state: State<'_, LibraryState>,
    playback_state: State<'_, TimelinePlaybackState>,
) -> Result<TimelineEdit, String> {
    edit_mix_control(
        &library_state,
        &playback_state,
        |connection| timeline::set_limiter_enabled(connection, limiter_enabled),
        |player, snapshot| player.set_limiter_enabled(snapshot.limiter_enabled),
    )
}

#[tauri::command]
fn set_timeline_compressor_enabled(
    compressor_enabled: bool,
    library_state: State<'_, LibraryState>,
    playback_state: State<'_, TimelinePlaybackState>,
) -> Result<TimelineEdit, String> {
    edit_mix_control(
        &library_state,
        &playback_state,
        |connection| timeline::set_compressor_enabled(connection, compressor_enabled),
        |player, snapshot| player.set_compressor_enabled(snapshot.compressor_enabled),
    )
}

/// Naming the key changes which clip is heard, so unlike the master switches
/// it rebuilds the playback plan rather than flipping an atomic.
#[tauri::command]
fn set_timeline_sidechain_role(
    clip_id: i64,
    role: timeline::SidechainRole,
    library_state: State<'_, LibraryState>,
    playback_state: State<'_, TimelinePlaybackState>,
    transport_state: State<'_, TimelineTransportState>,
) -> Result<TimelineEdit, String> {
    edit_timeline(
        &library_state,
        &playback_state,
        &transport_state,
        |connection| timeline::set_sidechain_role(connection, clip_id, role),
    )
}

#[tauri::command]
fn set_timeline_lane_solo(
    lane: i64,
    is_solo: bool,
    library_state: State<'_, LibraryState>,
    playback_state: State<'_, TimelinePlaybackState>,
) -> Result<TimelineEdit, String> {
    edit_mix_control(
        &library_state,
        &playback_state,
        |connection| timeline::set_lane_solo(connection, lane, is_solo),
        |player, snapshot| player.set_audible_lane_mask(timeline::audible_lane_mask(snapshot)),
    )
}

#[tauri::command]
fn add_timeline_volume_node(
    lane: i64,
    beat: f64,
    library_state: State<'_, LibraryState>,
    playback_state: State<'_, TimelinePlaybackState>,
    transport_state: State<'_, TimelineTransportState>,
) -> Result<TimelineEdit, String> {
    edit_timeline(
        &library_state,
        &playback_state,
        &transport_state,
        |connection| timeline::add_volume_node(connection, lane, beat),
    )
}

#[tauri::command]
fn move_timeline_volume_node(
    node_id: i64,
    beat: f64,
    gain_db: Option<f64>,
    library_state: State<'_, LibraryState>,
    playback_state: State<'_, TimelinePlaybackState>,
    transport_state: State<'_, TimelineTransportState>,
) -> Result<TimelineEdit, String> {
    edit_timeline(
        &library_state,
        &playback_state,
        &transport_state,
        |connection| timeline::move_volume_node(connection, node_id, beat, gain_db),
    )
}

#[tauri::command]
fn delete_timeline_volume_node(
    node_id: i64,
    library_state: State<'_, LibraryState>,
    playback_state: State<'_, TimelinePlaybackState>,
    transport_state: State<'_, TimelineTransportState>,
) -> Result<TimelineEdit, String> {
    edit_timeline(
        &library_state,
        &playback_state,
        &transport_state,
        |connection| timeline::delete_volume_node(connection, node_id),
    )
}

/// Écrit une forme d'automation d'un seul trait.
///
/// Les nœuds arrivent calculés par l'interface : la géométrie d'une forme est
/// la même des deux côtés, et la dupliquer en Rust ferait diverger ce qu'on
/// voit de ce qu'on entend. Le serveur borne et valide, il ne redessine pas.
// Même raison que `draw_timeline_filter_bubble` : six paramètres de domaine,
// sous la limite, plus les trois états gérés que Tauri injecte. Ce sont ces
// derniers qui font passer le compte à neuf.
#[allow(clippy::too_many_arguments)]
#[tauri::command]
fn draw_timeline_volume_shape(
    lane: i64,
    start_beat: f64,
    end_beat: f64,
    nodes: Vec<(f64, f64)>,
    shape: String,
    period: f64,
    library_state: State<'_, LibraryState>,
    playback_state: State<'_, TimelinePlaybackState>,
    transport_state: State<'_, TimelineTransportState>,
) -> Result<TimelineEdit, String> {
    edit_timeline(
        &library_state,
        &playback_state,
        &transport_state,
        |connection| {
            timeline::draw_volume_shape(
                connection, lane, start_beat, end_beat, &nodes, &shape, period,
            )
        },
    )
}

// Même raison que `draw_timeline_filter_bubble`.
#[allow(clippy::too_many_arguments)]
#[tauri::command]
fn draw_timeline_pan_shape(
    lane: i64,
    start_beat: f64,
    end_beat: f64,
    nodes: Vec<(f64, f64)>,
    shape: String,
    period: f64,
    library_state: State<'_, LibraryState>,
    playback_state: State<'_, TimelinePlaybackState>,
    transport_state: State<'_, TimelineTransportState>,
) -> Result<TimelineEdit, String> {
    edit_timeline(
        &library_state,
        &playback_state,
        &transport_state,
        |connection| {
            timeline::draw_pan_shape(
                connection, lane, start_beat, end_beat, &nodes, &shape, period,
            )
        },
    )
}

#[tauri::command]
fn draw_timeline_filter_stroke(
    lane: i64,
    nodes: Vec<(f64, f64)>,
    library_state: State<'_, LibraryState>,
    playback_state: State<'_, TimelinePlaybackState>,
    transport_state: State<'_, TimelineTransportState>,
) -> Result<TimelineEdit, String> {
    edit_timeline(
        &library_state,
        &playback_state,
        &transport_state,
        |connection| timeline::draw_filter_stroke(connection, lane, &nodes),
    )
}

#[tauri::command]
fn set_timeline_clip_stem(
    clip_id: i64,
    stem: String,
    library_state: State<'_, LibraryState>,
    playback_state: State<'_, TimelinePlaybackState>,
    transport_state: State<'_, TimelineTransportState>,
) -> Result<TimelineEdit, String> {
    edit_timeline(
        &library_state,
        &playback_state,
        &transport_state,
        |connection| timeline::set_clip_stem(connection, clip_id, &stem),
    )
}

#[tauri::command]
fn add_timeline_pan_node(
    lane: i64,
    beat: f64,
    library_state: State<'_, LibraryState>,
    playback_state: State<'_, TimelinePlaybackState>,
    transport_state: State<'_, TimelineTransportState>,
) -> Result<TimelineEdit, String> {
    edit_timeline(
        &library_state,
        &playback_state,
        &transport_state,
        |connection| timeline::add_pan_node(connection, lane, beat),
    )
}

#[tauri::command]
fn move_timeline_pan_node(
    node_id: i64,
    beat: f64,
    value: f64,
    library_state: State<'_, LibraryState>,
    playback_state: State<'_, TimelinePlaybackState>,
    transport_state: State<'_, TimelineTransportState>,
) -> Result<TimelineEdit, String> {
    edit_timeline(
        &library_state,
        &playback_state,
        &transport_state,
        |connection| timeline::move_pan_node(connection, node_id, beat, value),
    )
}

#[tauri::command]
fn delete_timeline_pan_node(
    node_id: i64,
    library_state: State<'_, LibraryState>,
    playback_state: State<'_, TimelinePlaybackState>,
    transport_state: State<'_, TimelineTransportState>,
) -> Result<TimelineEdit, String> {
    edit_timeline(
        &library_state,
        &playback_state,
        &transport_state,
        |connection| timeline::delete_pan_node(connection, node_id),
    )
}

#[tauri::command]
fn delete_timeline_draw_group(
    group_id: i64,
    library_state: State<'_, LibraryState>,
    playback_state: State<'_, TimelinePlaybackState>,
    transport_state: State<'_, TimelineTransportState>,
) -> Result<TimelineEdit, String> {
    edit_timeline(
        &library_state,
        &playback_state,
        &transport_state,
        |connection| timeline::delete_draw_group(connection, group_id),
    )
}

// A Tauri command receives its parameters flat, alongside the three pieces of
// managed state it needs; grouping them would only hide the IPC signature.
#[allow(clippy::too_many_arguments)]
#[tauri::command]
fn draw_timeline_filter_bubble(
    lane: i64,
    start_beat: f64,
    width_beats: f64,
    value: f64,
    shape: Option<String>,
    replaced_start_beat: Option<f64>,
    replaced_end_beat: Option<f64>,
    library_state: State<'_, LibraryState>,
    playback_state: State<'_, TimelinePlaybackState>,
    transport_state: State<'_, TimelineTransportState>,
) -> Result<TimelineEdit, String> {
    let replaced_range = replaced_start_beat.zip(replaced_end_beat);
    edit_timeline(
        &library_state,
        &playback_state,
        &transport_state,
        |connection| {
            timeline::draw_filter_bubble(
                connection,
                lane,
                start_beat,
                width_beats,
                value,
                shape,
                replaced_range,
            )
        },
    )
}

#[tauri::command]
fn clear_timeline_filter_range(
    lane: i64,
    start_beat: f64,
    end_beat: f64,
    library_state: State<'_, LibraryState>,
    playback_state: State<'_, TimelinePlaybackState>,
    transport_state: State<'_, TimelineTransportState>,
) -> Result<TimelineEdit, String> {
    edit_timeline(
        &library_state,
        &playback_state,
        &transport_state,
        |connection| timeline::clear_filter_range(connection, lane, start_beat, end_beat),
    )
}

#[tauri::command]
fn release_history_media(
    revisions: Vec<String>,
    library_state: State<'_, LibraryState>,
) -> Result<(), String> {
    let mut library = library_state
        .lock()
        .map_err(|_| "The library is in an invalid state.".to_owned())?;
    media_history::release(&mut library.connection, &revisions)
}

#[tauri::command]
fn restore_timeline_snapshot(
    snapshot: TimelineSnapshot,
    library_state: State<'_, LibraryState>,
    playback_state: State<'_, TimelinePlaybackState>,
    transport_state: State<'_, TimelineTransportState>,
) -> Result<TimelineEdit, String> {
    edit_timeline(
        &library_state,
        &playback_state,
        &transport_state,
        |connection| timeline::restore_snapshot(connection, &snapshot),
    )
}

#[tauri::command]
fn save_clip_eq(
    clip_id: i64,
    eq_settings: timeline::ClipEqSettings,
    library_state: State<'_, LibraryState>,
    playback_state: State<'_, TimelinePlaybackState>,
    transport_state: State<'_, TimelineTransportState>,
) -> Result<TimelineEdit<timeline::ClipEqSettings>, String> {
    edit_with_playback(
        &library_state,
        &playback_state,
        &transport_state,
        |connection| timeline::save_clip_eq(connection, clip_id, &eq_settings),
        |_| None,
    )
}

/// Duplique un clip là où la copie ne détruit rien.
///
/// Passe par le rafraîchissement du plan vivant comme une découpe : un clip de
/// plus doit s'entendre sans qu'on arrête la lecture.
/// Règle de combien une boucle déborde de son motif.
#[tauri::command]
fn set_timeline_clip_loop_extent(
    clip_id: i64,
    lead_beats: f64,
    tail_beats: f64,
    library_state: State<'_, LibraryState>,
    playback_state: State<'_, TimelinePlaybackState>,
    transport_state: State<'_, TimelineTransportState>,
) -> Result<TimelineEdit, String> {
    edit_timeline(
        &library_state,
        &playback_state,
        &transport_state,
        |connection| timeline::set_clip_loop_extent(connection, clip_id, lead_beats, tail_beats),
    )
}

/// Rend un clip bouclable, ou lui retire cette propriété.
///
/// Le plan vivant est reconstruit parce que la boucle s'y déplie en clips de
/// rendu : allumer l'état ne change rien à ce qu'on entend tant qu'aucune
/// poignée n'a été tirée, mais éteindre en pleine boucle doit faire taire les
/// tours sur-le-champ.
#[tauri::command]
fn set_timeline_clip_looping(
    clip_id: i64,
    looping: bool,
    library_state: State<'_, LibraryState>,
    playback_state: State<'_, TimelinePlaybackState>,
    transport_state: State<'_, TimelineTransportState>,
) -> Result<TimelineEdit, String> {
    edit_timeline(
        &library_state,
        &playback_state,
        &transport_state,
        |connection| timeline::set_clip_looping(connection, clip_id, looping),
    )
}

/// Coupe ou rétablit un clip.
///
/// Passe par le rafraîchissement du plan vivant : couper doit s'entendre sans
/// qu'on arrête la lecture, ce qui est le seul moment où on s'en sert.
#[tauri::command]
fn set_timeline_clip_muted(
    clip_id: i64,
    muted: bool,
    library_state: State<'_, LibraryState>,
    playback_state: State<'_, TimelinePlaybackState>,
    transport_state: State<'_, TimelineTransportState>,
) -> Result<TimelineEdit, String> {
    edit_timeline(
        &library_state,
        &playback_state,
        &transport_state,
        |connection| timeline::set_clip_muted(connection, clip_id, muted),
    )
}

#[tauri::command]
fn duplicate_timeline_clip(
    clip_id: i64,
    library_state: State<'_, LibraryState>,
    playback_state: State<'_, TimelinePlaybackState>,
    transport_state: State<'_, TimelineTransportState>,
) -> Result<TimelineEdit, String> {
    edit_timeline(
        &library_state,
        &playback_state,
        &transport_state,
        |connection| timeline::duplicate_clip(connection, clip_id),
    )
}

#[tauri::command]
fn split_timeline_clip(
    clip_id: i64,
    split_beat: f64,
    library_state: State<'_, LibraryState>,
    playback_state: State<'_, TimelinePlaybackState>,
    transport_state: State<'_, TimelineTransportState>,
) -> Result<TimelineEdit, String> {
    edit_timeline(
        &library_state,
        &playback_state,
        &transport_state,
        |connection| timeline::split_timeline_clip(connection, clip_id, split_beat),
    )
}

#[tauri::command]
fn clear_timeline(
    library_state: State<'_, LibraryState>,
    playback_state: State<'_, TimelinePlaybackState>,
    transport_state: State<'_, TimelineTransportState>,
) -> Result<TimelineEdit, String> {
    edit_timeline(
        &library_state,
        &playback_state,
        &transport_state,
        |connection| timeline::clear_timeline(connection),
    )
}

/// Efface la bibliothèque et la timeline d'un coup.
///
/// Le moteur est arrêté avant, comme au chargement d'un projet : vider la base
/// sous une lecture en cours reviendrait à retirer le plan des mains de ce qui
/// le joue. Les fichiers audio ne sont pas touchés — la bibliothèque les
/// désigne, elle ne les contient pas.
#[tauri::command]
fn clear_library_and_timeline(
    library_state: State<'_, LibraryState>,
    playback_state: State<'_, TimelinePlaybackState>,
    transport_state: State<'_, TimelineTransportState>,
) -> Result<TimelineSnapshot, String> {
    replace_timeline_session(
        &library_state,
        &playback_state,
        &transport_state,
        |library| {
            library.clear_everything()?;
            media_history::clear(&library.connection)?;
            timeline::snapshot(&library.connection)
        },
    )
}

/// A project boundary is not a preview. Exclude Play until both the new
/// session and its empty rack are in place, even for identical render plans.
fn replace_timeline_session(
    library_state: &Mutex<LibraryStore>,
    playback_state: &Mutex<TimelinePlaybackEngine>,
    transport_state: &Mutex<TimelineTransport>,
    replace: impl FnOnce(&mut LibraryStore) -> Result<TimelineSnapshot, String>,
) -> Result<TimelineSnapshot, String> {
    let mut library = library_state
        .lock()
        .map_err(|_| "The library is in an invalid state.".to_owned())?;
    let mut playback = playback_state
        .lock()
        .map_err(|_| "The timeline audio engine is in an invalid state.".to_owned())?;
    let mut transport = transport_state
        .lock()
        .map_err(|_| "The timeline transport is in an invalid state.".to_owned())?;
    let (map, end) = timeline::project_timing(&library.connection)?;
    transport.pause(&map, end)?;
    playback.release_output();
    let snapshot = replace(&mut library)?;
    playback.discard_mix();
    transport.stop_at(0.0, 0.0);
    Ok(snapshot)
}

// Never acquire the library lock while holding the player or transport.
// During playback the plan being heard is authoritative, even if a library
// analysis has completed since it was queued. Paused edits do not rebuild
// the player, so a parked cache is not authoritative.
fn with_playback_timing<T>(
    library: &Mutex<LibraryStore>,
    playback: &Mutex<TimelinePlaybackEngine>,
    transport: &Mutex<TimelineTransport>,
    operation: impl FnOnce(
        &mut TimelinePlaybackEngine,
        &mut TimelineTransport,
        &tempo::TempoMap,
        f64,
    ) -> Result<T, String>,
) -> Result<T, String> {
    let lock_player = || {
        playback
            .lock()
            .map_err(|_| "The timeline audio engine is in an invalid state.".to_owned())
    };
    let mut player = lock_player()?;
    let (map, end) = if let Some(timing) = player.playing_timing() {
        timing
    } else {
        drop(player);
        let store = library
            .lock()
            .map_err(|_| "The library is in an invalid state.".to_owned())?;
        let timing = timeline::project_timing(&store.connection)?;
        player = lock_player()?;
        // A Play may have won while this request waited for the library.
        player.playing_timing().unwrap_or(timing)
    };
    let mut transport = transport
        .lock()
        .map_err(|_| "The timeline transport is in an invalid state.".to_owned())?;
    operation(&mut player, &mut transport, &map, end)
}

/// A rejected transaction returns Err. Once it commits, the UI must receive
/// its snapshot even when the player cannot switch to the new mix.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct TimelineEdit<T = TimelineSnapshot> {
    snapshot: T,
    playback_error: Option<String>,
    transport: Option<TimelineTransportSnapshot>,
}

impl<T> TimelineEdit<T> {
    fn committed(snapshot: T) -> Self {
        Self {
            snapshot,
            playback_error: None,
            transport: None,
        }
    }
}

fn edit_timeline(
    library_state: &Mutex<LibraryStore>,
    playback_state: &Mutex<TimelinePlaybackEngine>,
    transport_state: &Mutex<TimelineTransport>,
    edit: impl FnOnce(&mut rusqlite::Connection) -> Result<TimelineSnapshot, String>,
) -> Result<TimelineEdit, String> {
    edit_with_playback(
        library_state,
        playback_state,
        transport_state,
        edit,
        |snapshot| Some(snapshot),
    )
}

// Only geometry-changing edits need to tell the player about a new end
// or an empty timeline. EQ returns just the confirmed settings.
fn edit_with_playback<T>(
    library_state: &Mutex<LibraryStore>,
    playback_state: &Mutex<TimelinePlaybackEngine>,
    transport_state: &Mutex<TimelineTransport>,
    edit: impl FnOnce(&mut rusqlite::Connection) -> Result<T, String>,
    geometry: impl FnOnce(&T) -> Option<&TimelineSnapshot>,
) -> Result<TimelineEdit<T>, String> {
    // Serialize Play and edits in this order. A callback that reads a sample
    // takes none of these locks. Fail before writing if a lock is poisoned.
    let mut library = library_state
        .lock()
        .map_err(|_| "The library is in an invalid state.".to_owned())?;
    let mut playback = playback_state
        .lock()
        .map_err(|_| "The timeline audio engine is in an invalid state.".to_owned())?;
    let mut transport = transport_state
        .lock()
        .map_err(|_| "The timeline transport is in an invalid state.".to_owned())?;
    let snapshot = edit(&mut library.connection)?;
    let mut result = TimelineEdit::committed(snapshot);
    let timeline = geometry(&result.snapshot);
    if timeline.is_some_and(|s| s.clips.is_empty()) {
        playback.discard_mix();
        result.transport = Some(transport.stop_at(0.0, 0.0));
    } else if let Some(beat) = playback.playing_beat() {
        let previous_end = playback.playing_timing().map_or(beat, |(_, end)| end);
        let plan = timeline::render_plan(&library.connection);
        drop(library);
        let refresh = plan.and_then(|plan| {
            // Let the old queue play until the new plan is ready.
            let Some(current) = playback.playing_beat() else {
                return Ok(transport.stop_at(beat, plan.end_beat));
            };
            let position = playback.replace_playing_mix(&plan, current)?;
            let target = plan.tempo_map.beat_at_seconds(position.as_secs_f64());
            transport.synchronize_audio(target, target < plan.end_beat, plan.end_beat)
        });
        match refresh {
            Ok(state) => result.transport = Some(state),
            Err(error) => {
                playback.discard_mix();
                let end = timeline.map_or(previous_end, |s| {
                    s.clips
                        .iter()
                        .map(|clip| clip.visual_end_beat)
                        .fold(0.0, f64::max)
                });
                result.transport = Some(transport.stop_at(beat, end));
                result.playback_error = Some(format!("Edit applied. Playback stopped: {error}"));
            }
        }
    }
    Ok(result)
}

#[tauri::command]
fn timeline_transport_snapshot(
    app: tauri::AppHandle,
    library_state: State<'_, LibraryState>,
    playback_state: State<'_, TimelinePlaybackState>,
    transport_state: State<'_, TimelineTransportState>,
) -> Result<TimelineTransportSnapshot, String> {
    let (snapshot, warning) = with_playback_timing(
        &library_state,
        &playback_state,
        &transport_state,
        |player, transport, map, end| {
            let (left, right, overload, reduction) = player.meter_levels();
            let snapshot = transport
                .snapshot(map, end)?
                .with_meter(left, right, overload, reduction);
            Ok((snapshot, player.take_playback_warning()))
        },
    )?;
    if let Some(message) = warning {
        let _ = app.emit("timeline-read-warning", message);
    }
    Ok(snapshot)
}

#[tauri::command]
async fn play_timeline(
    library_state: State<'_, LibraryState>,
    audio_state: State<'_, AudioState>,
    playback_state: State<'_, TimelinePlaybackState>,
    transport_state: State<'_, TimelineTransportState>,
) -> Result<TimelineTransportSnapshot, String> {
    let library = Arc::clone(library_state.inner());
    let audio = Arc::clone(audio_state.inner());
    let playback = Arc::clone(playback_state.inner());
    let transport = Arc::clone(transport_state.inner());
    tauri::async_runtime::spawn_blocking(move || {
        // Hand the plan to the player before allowing the next edit. A Play
        // queued on a worker must not reinstall a superseded mix.
        let library = library
            .lock()
            .map_err(|_| "The library is in an invalid state.".to_owned())?;
        let plan = timeline::render_plan(&library.connection)?;
        let mut playback = playback
            .lock()
            .map_err(|_| "The timeline audio engine is in an invalid state.".to_owned())?;
        drop(library);
        let mut transport = transport
            .lock()
            .map_err(|_| "The timeline transport is in an invalid state.".to_owned())?;
        let mut position_beat = transport.position_beat(&plan.tempo_map, plan.end_beat)?;
        if position_beat >= plan.end_beat {
            position_beat = 0.0;
        }
        audio
            .lock()
            .map_err(|_| "The audio engine is in an invalid state.".to_owned())?
            .release_output();
        let target = playback.prepare_and_play(&plan, position_beat)?;
        transport.synchronize_audio(
            plan.tempo_map.beat_at_seconds(target.as_secs_f64()),
            true,
            plan.end_beat,
        )
    })
    .await
    .map_err(|error| format!("Preparing the timeline audio was interrupted: {error}"))?
}

#[tauri::command]
fn pause_timeline(
    library_state: State<'_, LibraryState>,
    playback_state: State<'_, TimelinePlaybackState>,
    transport_state: State<'_, TimelineTransportState>,
) -> Result<TimelineTransportSnapshot, String> {
    with_playback_timing(
        &library_state,
        &playback_state,
        &transport_state,
        |player, transport, map, end| {
            player.pause();
            transport.pause(map, end)
        },
    )
}

#[tauri::command]
fn seek_timeline(
    position_beat: f64,
    library_state: State<'_, LibraryState>,
    playback_state: State<'_, TimelinePlaybackState>,
    transport_state: State<'_, TimelineTransportState>,
) -> Result<TimelineTransportSnapshot, String> {
    with_playback_timing(
        &library_state,
        &playback_state,
        &transport_state,
        |player, transport, map, end| {
            player.seek_if_current(position_beat, map, end)?;
            transport.seek(position_beat, end)
        },
    )
}

/// Ce qu'un tap corrigé propose. L'utilisateur reste maître de l'appliquer :
/// la commande ne persiste rien, elle répond.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct TempoSuggestion {
    bpm: f64,
    first_beat_ms: u64,
    confidence: f64,
}

/// Aligns the downbeat chosen by the user to the nearest beat of a refined
/// rigid grid. The grid origin may be any beat reported by the model: shifting
/// it by a whole number of beats produces the same beat lattice.
///
/// Crucially, the returned point keeps the user's bar phase. The model supplies
/// timing precision, not the musical decision of which beat should be called 1.
fn snap_manual_downbeat(requested_ms: u64, bpm: f64, analyzed_grid_origin_ms: u64) -> u64 {
    if !bpm.is_finite() || bpm <= 0.0 {
        return requested_ms;
    }

    let period_ms = 60_000.0 / bpm;
    let origin_ms = analyzed_grid_origin_ms as f64;
    let beats = ((requested_ms as f64 - origin_ms) / period_ms).round();
    let snapped_ms = origin_ms + beats * period_ms;
    if !snapped_ms.is_finite() || snapped_ms < 0.0 {
        return requested_ms;
    }

    snapped_ms.round() as u64
}

/// Recale un tempo tapé sur celui que portent réellement les kicks.
///
/// Le verrou de la bibliothèque n'est tenu que le temps de lire le chemin :
/// décoder le MP3 prend des secondes, et l'interface doit rester vivante.
#[tauri::command]
async fn refine_tapped_tempo(
    id: i64,
    tapped_bpm: f64,
    anchor_ms: u64,
    app: tauri::AppHandle,
    library_state: State<'_, LibraryState>,
) -> Result<TempoSuggestion, String> {
    if !tapped_bpm.is_finite() || tapped_bpm <= 0.0 {
        return Err(
            "Tap at least four consecutive bar ones before snapping to the beat.".to_owned(),
        );
    }

    let shared = Arc::clone(library_state.inner());
    let (path, ticket) = {
        let library = shared
            .lock()
            .map_err(|_| "The library is in an invalid state.")?;
        (
            library.track_path(id)?,
            jobs::Ticket::start(&library.connection, "snap", id)?,
        )
    };
    let models = beat_analysis_resources(&app)?;
    tauri::async_runtime::spawn_blocking(move || {
        let path = Path::new(&path);
        let stamp = jobs::SourceStamp::read(path)?;
        let analysis = analyze_audio_near(path, tapped_bpm, &models)?;
        let library = shared
            .lock()
            .map_err(|_| "The library is in an invalid state.")?;
        if !ticket.take(&library.connection)? || !stamp.matches(path) {
            return Err("The track changed during Snap. Please try again.".to_owned());
        }
        let first_beat_ms = snap_manual_downbeat(anchor_ms, analysis.bpm, analysis.first_beat_ms);
        Ok(TempoSuggestion {
            bpm: analysis.bpm,
            first_beat_ms,
            confidence: analysis.confidence,
        })
    })
    .await
    .map_err(|error| format!("Snapping to the kicks was interrupted: {error}"))?
}

#[tauri::command]
async fn analyze_library_tracks(
    ids: Vec<i64>,
    request_id: String,
    app: tauri::AppHandle,
    library_state: State<'_, LibraryState>,
    analysis_state: State<'_, AnalysisState>,
) -> Result<AnalysisBatchResult, String> {
    let worker = Arc::clone(analysis_state.inner());
    let library = Arc::clone(library_state.inner());
    let targets = library
        .lock()
        .map_err(|_| "The library is in an invalid state.")?
        .analysis_targets(&ids)?;
    tauri::async_runtime::spawn_blocking(move || {
        let models = beat_analysis_resources(&app)?;
        run_analysis_batch(&library, &worker, targets, &models, &app, &request_id)
    })
    .await
    .map_err(|error| format!("The BPM analysis was interrupted: {error}"))?
}

#[tauri::command]
async fn backfill_library_waveforms(
    library_state: State<'_, LibraryState>,
    analysis_state: State<'_, AnalysisState>,
) -> Result<usize, String> {
    let worker = Arc::clone(analysis_state.inner());
    let library = Arc::clone(library_state.inner());
    let targets = library
        .lock()
        .map_err(|_| "The library is in an invalid state.")?
        .library_waveform_targets()?;
    tauri::async_runtime::spawn_blocking(move || {
        let mut saved_count = 0;
        for target in targets {
            let slot = worker.lock().unwrap_or_else(|e| e.into_inner());
            if !pending_track_job(&library, &target)? {
                continue;
            }
            let Ok(source) = jobs::SourceStamp::read(&target.file_path) else {
                continue;
            };
            let Ok(waveform) = analyze_waveform(&target.file_path) else {
                continue;
            };
            drop(slot);
            if library
                .lock()
                .map_err(|_| "The library is in an invalid state.")?
                .finish_waveform(&target, &source, &waveform)?
            {
                saved_count += 1;
            }
        }
        Ok(saved_count)
    })
    .await
    .map_err(|error| format!("Preparing the waveforms was interrupted: {error}"))?
}

fn pending_track_job(
    library: &LibraryState,
    target: &library::AnalysisTarget,
) -> Result<bool, String> {
    let store = library
        .lock()
        .map_err(|_| "The library is in an invalid state.")?;
    target.ticket.current(&store.connection)
}

#[derive(Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct AnalysisProgress {
    request_id: String,
    track: LibraryTrack,
    done: usize,
    total: usize,
}

fn run_analysis_batch(
    library_state: &LibraryState,
    worker: &AnalysisState,
    targets: Vec<library::AnalysisTarget>,
    models: &BeatModelPaths,
    reporter: &tauri::AppHandle,
    request_id: &str,
) -> Result<AnalysisBatchResult, String> {
    let total = targets.len();
    let mut analyzer = BatchAnalyzer::new(models);
    let mut analyzed_count = 0;
    let mut failed_count = 0;
    for (index, target) in targets.into_iter().enumerate() {
        let slot = worker.lock().unwrap_or_else(|e| e.into_inner());
        if !pending_track_job(library_state, &target)? {
            continue;
        }
        let source = jobs::SourceStamp::read(&target.file_path);
        let result = source
            .as_ref()
            .map_err(Clone::clone)
            .and_then(|_| analyzer.analyze(&target.file_path, None));
        drop(slot);
        let mut library = library_state
            .lock()
            .map_err(|_| "The library is in an invalid state.")?;
        match library.finish_analysis(&target, source.as_ref().ok(), result)? {
            Some(true) => analyzed_count += 1,
            Some(false) => failed_count += 1,
            None => continue,
        }
        let track = library.track(target.id)?;
        drop(library);
        if let Some(track) = track {
            let _ = reporter.emit(
                "analysis-track",
                AnalysisProgress {
                    request_id: request_id.to_owned(),
                    track,
                    done: index + 1,
                    total,
                },
            );
        }
    }
    let tracks = library_state
        .lock()
        .map_err(|_| "The library is in an invalid state.")?
        .list_tracks()?;
    Ok(AnalysisBatchResult {
        tracks,
        analyzed_count,
        failed_count,
        skipped_count: total - analyzed_count - failed_count,
    })
}

/// The bundle identifiers this application shipped under before it became
/// MixCanvas, newest first.
///
/// Two renames, deux dossiers de données possibles. Chercher le plus récent
/// d'abord : une installation passée par les trois porte les deux anciens
/// dossiers, et c'est celui de MixCanvas qui contient le travail à jour.
const LEGACY_IDENTIFIERS: [&str; 2] = ["ca.beatforge.app", "ca.ezdj.app"];

/// The database, plus the write-ahead log and shared-memory index that belong
/// to it. Carrying the database alone would silently drop every transaction the
/// last session had not yet checkpointed — on a working library that is most of
/// an evening's edits.
const DATABASE_FILES: [&str; 3] = [
    "library.sqlite3-wal",
    "library.sqlite3-shm",
    "library.sqlite3",
];

/// Brings a library left behind by the previous bundle identifier into the
/// current data directory.
///
/// Tauri derives the data directory from the identifier, so renaming the
/// application points it at an empty folder: an existing installation would
/// start up looking as though the whole library had been lost.
///
/// The copy runs only when the current folder holds no database of its own, so
/// it can never overwrite work, and the old folder is left untouched, so a
/// failure costs nothing. The database itself is copied last: it is what the
/// guard above tests, so an interrupted copy simply leaves the move to be
/// retried on the next launch rather than exposing a database without its log.
///
/// This can go once no installation predates the rename.
fn adopt_legacy_library(data_directory: &Path, database_path: &Path) -> io::Result<()> {
    if database_path.exists() {
        return Ok(());
    }
    let Some(target_directory) = database_path.parent() else {
        return Ok(());
    };

    // Seulement dans les données applicatives, jamais à côté de l'exécutable.
    //
    // Cette reprise vise une **installation** qui a survécu au changement de
    // nom du programme, et son unique garde était « pas de base à l'arrivée ».
    // Or un dossier portable neuf remplit toujours cette condition : la
    // migration ne s'exécutait donc pas une fois, mais à chaque fois qu'on
    // posait l'exécutable ailleurs, et elle y ressuscitait une bibliothèque
    // qu'on croyait avoir laissée derrière. Copier le programme dans un
    // dossier vide doit donner une bibliothèque vide — c'est toute la
    // promesse du portable, et c'était exactement ce qu'elle ne tenait pas.
    if target_directory != data_directory.join(media::MEDIA_ROOT_NAME) {
        return Ok(());
    }

    // Les endroits où une bibliothèque a pu être écrite, du plus récent au plus
    // ancien : le dossier de données de la version courante — celui d'où l'on
    // vient de déménager — puis ceux des deux noms précédents du programme.
    let mut candidates = vec![data_directory.to_path_buf()];
    if let Some(parent) = data_directory.parent() {
        candidates.extend(LEGACY_IDENTIFIERS.iter().map(|id| parent.join(id)));
    }

    for legacy_directory in candidates {
        if legacy_directory == target_directory
            || !legacy_directory.join("library.sqlite3").is_file()
        {
            continue;
        }
        for name in DATABASE_FILES {
            let source = legacy_directory.join(name);
            if source.is_file() {
                fs::copy(&source, target_directory.join(name))?;
            }
        }
        // Le premier trouvé gagne : c'est le plus récent.
        return Ok(());
    }
    Ok(())
}

/// Où déballer ce que l'exécutable porte en lui.
///
/// Le même dossier que tout le reste — à côté du programme —, et non les
/// données applicatives : un portable dont trente-cinq mégaoctets de modèles
/// dorment dans un répertoire caché n'est pas portable, et personne ne sait
/// quoi effacer pour repartir à neuf.
#[cfg(feature = "embed-resources")]
fn unpacked_resources_folder(app: &tauri::AppHandle) -> Option<PathBuf> {
    let data = app.path().app_data_dir().ok()?;
    let beside = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_path_buf));
    Some(media::media_root(beside.as_deref(), &data).join("resources"))
}

/// Comment WebView2 doit peindre l'interface.
///
/// Le scintillement du zoom venait de la composition matérielle de WebView2 —
/// pas de notre mise en page. La preuve tient en deux essais : une approche
/// tout en transformations, censée être la plus douce pour le GPU, l'a
/// **aggravée**; couper le GPU l'a fait disparaître. On ne « répare » pas ça
/// depuis ici : c'est le compositeur de Chromium sur un pilote donné.
///
/// Le choix est donc **à l'exécution**, pas à la compilation. Une feature de
/// compilation obligerait à livrer deux exécutables, ou à parier pour tous les
/// utilisateurs à partir d'une seule machine. Un seul binaire qui s'ajuste
/// permet de comparer sans reconstruire.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RenderMode {
    /// Tout en logiciel. Correct sur n'importe quel pilote, et l'interface est
    /// du DOM en deux dimensions — le vrai travail (décodage, analyse, DSP)
    /// est en Rust et n'y touche pas.
    ///
    /// Ce fut le défaut de juillet 2026 à la 1.6, parce que le compositeur
    /// matériel de WebView2 déchirait l'image pendant un zoom sur certains
    /// pilotes. C'est la porte de sortie si cela réapparaît : `--no-gpu`.
    Software,
    /// Rastérisation matérielle, composition logicielle. L'entre-deux qui
    /// corrige le plus souvent cette famille d'artefacts sans rendre la carte
    /// inutile; à essayer avant de conclure que le GPU est perdu.
    Hybrid,
    /// Accélération complète. **Le défaut depuis la 1.6.**
    ///
    /// Le zoom d'un long mix laisse une image blanche en rendu logiciel, le
    /// temps que le processeur repeigne une surface que rien ne l'aide à
    /// couvrir. Mesuré à l'usage sur une session d'une heure : nettement mieux
    /// avec le GPU, et sans le déchirement qui avait fait fuir l'accélération
    /// en juillet. Le compromis a changé de sens; les deux autres modes
    /// restent à un drapeau de distance.
    Hardware,
}

/// Le mode demandé sur la ligne de commande.
///
/// Le dernier argument reconnu l'emporte, comme partout ailleurs : un raccourci
/// qu'on modifie en ajoutant un mot à la fin doit faire ce qu'il annonce.
fn render_mode_from_args<I, S>(arguments: I) -> RenderMode
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let mut mode = RenderMode::Hardware;
    for argument in arguments {
        match argument.as_ref() {
            "--gpu" => mode = RenderMode::Hardware,
            "--gpu-safe" => mode = RenderMode::Hybrid,
            "--no-gpu" => mode = RenderMode::Software,
            _ => {}
        }
    }
    mode
}

/// Ce que ce mode ajoute aux arguments de navigateur de WebView2.
fn browser_arguments_for(mode: RenderMode) -> &'static str {
    match mode {
        RenderMode::Software => "--disable-gpu",
        RenderMode::Hybrid => "--disable-gpu-compositing",
        RenderMode::Hardware => "",
    }
}

/// Fusionne un drapeau dans ce que l'environnement demandait déjà.
///
/// Une variable posée par l'utilisateur avant le lancement est respectée : on
/// ajoute, on ne remplace pas, et on n'ajoute pas deux fois.
fn merge_browser_arguments(existing: &str, flag: &str) -> String {
    if flag.is_empty() {
        return existing.trim().to_owned();
    }
    if existing
        .split_ascii_whitespace()
        .any(|argument| argument == flag)
    {
        return existing.trim().to_owned();
    }
    if existing.trim().is_empty() {
        flag.to_owned()
    } else {
        format!("{} {flag}", existing.trim())
    }
}

/// Applique le mode de rendu avant que le moindre WebView existe.
#[cfg(target_os = "windows")]
fn apply_render_mode(mode: RenderMode) {
    const KEY: &str = "WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS";
    let merged = merge_browser_arguments(
        &std::env::var(KEY).unwrap_or_default(),
        browser_arguments_for(mode),
    );
    if merged.is_empty() {
        return;
    }
    // SAFETY: `run` appelle ceci avant `tauri::Builder`, donc avant que
    // MixCanvas ou WebView2 ne démarre le moindre thread.
    unsafe { std::env::set_var(KEY, merged) };
}

#[cfg(not(target_os = "windows"))]
fn apply_render_mode(_mode: RenderMode) {}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    apply_render_mode(render_mode_from_args(std::env::args().skip(1)));

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        // L'historique meurt avec la fenêtre. Après libération de ses lignes,
        // seuls les WAV du brouillon courant peuvent être candidats au ménage.
        .on_window_event(|window, event| {
            if !matches!(event, tauri::WindowEvent::Destroyed) {
                return;
            }
            let app = window.app_handle();
            let (Some(library), Some(media)) = (
                app.try_state::<LibraryState>(),
                app.try_state::<MediaState>(),
            ) else {
                return;
            };
            let Ok(library) = library.lock() else { return };
            let Ok(media) = media.lock() else { return };
            let _ = library
                .connection
                .execute_batch("DELETE FROM removed_clip_stems; DELETE FROM removed_clip_bakes;");
            if media_history::clear(&library.connection).is_ok() {
                let _ = media::sweep_orphans(&library.connection, &media.root, &media.project);
            }
        })
        .manage(Arc::new(Mutex::new(PreviewEngine::default())))
        .manage(Arc::new(Mutex::new(TimelineTransport::default())))
        .manage(Arc::new(Mutex::new(TimelinePlaybackEngine::default())))
        .manage(Arc::new(Mutex::new(())))
        .setup(|app| {
            let data_directory = app.path().app_data_dir().map_err(|error| {
                io::Error::other(format!("The data folder cannot be reached: {error}"))
            })?;
            fs::create_dir_all(&data_directory)?;

            // **Tout** ce que le programme écrit vit dans un seul dossier, à
            // côté de l'exécutable : la base, les ressources déballées, les
            // stems et les cuissons. Un portable qui cache sa base dans les
            // données applicatives n'est pas portable — on l'emporte sans sa
            // bibliothèque, et on ne sait pas quoi effacer pour repartir à
            // neuf. Le repli sur les données applicatives reste, pour un
            // exécutable posé là où il n'a pas le droit d'écrire.
            let beside = std::env::current_exe()
                .ok()
                .and_then(|exe| exe.parent().map(std::path::Path::to_path_buf));
            let root = media::media_root(beside.as_deref(), &data_directory);
            fs::create_dir_all(&root)?;

            let database_path = root.join("library.sqlite3");
            adopt_legacy_library(&data_directory, &database_path)?;
            let library = LibraryStore::open(&database_path).map_err(io::Error::other)?;
            app.manage(Arc::new(Mutex::new(library)));

            app.manage(Arc::new(Mutex::new(MediaLocation {
                root,
                project: media::MediaProject::draft(),
            })));

            // L'inspecteur, seulement s'il est demandé.
            //
            // Mesurer le rendu demande de le mesurer **sur la machine qui
            // rame** : une build de debug n'a pas les mêmes coûts, et un banc
            // d'essai écrit ailleurs m'a déjà induit en erreur. Ouvert à la
            // demande plutôt que par un raccourci clavier, pour que ce soit
            // reproductible et que ça ne surprenne personne.
            if std::env::args()
                .skip(1)
                .any(|argument| argument == "--devtools")
                && let Some(window) = app.get_webview_window("main")
            {
                window.open_devtools();
            }

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            load_preview,
            play_preview,
            pause_preview,
            stop_preview,
            seek_preview,
            set_preview_speed,
            preview_snapshot,
            list_library_tracks,
            read_app_preferences,
            write_app_preference,
            import_library_paths,
            remove_library_track,
            update_track_beatgrid,
            shift_track_downbeat,
            refine_tapped_tempo,
            analyze_library_tracks,
            backfill_library_waveforms,
            bounce_mix,
            save_project,
            pack_project,
            load_project,
            timeline_snapshot,
            add_timeline_clip,
            move_timeline_clip,
            trim_timeline_clip,
            move_timeline_tempo_point,
            set_timeline_clip_tempo_target,
            set_track_tempo_matching,
            set_timeline_effect_keys,
            set_timeline_effect_erase,
            write_timeline_effect_span,
            clear_timeline_effect_range,
            remove_timeline_clip,
            set_timeline_lane_muted,
            set_timeline_lane_solo,
            set_timeline_limiter_enabled,
            set_timeline_compressor_enabled,
            set_timeline_sidechain_role,
            add_timeline_volume_node,
            move_timeline_volume_node,
            delete_timeline_volume_node,
            draw_timeline_volume_shape,
            draw_timeline_pan_shape,
            add_timeline_pan_node,
            move_timeline_pan_node,
            delete_timeline_pan_node,
            delete_timeline_draw_group,
            draw_timeline_filter_bubble,
            draw_timeline_filter_stroke,
            set_timeline_clip_stem,
            separate_clip_stems,
            bake_clip,
            unbake_clip,
            clear_timeline_filter_range,
            save_clip_eq,
            split_timeline_clip,
            duplicate_timeline_clip,
            set_timeline_clip_muted,
            set_timeline_clip_looping,
            set_timeline_clip_loop_extent,
            clear_timeline,
            clear_library_and_timeline,
            restore_timeline_snapshot,
            release_history_media,
            timeline_transport_snapshot,
            play_timeline,
            pause_timeline,
            seek_timeline
        ])
        .run(tauri::generate_context!())
        .expect("MixCanvas failed to start");
}

#[cfg(all(test, feature = "embed-resources"))]
mod embedded_tests {
    use super::unpack_embedded_resources;

    /// Le portable d'un seul fichier doit savoir se déballer.
    #[test]
    fn the_embedded_resources_land_whole_and_are_written_once() {
        let dossier = std::env::temp_dir().join(format!(
            "mixcanvas-embed-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("horloge")
                .as_nanos()
        ));
        unpack_embedded_resources(&dossier).expect("le déballage devrait aboutir");

        for (relatif, attendu) in [
            ("onnxruntime.dll", super::embedded::RUNTIME.len()),
            (
                "onnxruntime_providers_shared.dll",
                super::embedded::PROVIDERS.len(),
            ),
            (
                "models/open-unmix-vocals-fp16.onnx",
                super::embedded::MODEL.len(),
            ),
            (
                "models/beat_this_small.onnx",
                super::embedded::BEAT_MODEL.len(),
            ),
            (
                "models/mel_spectrogram.onnx",
                super::embedded::MEL_MODEL.len(),
            ),
        ] {
            let taille = std::fs::metadata(dossier.join(relatif))
                .unwrap_or_else(|_| panic!("{relatif} devrait exister"))
                .len();
            assert_eq!(taille, attendu as u64, "{relatif} est tronqué");
        }

        // Deuxième passage : rien n'est réécrit, la date de la copie ne bouge
        // pas. Trente-cinq mégaoctets recopiés à chaque lancement seraient
        // payés pour rien.
        let temoin = dossier.join("onnxruntime.dll");
        let avant = std::fs::metadata(&temoin).expect("témoin").modified().ok();
        unpack_embedded_resources(&dossier).expect("le second déballage devrait aboutir");
        let apres = std::fs::metadata(&temoin).expect("témoin").modified().ok();
        assert_eq!(avant, apres, "le fichier a été réécrit sans raison");

        // Et un fichier tronqué se refait, plutôt que de faire échouer la
        // séparation sans explication.
        std::fs::write(&temoin, b"tronque").expect("écriture");
        unpack_embedded_resources(&dossier).expect("le rattrapage devrait aboutir");
        assert_eq!(
            std::fs::metadata(&temoin).expect("témoin").len(),
            super::embedded::RUNTIME.len() as u64
        );

        let _ = std::fs::remove_dir_all(&dossier);
    }
}

#[cfg(test)]
mod render_mode_tests {
    use super::{
        RenderMode, browser_arguments_for, merge_browser_arguments, render_mode_from_args,
    };

    /// Sans rien demander, on peint avec le GPU.
    ///
    /// Le logiciel a tenu ce rôle de juillet 2026 à la 1.6, parce que le
    /// compositeur matériel déchirait l'image au zoom sur certains pilotes.
    /// Le compromis a changé de sens : sur un mix d'une heure, le rendu
    /// logiciel laisse une image blanche à chaque cran de zoom, et le
    /// déchirement, lui, n'a pas reparu. Les deux autres modes restent à un
    /// drapeau de distance — `--no-gpu` est la porte de sortie.
    #[test]
    fn hardware_is_what_you_get_without_asking() {
        assert_eq!(
            render_mode_from_args::<[&str; 0], &str>([]),
            RenderMode::Hardware
        );
        assert_eq!(
            render_mode_from_args(["--some-other-flag"]),
            RenderMode::Hardware
        );
        assert_eq!(browser_arguments_for(RenderMode::Hardware), "");
        // La porte de sortie doit rester ouverte.
        assert_eq!(render_mode_from_args(["--no-gpu"]), RenderMode::Software);
        assert_eq!(browser_arguments_for(RenderMode::Software), "--disable-gpu");
    }

    #[test]
    fn each_mode_is_reachable_and_the_last_word_wins() {
        assert_eq!(render_mode_from_args(["--gpu"]), RenderMode::Hardware);
        assert_eq!(render_mode_from_args(["--gpu-safe"]), RenderMode::Hybrid);
        // Un raccourci qu'on corrige en ajoutant un mot à la fin doit faire ce
        // qu'annonce ce dernier mot.
        assert_eq!(
            render_mode_from_args(["--gpu", "--no-gpu"]),
            RenderMode::Software
        );
        assert_eq!(browser_arguments_for(RenderMode::Hardware), "");
        assert_eq!(
            browser_arguments_for(RenderMode::Hybrid),
            "--disable-gpu-compositing"
        );
    }

    /// Ce que l'utilisateur avait posé avant nous survit.
    #[test]
    fn existing_browser_arguments_are_kept_and_never_doubled() {
        assert_eq!(
            merge_browser_arguments("--lang=fr", "--disable-gpu"),
            "--lang=fr --disable-gpu"
        );
        assert_eq!(
            merge_browser_arguments("--disable-gpu", "--disable-gpu"),
            "--disable-gpu"
        );
        assert_eq!(
            merge_browser_arguments("", "--disable-gpu"),
            "--disable-gpu"
        );
        // En mode matériel on n'ajoute rien, et on n'efface pas non plus.
        assert_eq!(merge_browser_arguments("  --lang=fr  ", ""), "--lang=fr");
    }
}

#[cfg(test)]
mod tests {
    use super::{DATABASE_FILES, LEGACY_IDENTIFIERS, adopt_legacy_library, snap_manual_downbeat};
    use crate::media::MEDIA_ROOT_NAME;
    use std::fs;

    /// Two sibling folders under a scratch root, mirroring how the identifier
    /// decides the data directory's name.
    fn data_directories(suffix: &str) -> (std::path::PathBuf, std::path::PathBuf) {
        let root =
            std::env::temp_dir().join(format!("mixcanvas-rename-{}-{suffix}", std::process::id()));
        let current = root.join("ca.mixcanvas.app");
        // Le plus ancien des deux : si l'adoption sait le trouver, elle sait
        // aussi trouver l'autre, qui est cherché avant lui.
        let legacy = root.join(LEGACY_IDENTIFIERS[1]);
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&current).expect("current directory should be created");
        fs::create_dir_all(&legacy).expect("legacy directory should be created");
        (current, legacy)
    }

    /// Un dossier portable neuf n'hérite de rien.
    ///
    /// La reprise vise une installation qui a survécu au changement de nom, et
    /// sa seule garde était « pas de base à l'arrivée » — ce que tout dossier
    /// portable neuf remplit. Elle ne s'exécutait donc pas une fois mais à
    /// chaque copie de l'exécutable, ressuscitant une bibliothèque qu'on
    /// croyait avoir laissée derrière. Copier le programme dans un dossier vide
    /// doit donner une bibliothèque vide : c'est la promesse du portable.
    #[test]
    fn a_fresh_portable_folder_inherits_nothing() {
        let root = std::env::temp_dir().join(format!("mixcanvas-portable-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let data = root.join("ca.mixcanvas.app");
        fs::create_dir_all(&data).expect("data directory should be created");
        fs::write(data.join("library.sqlite3"), b"vieille bibliotheque")
            .expect("legacy library should be written");

        // Le cas réel : l'exécutable est posé ailleurs, donc la base va à côté
        // de lui et non dans les données applicatives.
        let beside = root.join("cle-usb").join(MEDIA_ROOT_NAME);
        fs::create_dir_all(&beside).expect("portable folder should be created");
        let database = beside.join("library.sqlite3");

        adopt_legacy_library(&data, &database).expect("adoption should succeed");
        assert!(
            !database.exists(),
            "un dossier portable neuf doit rester vide"
        );

        // Et la reprise fonctionne toujours là où elle a un sens : quand la base
        // vit bien dans les données applicatives.
        let fallback = data.join(MEDIA_ROOT_NAME);
        fs::create_dir_all(&fallback).expect("fallback folder should be created");
        let adopted = fallback.join("library.sqlite3");
        adopt_legacy_library(&data, &adopted).expect("adoption should succeed");
        assert_eq!(
            fs::read(&adopted).expect("the adopted library should read"),
            b"vieille bibliotheque"
        );

        let _ = fs::remove_dir_all(&root);
    }

    /// Deux renommages, deux dossiers possibles : c'est le plus récent qui
    /// porte le travail à jour, et c'est donc lui qu'il faut reprendre.
    #[test]
    fn the_newest_of_two_abandoned_libraries_is_the_one_adopted() {
        let root =
            std::env::temp_dir().join(format!("mixcanvas-rename-{}-both", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let current = root.join("ca.mixcanvas.app");
        fs::create_dir_all(&current).expect("current directory should be created");
        // Aucun ancien identifiant ne doit être celui d'aujourd'hui : sans cette
        // garde, un remplacement global mal ciblé rendait la liste inutile tout
        // en laissant ce test passer, les deux dossiers n'en faisant qu'un.
        assert!(
            !LEGACY_IDENTIFIERS.contains(&"ca.mixcanvas.app"),
            "un identifiant hérité ne peut pas être l'identifiant courant"
        );
        for (identifier, mark) in [
            (LEGACY_IDENTIFIERS[0], b"mixcanvas"),
            (LEGACY_IDENTIFIERS[1], b"ezdj----."),
        ] {
            let folder = root.join(identifier);
            fs::create_dir_all(&folder).expect("legacy directory should be created");
            fs::write(folder.join("library.sqlite3"), mark).expect("library should be written");
        }

        let database = current
            .join(crate::media::MEDIA_ROOT_NAME)
            .join("library.sqlite3");
        // Le vrai appel crée ce dossier avant l'adoption; la copie y compte.
        fs::create_dir_all(
            database
                .parent()
                .expect("the database sits in the media folder"),
        )
        .expect("media folder should be created");
        adopt_legacy_library(&current, &database).expect("adoption should succeed");

        assert_eq!(
            fs::read(&database).expect("database should read"),
            b"mixcanvas",
            "l'installation la plus récente doit gagner"
        );

        let _ = fs::remove_dir_all(&root);
    }

    fn seed_legacy(legacy: &std::path::Path) {
        for name in DATABASE_FILES {
            fs::write(legacy.join(name), name.as_bytes()).expect("legacy file should be written");
        }
    }

    #[test]
    fn a_library_left_by_the_old_name_is_adopted_with_its_write_ahead_log() {
        let (current, legacy) = data_directories("adopt");
        seed_legacy(&legacy);

        let database = current
            .join(crate::media::MEDIA_ROOT_NAME)
            .join("library.sqlite3");
        // Le vrai appel crée ce dossier avant l'adoption; la copie y compte.
        fs::create_dir_all(
            database
                .parent()
                .expect("the database sits in the media folder"),
        )
        .expect("media folder should be created");
        adopt_legacy_library(&current, &database).expect("adoption should succeed");

        for name in DATABASE_FILES {
            let carried = fs::read(current.join(MEDIA_ROOT_NAME).join(name))
                .expect("file should have been carried over");
            assert_eq!(carried, name.as_bytes(), "{name} should arrive intact");
        }
        // Nothing is destroyed: a failed launch must not cost the only copy.
        assert!(legacy.join("library.sqlite3").is_file());

        let _ = fs::remove_dir_all(current.parent().expect("root should exist"));
    }

    #[test]
    fn an_existing_library_is_never_overwritten() {
        let (current, legacy) = data_directories("keep");
        seed_legacy(&legacy);
        let database = current
            .join(crate::media::MEDIA_ROOT_NAME)
            .join("library.sqlite3");
        // Le vrai appel crée ce dossier avant l'adoption; la copie y compte.
        fs::create_dir_all(
            database
                .parent()
                .expect("the database sits in the media folder"),
        )
        .expect("media folder should be created");
        fs::write(&database, b"the library already here").expect("database should be written");

        adopt_legacy_library(&current, &database).expect("adoption should succeed");

        assert_eq!(
            fs::read(&database).expect("database should read"),
            b"the library already here",
            "an installation that already has a library must keep it"
        );

        let _ = fs::remove_dir_all(current.parent().expect("root should exist"));
    }

    #[test]
    fn a_fresh_installation_finds_nothing_to_adopt_and_says_so_quietly() {
        let (current, _legacy) = data_directories("fresh");
        let database = current
            .join(crate::media::MEDIA_ROOT_NAME)
            .join("library.sqlite3");
        // Le vrai appel crée ce dossier avant l'adoption; la copie y compte.
        fs::create_dir_all(
            database
                .parent()
                .expect("the database sits in the media folder"),
        )
        .expect("media folder should be created");

        adopt_legacy_library(&current, &database).expect("adoption should succeed");

        assert!(
            !database.exists(),
            "nothing should be invented out of thin air"
        );

        let _ = fs::remove_dir_all(current.parent().expect("root should exist"));
    }

    #[test]
    fn the_database_is_carried_last_so_an_interrupted_copy_retries_cleanly() {
        // The guard tests the database, so it has to arrive after the log it
        // depends on. Were the order reversed, an interrupted copy would leave
        // a database that the next launch would open without its log.
        assert_eq!(
            DATABASE_FILES.last(),
            Some(&"library.sqlite3"),
            "the database must be the last file copied"
        );
    }

    #[test]
    fn a_manual_downbeat_snaps_to_the_nearest_beat_of_the_refined_grid() {
        assert_eq!(snap_manual_downbeat(710, 120.0, 250), 750);
        assert_eq!(snap_manual_downbeat(1_010, 120.0, 2_000), 1_000);
    }

    #[test]
    fn the_models_bar_phase_does_not_replace_the_users_bar_phase() {
        let chosen = 4_740;
        let from_first_model_beat = snap_manual_downbeat(chosen, 120.0, 250);
        let from_later_model_beat = snap_manual_downbeat(chosen, 120.0, 4_250);

        assert_eq!(from_first_model_beat, 4_750);
        assert_eq!(from_later_model_beat, 4_750);
    }

    #[test]
    fn an_impossible_snap_before_the_file_keeps_the_manual_position() {
        assert_eq!(snap_manual_downbeat(10, 128.0, 300), 10);
        assert_eq!(snap_manual_downbeat(1_234, f64::NAN, 300), 1_234);
    }
}
