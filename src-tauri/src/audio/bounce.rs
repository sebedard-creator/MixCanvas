//! Rendu hors ligne du mix complet vers WAV ou MP3.
//!
//! Le bounce réutilise `TimelineMixSource`, la source même que joue le
//! transport : time-stretch, égaliseur de clip, filtres, automation de volume,
//! sidechain, compresseur, teinte et limiteur. Un moteur de rendu séparé
//! finirait par diverger de celui qu'on entend, et un bounce qui ne ressemble
//! pas au monitoring ne sert à rien.
//!
//! Il ne tourne pas en temps réel : la source est tirée aussi vite que la
//! machine le permet, sans périphérique audio ni contrainte de latence.

use std::fs::{self, File};
use std::io::{BufReader, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::time::Duration;

use rodio::Source;

use mp3lame_encoder::{
    Bitrate, Builder, DualPcm, FlushNoGap, Mode, Quality, max_required_buffer_size,
};

use super::bounce_output::{Destination, TemporaryFile};
use super::mastering::{MasteringLimiter, MasteringSettings};
use super::timeline::{OUTPUT_CHANNELS, prepare_timeline};
use crate::media::BounceMedia;
use crate::timeline::TimelineRenderPlan;

/// 44,1 kHz, la fréquence des MP3 sources. Rendre à cette valeur évite une
/// conversion de fréquence que la qualité n'aurait rien à y gagner.
pub const BOUNCE_SAMPLE_RATE: u32 = 44_100;
const BOUNCE_BITS_PER_SAMPLE: u16 = 16;
/// Pleine échelle en 16 bits signés. On divise par 32767 et non par 32768 pour
/// qu'un signal à −1,0 comme à +1,0 reste symétrique après conversion.
const FULL_SCALE: f32 = 32_767.0;

/// Ce qu'on écrit au bout.
///
/// Le WAV reste le défaut : c'est un master, et un master se garde sans perte.
/// Le MP3 est là pour ce qu'on envoie, et il n'a de sens qu'au débit et à la
/// qualité les plus hauts que LAME sache produire — un mix compressé deux fois
/// ne se rattrape pas.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum BounceFormat {
    #[default]
    Wav,
    Mp3,
}

#[derive(Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BounceSummary {
    pub path: String,
    pub frames: usize,
    pub duration_seconds: f64,
    /// Silence de tête écarté, en secondes.
    pub trimmed_seconds: f64,
    pub sample_rate: u32,
    pub bits_per_sample: u16,
    pub format: BounceFormat,
    pub normalization_gain_db: Option<f32>,
    pub max_limiter_reduction_db: Option<f32>,
}

fn create_pcm_cache(root: &Path) -> Result<(TemporaryFile, File), String> {
    let folder = root.join(crate::media::SCRATCH_PROJECT).join("bounce-temp");
    fs::create_dir_all(&folder)
        .map_err(|error| format!("Could not prepare the bounce cache: {error}"))?;
    TemporaryFile::create(&folder, "f32")
}

/// Un seul gain sur tout le programme et sur les deux canaux.
/// Une pointe isolée ne peut demander une amplification illimitée.
fn normalization_gain(peak: f32) -> f32 {
    const MAX_GAIN_DB: f32 = 12.0;
    if peak <= 0.0 {
        1.0
    } else {
        (1.0 / peak).min(10.0_f32.powf(MAX_GAIN_DB / 20.0))
    }
}

struct PcmSamples {
    reader: BufReader<File>,
    remaining: usize,
}

impl Iterator for PcmSamples {
    type Item = Result<f32, String>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.remaining == 0 {
            return None;
        }
        self.remaining -= 1;
        let mut bytes = [0_u8; 4];
        Some(
            self.reader
                .read_exact(&mut bytes)
                .map(|()| f32::from_le_bytes(bytes))
                .map_err(|error| format!("Could not read the bounce cache: {error}")),
        )
    }
}

/// Là où finissent les images, une fois limitées.
///
/// Deux sorties très différentes — un PCM entrelacé qu'il faut quantifier, et
/// un encodeur qui préfère du flottant par canal — mais un seul chemin en
/// amont. Sans cette frontière, la boucle du rendu porterait deux fois la
/// gestion du limiteur et de la progression.
trait BounceSink {
    fn write_frame(&mut self, frame: &[f32]) -> Result<(), String>;
    fn finish(&mut self, frames: usize) -> Result<(), String>;
}

/// Le WAV : quantification en 16 bits, avec dither.
struct WavSink<W: Write + Seek> {
    writer: W,
    dither: TriangularDither,
    block: Vec<u8>,
}

impl<W: Write + Seek> BounceSink for WavSink<W> {
    fn write_frame(&mut self, frame: &[f32]) -> Result<(), String> {
        for sample in frame {
            let scaled = sample.clamp(-1.0, 1.0) * FULL_SCALE + self.dither.next();
            let quantised = scaled.round().clamp(-FULL_SCALE, FULL_SCALE) as i16;
            self.block.extend_from_slice(&quantised.to_le_bytes());
        }
        if self.block.len() >= 8_192 {
            self.writer
                .write_all(&self.block)
                .map_err(|error| format!("Writing the mix failed: {error}"))?;
            self.block.clear();
        }
        Ok(())
    }

    fn finish(&mut self, frames: usize) -> Result<(), String> {
        if !self.block.is_empty() {
            self.writer
                .write_all(&self.block)
                .map_err(|error| format!("Writing the mix failed: {error}"))?;
            self.block.clear();
        }
        finish_header(&mut self.writer, frames * OUTPUT_CHANNELS as usize * 2)?;
        self.writer
            .flush()
            .map_err(|error| format!("Writing the mix failed: {error}"))
    }
}

/// Le MP3 : LAME, au débit et à la qualité les plus hauts.
///
/// Le mix entre en **flottant**, par `lame_encode_buffer_ieee_float`, sans
/// passer par 16 bits. Quantifier avant de compresser ajouterait un bruit que
/// le codeur devrait ensuite dépenser des bits à conserver.
struct Mp3Sink<W: Write> {
    writer: W,
    encoder: mp3lame_encoder::Encoder,
    left: Vec<f32>,
    right: Vec<f32>,
    encoded: Vec<u8>,
}

/// Combien d'images sont accumulées avant d'appeler l'encodeur.
const MP3_BLOCK_FRAMES: usize = 4_096;

/// Ce que la fermeture de LAME réclame au minimum pour écrire sa dernière
/// trame et son remplissage.
const MP3_FLUSH_BYTES: usize = 7_200;

impl<W: Write> Mp3Sink<W> {
    fn drain(&mut self) -> Result<(), String> {
        if self.left.is_empty() {
            return Ok(());
        }
        self.encoded.clear();
        /* `encode_to_vec` écrit dans la **capacité libre** du vecteur et n'en
        réserve aucune : sans cette ligne, LAME reçoit un tampon de taille
        nulle. C'est ce qui faisait planter le rendu MP3 à la première
        image. */
        self.encoded
            .reserve(max_required_buffer_size(self.left.len()));
        self.encoder
            .encode_to_vec(
                DualPcm {
                    left: &self.left,
                    right: &self.right,
                },
                &mut self.encoded,
            )
            .map_err(|error| format!("The MP3 encoder failed: {error}"))?;
        self.writer
            .write_all(&self.encoded)
            .map_err(|error| format!("Writing the mix failed: {error}"))?;
        self.left.clear();
        self.right.clear();
        Ok(())
    }
}

impl<W: Write> BounceSink for Mp3Sink<W> {
    fn write_frame(&mut self, frame: &[f32]) -> Result<(), String> {
        self.left.push(frame[0].clamp(-1.0, 1.0));
        self.right
            .push(frame[frame.len().min(2) - 1].clamp(-1.0, 1.0));
        if self.left.len() >= MP3_BLOCK_FRAMES {
            self.drain()?;
        }
        Ok(())
    }

    fn finish(&mut self, _frames: usize) -> Result<(), String> {
        self.drain()?;
        self.encoded.clear();
        // La dernière trame plus le remplissage : le module en demande 7200.
        self.encoded.reserve(MP3_FLUSH_BYTES);
        self.encoder
            .flush_to_vec::<FlushNoGap>(&mut self.encoded)
            .map_err(|error| format!("The MP3 encoder failed to close: {error}"))?;
        self.writer
            .write_all(&self.encoded)
            .map_err(|error| format!("Writing the mix failed: {error}"))?;
        self.writer
            .flush()
            .map_err(|error| format!("Writing the mix failed: {error}"))
    }
}

/// L'encodeur, réglé une fois pour toutes.
///
/// 320 kbit/s constants et `Quality::Best`, c'est-à-dire `-q 0` : la recherche
/// psychoacoustique la plus poussée que LAME propose. Elle coûte du temps de
/// calcul, ce qui n'a aucune importance dans un rendu hors ligne.
///
/// `Mode::Stereo` plutôt que le stéréo joint que LAME choisirait seul : à
/// 320 kbit/s il n'y a aucune pression de débit qui justifierait de mutualiser
/// les deux canaux, et les passes d'effets de ce programme travaillent
/// justement l'image stéréo.
fn build_mp3_encoder() -> Result<mp3lame_encoder::Encoder, String> {
    let mut builder =
        Builder::new().ok_or_else(|| "The MP3 encoder could not start.".to_owned())?;
    fn refused(what: &'static str) -> impl Fn(mp3lame_encoder::BuildError) -> String {
        move |error| format!("The MP3 encoder refused {what}: {error:?}")
    }
    builder
        .set_num_channels(OUTPUT_CHANNELS as u8)
        .map_err(refused("the channel count"))?;
    builder
        .set_sample_rate(BOUNCE_SAMPLE_RATE)
        .map_err(refused("the sample rate"))?;
    builder
        .set_brate(Bitrate::Kbps320)
        .map_err(refused("the bitrate"))?;
    builder
        .set_mode(Mode::Stereo)
        .map_err(refused("stereo mode"))?;
    builder
        .set_quality(Quality::Best)
        .map_err(refused("the quality setting"))?;
    builder
        .build()
        .map_err(|error| format!("The MP3 encoder could not start: {error:?}"))
}

/// Bruit de dithering triangulaire, d'un LSB de crête à crête.
///
/// Tronquer du flottant vers 16 bits corrèle l'erreur au signal : elle
/// s'entend comme une distorsion sur les fondus et les queues, là où le niveau
/// descend vers les derniers bits. Un bruit triangulaire décorrèle cette
/// erreur et rend sa variance indépendante du signal — on échange une
/// distorsion audible contre un souffle constant vingt décibels plus bas.
struct TriangularDither {
    state: u32,
}

impl TriangularDither {
    fn new() -> Self {
        Self { state: 0x2545_f491 }
    }

    /// Xorshift : suffisant pour du dithering, et déterministe, de sorte que
    /// deux bounces du même mix donnent le même fichier.
    fn uniform(&mut self) -> f32 {
        self.state ^= self.state << 13;
        self.state ^= self.state >> 17;
        self.state ^= self.state << 5;
        (self.state as f32 / u32::MAX as f32) - 0.5
    }

    fn next(&mut self) -> f32 {
        self.uniform() + self.uniform()
    }
}

/// Premier instant où un clip se fait entendre.
///
/// Un projet dont le premier clip commence à la mesure trois n'a aucune raison
/// d'exporter deux mesures de silence : le bounce commence là où le son
/// commence.
fn first_audible_seconds(plan: &TimelineRenderPlan) -> f64 {
    let first_beat = plan
        .clips
        .iter()
        .map(|clip| clip.visual_start_beat)
        .fold(f64::INFINITY, f64::min);
    if !first_beat.is_finite() || first_beat <= 0.0 {
        return 0.0;
    }
    plan.tempo_map.seconds_at_beat(first_beat).max(0.0)
}

/// Rend le mix, en signalant sa progression.
///
/// `on_progress` reçoit une fraction de 0 à 1. Elle n'est appelée qu'au
/// changement de point de pourcentage : un rendu émet donc cent messages au
/// plus, quelle que soit la longueur du mix. Inonder l'interface d'événements
/// la ralentirait précisément pendant qu'elle doit rester réactive.
/// `mastering` remplace le garde-fou et sa borne de sortie par un limiteur d'outil.
///
/// Les deux ne peuvent pas coexister dans ce rendu : le garde-fou borne à
/// 0,98, soit −0,18 dBFS, donc **en dessous** d'un plafond de mastering
/// ordinaire. Il serait le limiteur effectif, et son écrêtage franc
/// trancherait les transitoires avant que l'autre ne les voie. Le plan est
/// donc recopié sans lui — ce qui ne le retire pas du programme : il continue
/// de protéger l'écoute, qui est son métier.
#[cfg(test)]
pub fn bounce_timeline(
    plan: &TimelineRenderPlan,
    path: &Path,
    format: BounceFormat,
    mastering: Option<MasteringSettings>,
    on_progress: &mut dyn FnMut(f64),
) -> Result<BounceSummary, String> {
    bounce_timeline_with_normalization(plan, path, format, mastering, false, None, on_progress)
}

pub fn bounce_timeline_with_normalization(
    plan: &TimelineRenderPlan,
    path: &Path,
    format: BounceFormat,
    mastering: Option<MasteringSettings>,
    normalize: bool,
    media: Option<&BounceMedia>,
    on_progress: &mut dyn FnMut(f64),
) -> Result<BounceSummary, String> {
    if plan.clips.is_empty() {
        return Err("Unmute at least one clip before bouncing the mix.".to_owned());
    }
    if normalize && mastering.is_none() {
        return Err("Enable the mastering limiter to normalize before it.".to_owned());
    }

    let destination = Destination::check(path, plan, media)?;
    let unlimited;
    let plan = if mastering.is_some() {
        unlimited = TimelineRenderPlan {
            limiter_enabled: false,
            ..plan.clone()
        };
        &unlimited
    } else {
        plan
    };
    let mut source = prepare_timeline(plan, true, BOUNCE_SAMPLE_RATE)?;
    if mastering.is_some() {
        source.disable_monitor_bound_for_bounce();
    }
    let trimmed_seconds = first_audible_seconds(plan);
    if trimmed_seconds > 0.0 {
        source
            .try_seek(Duration::from_secs_f64(trimmed_seconds))
            .map_err(|error| format!("The mix could not be positioned for bouncing: {error}"))?;
    }

    // La première passe fige exactement ce que le limiteur recevra : effets,
    // tempo et queue compris. Rejouer les sources aurait pu changer le signal.
    // Le format brut reste flottant, sans écrêtage ni dither prématuré.
    let mut prepared = None;
    let mut measured_samples = 0_usize;
    let mut peak = 0.0_f32;
    if normalize {
        let root = &media
            .ok_or("A media folder is required for normalization.")?
            .root;
        let (cache, file) = create_pcm_cache(root)?;
        let mut writer = BufWriter::with_capacity(65_536, file);
        let expected = source.len().max(1);
        let mut last_percent = usize::MAX;
        for sample in source.by_ref() {
            if !sample.is_finite() {
                return Err("The mix contains a non-finite audio sample.".to_owned());
            }
            peak = peak.max(sample.abs());
            writer
                .write_all(&sample.to_le_bytes())
                .map_err(|error| format!("Could not write the bounce cache: {error}"))?;
            measured_samples += 1;
            let percent = measured_samples * 100 / expected;
            if percent != last_percent {
                last_percent = percent;
                on_progress(0.5 * measured_samples as f64 / expected as f64);
            }
        }
        source.check_read_errors()?;
        writer
            .flush()
            .map_err(|error| format!("Could not finish the bounce cache: {error}"))?;
        drop(writer);
        prepared = Some(cache);
    }
    let applied_gain = normalize.then(|| normalization_gain(peak));

    let (frames, max_limiter_reduction_db) = destination.write(|file| {
        let mut writer = BufWriter::new(file);
        // Seul le WAV a un en-tête à réserver puis à corriger une fois la taille
        // connue; un flux MP3 est une suite de trames et n'en a pas.
        if format == BounceFormat::Wav {
            write_placeholder_header(&mut writer)?;
        }

        // La source sait exactement combien d'échantillons il lui reste après le
        // repositionnement : la progression est mesurée, pas estimée.
        let expected_samples = if normalize {
            measured_samples.max(1)
        } else {
            source.len().max(1)
        };
        let mut last_percent = usize::MAX;
        on_progress(if normalize { 0.5 } else { 0.0 });

        // Écrit au fil de l'eau plutôt qu'accumulé : un mix d'une heure fait
        // 635 Mo en 16 bits stéréo, qu'il n'y a aucune raison de tenir en mémoire.
        let channels = OUTPUT_CHANNELS as usize;
        let mut limiter =
            mastering.map(|settings| MasteringLimiter::new(settings, BOUNCE_SAMPLE_RATE, channels));
        let mut sink: Box<dyn BounceSink + '_> = match format {
            BounceFormat::Wav => Box::new(WavSink {
                writer,
                dither: TriangularDither::new(),
                block: Vec::with_capacity(8_192),
            }),
            BounceFormat::Mp3 => Box::new(Mp3Sink {
                writer,
                encoder: build_mp3_encoder()?,
                left: Vec::with_capacity(MP3_BLOCK_FRAMES),
                right: Vec::with_capacity(MP3_BLOCK_FRAMES),
                encoded: Vec::new(),
            }),
        };

        let mut frames = 0_usize;
        let mut frame = vec![0.0_f32; channels];
        let mut filled = 0_usize;
        let expected_frames = (expected_samples / channels).max(1);

        let mut push =
            |sink: &mut dyn BounceSink, frames: &mut usize, frame: &[f32]| -> Result<(), String> {
                sink.write_frame(frame)?;
                *frames += 1;
                let percent = *frames * 100 / expected_frames;
                if percent != last_percent && percent < 100 {
                    last_percent = percent;
                    let fraction = *frames as f64 / expected_frames as f64;
                    on_progress(if normalize {
                        0.5 + 0.5 * fraction
                    } else {
                        fraction
                    });
                }
                Ok(())
            };

        let mut samples: Box<dyn Iterator<Item = Result<f32, String>> + '_> =
            if let Some(cache) = &prepared {
                let file = File::open(&cache.path)
                    .map_err(|error| format!("Could not open the bounce cache: {error}"))?;
                Box::new(PcmSamples {
                    reader: BufReader::with_capacity(65_536, file),
                    remaining: measured_samples,
                })
            } else {
                Box::new(source.by_ref().map(Ok))
            };
        for sample in samples.by_ref() {
            let sample = sample? * applied_gain.unwrap_or(1.0);
            if !sample.is_finite() {
                return Err("The mix contains a non-finite audio sample.".to_owned());
            }
            frame[filled] = sample;
            filled += 1;
            if filled < channels {
                continue;
            }
            filled = 0;
            match limiter.as_mut() {
                // Par images entières : le limiteur décide d'un gain pour la crête
                // des deux canaux, faute de quoi une crête sur la gauche seule
                // ferait pivoter l'image stéréo.
                Some(limiter) => {
                    if limiter.process(&mut frame) {
                        push(sink.as_mut(), &mut frames, &frame)?;
                    }
                }
                None => push(sink.as_mut(), &mut frames, &frame)?,
            }
        }
        drop(samples);
        source.check_read_errors()?;
        // Ce que la ligne à retard tient encore. Sans cette vidange, le mix
        // perdrait ses trois dernières millisecondes.
        if let Some(limiter) = limiter.as_mut() {
            for tail in limiter.flush().chunks_exact(channels) {
                push(sink.as_mut(), &mut frames, tail)?;
            }
        }

        let max_limiter_reduction_db = limiter.as_ref().map(MasteringLimiter::max_reduction_db);
        if frames != expected_frames || filled != 0 {
            return Err("The mix ended before all frames were written.".to_owned());
        }
        sink.finish(frames)?;
        Ok((frames, max_limiter_reduction_db))
    })?;
    on_progress(1.0);

    Ok(BounceSummary {
        path: path.to_string_lossy().into_owned(),
        frames,
        duration_seconds: frames as f64 / f64::from(BOUNCE_SAMPLE_RATE),
        trimmed_seconds,
        sample_rate: BOUNCE_SAMPLE_RATE,
        // Un MP3 n'a pas de profondeur : il ne stocke pas d'échantillons mais
        // des coefficients. Zéro le dit mieux que seize.
        bits_per_sample: match format {
            BounceFormat::Wav => BOUNCE_BITS_PER_SAMPLE,
            BounceFormat::Mp3 => 0,
        },
        format,
        normalization_gain_db: applied_gain.map(|gain| 20.0 * gain.log10()),
        max_limiter_reduction_db,
    })
}

/// Le BAKE est un intermédiaire de travail, pas un master 16 bits.
/// Créer le fichier exclusivement : aucun fichier préexistant ne peut
/// être remplacé, même en cas de collision de nom.
pub(crate) fn render_bake(
    plan: &TimelineRenderPlan,
    path: std::path::PathBuf,
    on_progress: &mut dyn FnMut(f64),
) -> Result<crate::media::PendingWav, String> {
    if plan.clips.len() != 1 || plan.limiter_enabled || plan.compressor_enabled {
        return Err("BAKE requires a single clip without master processing.".into());
    }
    let mut source = prepare_timeline(plan, true, BOUNCE_SAMPLE_RATE)?;
    source.start_bake();
    let samples = source.len();
    let bytes = samples
        .checked_mul(size_of::<f32>())
        .filter(|&n| n > 0 && n <= u32::MAX as usize - 36)
        .ok_or("The clip is empty or too long for a 32-bit WAV.")?;
    let output = crate::media::PendingWav::create(path, 44 + bytes as u64)?;
    let mut out = BufWriter::with_capacity(65_536, output.file());
    write_wav_header(&mut out, 3, 32)?;
    let mut last = 0;
    on_progress(0.0);
    for (i, value) in source.by_ref().enumerate() {
        if !value.is_finite() {
            return Err("The baked clip contains a non-finite sample.".into());
        }
        out.write_all(&value.to_le_bytes())
            .map_err(|e| format!("Writing the baked clip failed: {e}"))?;
        let percent = (i + 1) * 100 / samples;
        if percent != last {
            last = percent;
            on_progress(percent as f64 / 100.0);
        }
    }
    source.check_read_errors()?;
    finish_header(&mut out, bytes)?;
    out.flush()
        .and_then(|_| output.file().sync_all())
        .map_err(|e| format!("Finishing the baked clip failed: {e}"))?;
    drop(out);
    output.verify()?;
    Ok(output)
}

/// En-tête RIFF avec des tailles provisoires.
///
/// Elles ne sont connues qu'une fois le rendu terminé, et les deviner
/// obligerait à garder tout l'audio en mémoire pour le compter.
fn write_placeholder_header<W: Write>(writer: &mut W) -> Result<(), String> {
    write_wav_header(writer, 1, BOUNCE_BITS_PER_SAMPLE)
}

fn write_wav_header<W: Write>(writer: &mut W, format: u16, bits: u16) -> Result<(), String> {
    let channels = OUTPUT_CHANNELS;
    let block_align = channels * bits / 8;
    let byte_rate = BOUNCE_SAMPLE_RATE * u32::from(block_align);

    let mut header = Vec::with_capacity(44);
    header.extend_from_slice(b"RIFF");
    header.extend_from_slice(&0_u32.to_le_bytes()); // taille du bloc, à corriger
    header.extend_from_slice(b"WAVE");
    header.extend_from_slice(b"fmt ");
    header.extend_from_slice(&16_u32.to_le_bytes());
    header.extend_from_slice(&format.to_le_bytes());
    header.extend_from_slice(&channels.to_le_bytes());
    header.extend_from_slice(&BOUNCE_SAMPLE_RATE.to_le_bytes());
    header.extend_from_slice(&byte_rate.to_le_bytes());
    header.extend_from_slice(&block_align.to_le_bytes());
    header.extend_from_slice(&bits.to_le_bytes());
    header.extend_from_slice(b"data");
    header.extend_from_slice(&0_u32.to_le_bytes()); // taille des données, à corriger

    writer
        .write_all(&header)
        .map_err(|error| format!("Writing the mix failed: {error}"))
}

fn finish_header<W: Write + Seek>(writer: &mut W, data_bytes: usize) -> Result<(), String> {
    let data_size = u32::try_from(data_bytes).map_err(|_| {
        "This mix is too long for a WAV file, which stops at four gigabytes.".to_owned()
    })?;
    let riff_size = data_size
        .checked_add(36)
        .ok_or_else(|| "This mix is too long for a WAV file.".to_owned())?;

    writer
        .seek(SeekFrom::Start(4))
        .map_err(|error| format!("Writing the mix failed: {error}"))?;
    writer
        .write_all(&riff_size.to_le_bytes())
        .map_err(|error| format!("Writing the mix failed: {error}"))?;
    writer
        .seek(SeekFrom::Start(40))
        .map_err(|error| format!("Writing the mix failed: {error}"))?;
    writer
        .write_all(&data_size.to_le_bytes())
        .map_err(|error| format!("Writing the mix failed: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn normalization_uses_one_bounded_gain_for_a_whole_mix() {
        assert_eq!(normalization_gain(0.0), 1.0);
        assert!((normalization_gain(0.5) - 2.0).abs() < 1.0e-6);
        assert!((normalization_gain(2.0) - 0.5).abs() < 1.0e-6);
        assert!(normalization_gain(0.001) <= 10.0_f32.powf(12.0 / 20.0) + 1.0e-6);
    }

    fn bounce_fixture(name: &str) -> (PathBuf, TimelineRenderPlan) {
        use crate::audio::stems::write_stereo_wav;
        use crate::tempo::TempoMap;
        use crate::timeline::{TimelineRenderClip, TimelineRenderPlan};

        let root = std::env::temp_dir().join(format!(
            "mixcanvas-{name}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&root).unwrap();
        let source = root.join("tone.wav");
        let samples: Vec<f32> = (0..BOUNCE_SAMPLE_RATE)
            .map(|index| {
                0.75 * (std::f32::consts::TAU * 220.0 * index as f32 / BOUNCE_SAMPLE_RATE as f32)
                    .sin()
            })
            .collect();
        write_stereo_wav(&source, &samples, &samples).unwrap();
        let plan = TimelineRenderPlan {
            project_bpm: 120.0,
            tempo_map: TempoMap::new(120.0, Vec::new()).unwrap(),
            end_beat: 2.0,
            audible_lane_mask: 0b111,
            limiter_enabled: true,
            compressor_enabled: false,
            clips: vec![TimelineRenderClip {
                tempo_matching_enabled: true,
                id: 1,
                lane: 0,
                file_path: source.to_string_lossy().into_owned(),
                source_bpm: 120.0,
                first_beat_ms: 0,
                anchor_beat: 0.0,
                visual_start_beat: 0.0,
                duration_beats: 2.0,
                trim_start_beats: 0.0,
                trim_end_beats: 0.0,
                printed_stereo: false,
                is_sidechain_key: false,
                ducks_under_key: false,
                eq_settings: None,
            }],
            volume_nodes: Vec::new(),
            pan_nodes: Vec::new(),
            filter_nodes: Vec::new(),
            reverb_nodes: Vec::new(),
            flanger_nodes: Vec::new(),
            bitcrush_nodes: Vec::new(),
            delay_nodes: Vec::new(),
        };
        (root, plan)
    }

    #[test]
    fn bounce_rejects_its_source_without_changing_a_byte() {
        let (root, plan) = bounce_fixture("protect-source");
        let source = root.join("tone.wav");
        let original = fs::read(&source).unwrap();
        let result = bounce_timeline(&plan, &source, BounceFormat::Wav, None, &mut |_| {});
        let unchanged = fs::read(&source).unwrap() == original;
        fs::remove_dir_all(root).unwrap();
        assert!(
            result.is_err() && unchanged,
            "{result:?}, unchanged={unchanged}"
        );
    }

    #[test]
    fn bounce_preserves_previous_export_if_a_source_disappears_after_preflight() {
        let (root, plan) = bounce_fixture("lost-source");
        let output = root.join("mix.wav");
        fs::write(&output, b"previous mix").unwrap();
        let result = bounce_timeline(&plan, &output, BounceFormat::Wav, None, &mut |progress| {
            if progress == 0.0 {
                fs::rename(root.join("tone.wav"), root.join("moved.wav")).unwrap();
            }
        });
        let unchanged = fs::read(&output).unwrap() == b"previous mix";
        let remaining = fs::read_dir(&root).unwrap().count();
        fs::remove_dir_all(root).unwrap();
        assert!(
            result.is_err() && unchanged,
            "{result:?}, unchanged={unchanged}"
        );
        assert_eq!(remaining, 2);
    }

    #[test]
    fn bounce_rejects_a_hard_link_even_before_normalization() {
        let (root, plan) = bounce_fixture("linked-source");
        let media = BounceMedia {
            root: root.clone(),
            protected: Vec::new(),
        };
        let source = root.join("tone.wav");
        let original = fs::read(&source).unwrap();
        let output = root.join("linked.mp3");
        fs::hard_link(&source, &output).unwrap();
        let mut started = false;
        let result = bounce_timeline_with_normalization(
            &plan,
            &output,
            BounceFormat::Mp3,
            Some(MasteringSettings::default()),
            true,
            Some(&media),
            &mut |_| started = true,
        );
        assert!(result.unwrap_err().contains("used by MixCanvas"));
        assert!(!started);
        assert!(same_file::is_same_file(&source, &output).unwrap());
        assert!(fs::read(&source).unwrap() == original);
        assert_eq!(fs::read_dir(&root).unwrap().count(), 2);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn bounce_checks_unused_library_files_and_reserved_folders_but_allows_internal_bake() {
        let (root, plan) = bounce_fixture("managed-media");
        let other = root.join("not-in-mix.wav");
        fs::write(&other, b"not in this mix").unwrap();
        let mut store = crate::library::LibraryStore::open(Path::new(":memory:")).unwrap();
        store
            .import_paths(vec![plan.clips[0].file_path.clone()])
            .unwrap();
        store
            .connection
            .execute(
                "UPDATE library_tracks SET file_path = ?1",
                [other.to_str().unwrap()],
            )
            .unwrap();
        let media = BounceMedia::collect(&store.connection, root.clone()).unwrap();
        assert!(Destination::check(&other, &plan, Some(&media)).is_err());
        assert_eq!(fs::read(&other).unwrap(), b"not in this mix");
        for folder in ["Scratch", "closed/stems", "closed/bakes"] {
            let folder = root.join(folder);
            fs::create_dir_all(&folder).unwrap();
            let path = folder.join("new.wav");
            assert!(Destination::check(&path, &plan, Some(&media)).is_err());
            assert!(Destination::check(&path, &plan, None).is_ok());
        }
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn bounce_does_not_publish_a_partial_write() {
        let (root, plan) = bounce_fixture("write-error");
        let output = root.join("existing.wav");
        fs::write(&output, b"previous export").unwrap();
        let destination = Destination::check(&output, &plan, None).unwrap();
        let result: Result<(), String> = destination.write(|mut file| {
            write_placeholder_header(&mut file)?;
            file.write_all(b"partial audio").unwrap();
            Err("Injected write failure".to_owned())
        });
        assert_eq!(result.unwrap_err(), "Injected write failure");
        assert_eq!(fs::read(&output).unwrap(), b"previous export");
        assert_eq!(fs::read_dir(&root).unwrap().count(), 2);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn bounce_does_not_replace_a_file_created_during_rendering() {
        let (root, plan) = bounce_fixture("destination-changed");
        let output = root.join("mix.mp3");
        let mut complete = false;
        let result = bounce_timeline(&plan, &output, BounceFormat::Mp3, None, &mut |progress| {
            if progress == 0.0 {
                fs::write(&output, b"other file").unwrap();
            }
            complete |= progress == 1.0;
        });
        assert!(result.unwrap_err().contains("destination changed"));
        assert!(!complete);
        assert_eq!(fs::read(&output).unwrap(), b"other file");
        assert_eq!(fs::read_dir(&root).unwrap().count(), 2);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn bounce_replaces_an_independent_export_only_after_success() {
        let (root, plan) = bounce_fixture("replace-export");
        let media = BounceMedia {
            root: root.clone(),
            protected: Vec::new(),
        };
        for (format, name) in [
            (BounceFormat::Wav, "mix.wav"),
            (BounceFormat::Mp3, "mix.mp3"),
        ] {
            let output = root.join(name);
            for normalize in [false, true] {
                fs::write(&output, b"previous export").unwrap();
                let mut completions = 0;
                let summary = bounce_timeline_with_normalization(
                    &plan,
                    &output,
                    format,
                    normalize.then(MasteringSettings::default),
                    normalize,
                    Some(&media),
                    &mut |progress| {
                        if progress == 1.0 {
                            completions += 1;
                            assert!(fs::metadata(&output).unwrap().len() > 44);
                        } else {
                            assert_eq!(fs::read(&output).unwrap(), b"previous export");
                        }
                    },
                )
                .unwrap();
                assert_eq!(completions, 1);
                assert_eq!(summary.frames, BOUNCE_SAMPLE_RATE as usize);
                assert!(
                    crate::audio::open_audio_decoder(&output)
                        .unwrap()
                        .any(|v| v.abs() > 0.01)
                );
            }
        }
        assert_eq!(
            fs::read_dir(root.join("Scratch/bounce-temp"))
                .unwrap()
                .count(),
            0
        );
        assert_eq!(fs::read_dir(&root).unwrap().count(), 4);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn normalized_bounce_reaches_the_limiter_and_cleans_up_its_pcm() {
        let (root, plan) = bounce_fixture("normalize");
        let settings = MasteringSettings {
            threshold_db: -6.0,
            ceiling_db: -1.0,
            ..MasteringSettings::default()
        };
        let output = root.join("normalized.wav");
        let mut progress = Vec::new();
        let summary = bounce_timeline_with_normalization(
            &plan,
            &output,
            BounceFormat::Wav,
            Some(settings),
            true,
            Some(&BounceMedia {
                root: root.clone(),
                protected: Vec::new(),
            }),
            &mut |fraction| progress.push(fraction),
        )
        .unwrap();
        assert!(summary.normalization_gain_db.unwrap() > 3.0);
        assert!(
            summary.max_limiter_reduction_db.unwrap() > 1.0,
            "limiter reduction {:?}, normalization gain {:?}",
            summary.max_limiter_reduction_db,
            summary.normalization_gain_db,
        );
        assert_eq!(summary.frames, BOUNCE_SAMPLE_RATE as usize);
        assert!(
            progress
                .iter()
                .any(|&fraction| (0.5..1.0).contains(&fraction))
        );
        assert_eq!(progress.last(), Some(&1.0));
        assert_eq!(
            fs::metadata(&output).unwrap().len(),
            44 + u64::from(BOUNCE_SAMPLE_RATE) * 4
        );
        let cache_dir = root.join("Scratch/bounce-temp");
        assert_eq!(fs::read_dir(&cache_dir).unwrap().count(), 0);

        let _ = fs::remove_dir_all(&root);
    }

    /// Symphonia contre un décodeur de référence, sur le même MP3.
    ///
    /// Sonde manuelle, pas un test de la suite : elle veut trois fichiers sur
    /// le disque et un ffmpeg pour les avoir produits. Elle se lance avec
    ///
    /// ```text
    /// set MIXCANVAS_PROBE_DIR=...\decode
    /// cargo test --lib symphonia_agrees -- --ignored --nocapture
    /// ```
    ///
    /// Ce qu'elle mesure : le décalage entier entre les deux décodages — un
    /// MP3 porte un retard d'encodeur que chaque décodeur traite à sa façon —
    /// puis, une fois recalés, l'écart échantillon par échantillon.
    #[test]
    #[ignore = "demande un dossier de sonde produit par ffmpeg"]
    fn symphonia_agrees_with_a_reference_decoder() {
        let dir = std::path::PathBuf::from(
            std::env::var("MIXCANVAS_PROBE_DIR").expect("MIXCANVAS_PROBE_DIR"),
        );

        // Le chemin exact de l'application : rodio ouvre le MP3 avec
        // symphonia-bundle-mp3 et rend des f32 entrelacés.
        let file = std::fs::File::open(dir.join("probe.mp3")).expect("probe.mp3");
        let decoder = rodio::Decoder::new(std::io::BufReader::new(file)).expect("mp3 decodes");
        let channels = rodio::Source::channels(&decoder);
        let rate = rodio::Source::sample_rate(&decoder);
        let ours: Vec<f32> = decoder.collect();
        println!(
            "symphonia : {rate} Hz, {channels} canaux, {} échantillons",
            ours.len()
        );

        // Le décodage de référence, en f32 brut : pas d'entête à interpréter,
        // donc rien qui puisse introduire un décalage de notre côté.
        let raw = std::fs::read(dir.join("ffmpeg-decode.f32")).expect("reference f32");
        let reference: Vec<f32> = raw
            .chunks_exact(4)
            .map(|bytes| f32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
            .collect();
        println!("ffmpeg    : {} échantillons", reference.len());

        // Recalage : on cherche le décalage en trames qui minimise l'erreur sur
        // une fenêtre prise dans le bruit rose, là où le signal est riche.
        let frames_ours = ours.len() / usize::from(channels.get());
        let frames_reference = reference.len() / 2;
        // La fenêtre tombe dans le bruit large bande : deux sinus graves se
        // ressemblent d'une période à l'autre, et le recalage y serait ambigu.
        let window_start = 44_100;
        let window = 44_100;
        let mut best = (0_i64, f64::INFINITY);
        for offset in -3_000_i64..=3_000 {
            let mut sum = 0.0_f64;
            for index in 0..window {
                let a = window_start + index;
                let b = a as i64 + offset;
                if b < 0 || b as usize >= frames_reference || a >= frames_ours {
                    sum = f64::INFINITY;
                    break;
                }
                let difference =
                    ours[a * usize::from(channels.get())] as f64 - reference[b as usize * 2] as f64;
                sum += difference * difference;
            }
            if sum < best.1 {
                best = (offset, sum);
            }
        }
        let offset = best.0;
        println!(
            "décalage  : {offset} trames ({:.2} ms)",
            offset as f64 * 1000.0 / 44_100.0
        );

        // Erreur une fois recalés, sur tout ce que les deux ont en commun.
        let mut peak_error = 0.0_f64;
        let mut squared = 0.0_f64;
        let mut compared = 0_usize;
        let mut peak_reference = 0.0_f64;
        for frame in 0..frames_ours {
            let other = frame as i64 + offset;
            if other < 0 || other as usize >= frames_reference {
                continue;
            }
            for channel in 0..2usize {
                let a = ours[frame * usize::from(channels.get()) + channel] as f64;
                let b = reference[other as usize * 2 + channel] as f64;
                let error = (a - b).abs();
                peak_error = peak_error.max(error);
                peak_reference = peak_reference.max(b.abs());
                squared += error * error;
                compared += 1;
            }
        }
        let rms = (squared / compared as f64).sqrt();
        println!("comparés  : {compared} échantillons");
        println!(
            "écart max : {peak_error:.3e}  ({:.1} dBFS)",
            20.0 * peak_error.max(1.0e-30).log10()
        );
        println!(
            "écart RMS : {rms:.3e}  ({:.1} dBFS)",
            20.0 * rms.max(1.0e-30).log10()
        );
        println!("crête référence : {peak_reference:.4}");

        // Et le rapport signal/erreur, qui est la vraie mesure de conformité.
        println!(
            "S/E       : {:.1} dB",
            20.0 * (peak_reference / rms.max(1.0e-30)).log10()
        );

        // Un décodage MP3 dépasse la pleine échelle : le codec ne reconstruit
        // pas les crêtes exactement. Si un maillon de la chaîne rabote à ±1, le
        // gros de l'écart se trouvera là et nulle part ailleurs — ce qui n'est
        // pas une erreur de décodage mais une perte de matière. On sépare donc
        // les deux mesures.
        let mut clamped = 0_usize;
        let mut over_full_scale = 0_usize;
        let mut peak_inside = 0.0_f64;
        let mut squared_inside = 0.0_f64;
        let mut inside = 0_usize;
        let mut peak_ours = 0.0_f64;
        for frame in 0..frames_ours {
            let other = frame as i64 + offset;
            if other < 0 || other as usize >= frames_reference {
                continue;
            }
            for channel in 0..2usize {
                let a = ours[frame * usize::from(channels.get()) + channel] as f64;
                let b = reference[other as usize * 2 + channel] as f64;
                peak_ours = peak_ours.max(a.abs());
                if a.abs() >= 0.999_999 {
                    clamped += 1;
                }
                if b.abs() > 1.0 {
                    over_full_scale += 1;
                }
                if b.abs() <= 0.98 {
                    let error = (a - b).abs();
                    peak_inside = peak_inside.max(error);
                    squared_inside += error * error;
                    inside += 1;
                }
            }
        }
        // La question qui compte vraiment pour un bounce : après passage en
        // seize bits, les deux décodeurs écrivent-ils le même fichier ?
        let mut differing_16bit = 0_usize;
        for frame in 0..frames_ours {
            let other = frame as i64 + offset;
            if other < 0 || other as usize >= frames_reference {
                continue;
            }
            for channel in 0..2usize {
                let a = ours[frame * usize::from(channels.get()) + channel] as f64;
                let b = reference[other as usize * 2 + channel] as f64;
                let quantise = |value: f64| (value.clamp(-1.0, 1.0) * 32767.0).round() as i32;
                if quantise(a) != quantise(b) {
                    differing_16bit += 1;
                }
            }
        }
        println!("échantillons différents une fois en 16 bits : {differing_16bit}");

        let rms_inside = (squared_inside / inside.max(1) as f64).sqrt();
        println!("--- en séparant les crêtes ---");
        println!("crête à nous    : {peak_ours:.6}");
        println!("nos échantillons collés à ±1 : {clamped}");
        println!("référence au-delà de ±1      : {over_full_scale}");
        println!(
            "sous 0,98 — écart max : {peak_inside:.3e} ({:.1} dBFS), RMS {rms_inside:.3e} ({:.1} dBFS), sur {inside} échantillons",
            20.0 * peak_inside.max(1.0e-30).log10(),
            20.0 * rms_inside.max(1.0e-30).log10()
        );
    }

    #[test]
    fn the_dither_is_triangular_and_bounded_to_one_lsb() {
        let mut dither = TriangularDither::new();
        let mut lowest = f32::INFINITY;
        let mut highest = f32::NEG_INFINITY;
        let mut total = 0.0_f64;
        for _ in 0..200_000 {
            let value = dither.next();
            lowest = lowest.min(value);
            highest = highest.max(value);
            total += f64::from(value);
        }
        // Somme de deux uniformes sur [−0,5, 0,5) : bornée à ±1 LSB, centrée.
        assert!(lowest >= -1.0 && highest <= 1.0, "{lowest} .. {highest}");
        assert!(
            lowest < -0.7 && highest > 0.7,
            "la plage devrait être exploitée"
        );
        assert!(
            (total / 200_000.0).abs() < 0.01,
            "le bruit doit être centré"
        );
    }

    fn scratch_wav(name: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!("mixcanvas-{name}-{}.wav", std::process::id()))
    }

    #[test]
    fn the_wav_header_says_16_bit_44_1_khz_interleaved_stereo() {
        // Un décalage d'octet dans l'en-tête donne un fichier illisible, ou pire
        // un fichier lu au mauvais format. Les positions sont donc vérifiées une
        // à une plutôt que supposées.
        let path = scratch_wav("header");
        {
            let mut writer = BufWriter::new(File::create(&path).expect("file"));
            write_placeholder_header(&mut writer).expect("header");
            writer
                .write_all(&[0_u8; 8])
                .expect("four frames of silence");
            finish_header(&mut writer, 8).expect("sizes");
            writer.flush().expect("flush");
        }
        let bytes = std::fs::read(&path).expect("read back");
        let u32_at = |at: usize| u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap());
        let u16_at = |at: usize| u16::from_le_bytes(bytes[at..at + 2].try_into().unwrap());

        assert_eq!(&bytes[0..4], b"RIFF");
        assert_eq!(&bytes[8..12], b"WAVE");
        assert_eq!(&bytes[12..16], b"fmt ");
        assert_eq!(&bytes[36..40], b"data");
        assert_eq!(u32_at(16), 16, "PCM entier a un bloc fmt de 16 octets");
        assert_eq!(u16_at(20), 1, "format 1 = PCM entier");
        assert_eq!(u16_at(22), 2, "stéréo");
        assert_eq!(u32_at(24), 44_100);
        assert_eq!(u32_at(28), 44_100 * 4, "débit : 2 voies × 2 octets");
        assert_eq!(u16_at(32), 4, "alignement de bloc : une trame stéréo");
        assert_eq!(u16_at(34), 16, "16 bits");
        // Les deux tailles ne sont écrites qu'à la fin, par rembobinage.
        assert_eq!(u32_at(40), 8, "taille des données");
        assert_eq!(u32_at(4), 8 + 36, "taille RIFF = données + en-tête");
        assert_eq!(bytes.len(), 44 + 8);

        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn a_mix_that_starts_late_is_bounced_from_its_first_sound() {
        use crate::tempo::TempoMap;
        use crate::timeline::{TimelineRenderClip, TimelineRenderPlan};

        let plan = |first_beat: f64| TimelineRenderPlan {
            project_bpm: 120.0,
            tempo_map: TempoMap::new(120.0, Vec::new()).expect("a flat tempo map"),
            end_beat: 64.0,
            audible_lane_mask: 0b111,
            limiter_enabled: true,
            compressor_enabled: false,
            clips: vec![TimelineRenderClip {
                tempo_matching_enabled: true,
                id: 1,
                lane: 0,
                file_path: String::new(),
                source_bpm: 120.0,
                first_beat_ms: 0,
                anchor_beat: first_beat,
                visual_start_beat: first_beat,
                duration_beats: 32.0,
                trim_start_beats: 0.0,
                trim_end_beats: 0.0,
                printed_stereo: false,
                is_sidechain_key: false,
                ducks_under_key: false,
                eq_settings: None,
            }],
            volume_nodes: Vec::new(),
            pan_nodes: Vec::new(),
            filter_nodes: Vec::new(),
            reverb_nodes: Vec::new(),
            flanger_nodes: Vec::new(),
            bitcrush_nodes: Vec::new(),
            delay_nodes: Vec::new(),
        };

        // Huit temps à 120 BPM font quatre secondes : c'est ce que le bounce
        // doit écarter plutôt que d'exporter du silence.
        assert!((first_audible_seconds(&plan(8.0)) - 4.0).abs() < 1.0e-9);
        // Un mix qui commence au premier temps n'a rien à écarter.
        assert_eq!(first_audible_seconds(&plan(0.0)), 0.0);
    }

    #[test]
    fn the_dither_repeats_so_two_bounces_of_one_mix_match() {
        let first: Vec<f32> = {
            let mut d = TriangularDither::new();
            (0..64).map(|_| d.next()).collect()
        };
        let second: Vec<f32> = {
            let mut d = TriangularDither::new();
            (0..64).map(|_| d.next()).collect()
        };
        assert_eq!(first, second);
    }
}

#[cfg(test)]
mod mp3_tests {
    use super::*;

    /// Ce que l'en-tête d'une trame MP3 annonce réellement.
    ///
    /// Quatre octets, et ils suffisent à démentir ou confirmer les réglages :
    /// un débit, une fréquence et un mode qui ne seraient pas ceux demandés
    /// expliqueraient à eux seuls une perte audible.
    #[derive(Debug, PartialEq)]
    struct FrameHeader {
        bitrate_kbps: u32,
        sample_rate: u32,
        channel_mode: &'static str,
    }

    fn first_frame_header(bytes: &[u8]) -> Option<FrameHeader> {
        const BITRATES: [u32; 15] = [
            0, 32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320,
        ];
        const RATES: [u32; 3] = [44_100, 48_000, 32_000];
        let mut index = 0;
        while index + 4 <= bytes.len() {
            let head = &bytes[index..index + 4];
            // Synchronisation, MPEG-1, Layer III.
            let synced = head[0] == 0xFF && (head[1] & 0xE0) == 0xE0;
            if synced && (head[1] & 0x18) == 0x18 && (head[1] & 0x06) == 0x02 {
                let bitrate = BITRATES[usize::from(head[2] >> 4)];
                let rate = RATES[usize::from((head[2] >> 2) & 0b11).min(2)];
                let mode = match (head[3] >> 6) & 0b11 {
                    0 => "stereo",
                    1 => "joint",
                    2 => "dual",
                    _ => "mono",
                };
                if bitrate > 0 {
                    return Some(FrameHeader {
                        bitrate_kbps: bitrate,
                        sample_rate: rate,
                        channel_mode: mode,
                    });
                }
            }
            index += 1;
        }
        None
    }

    fn encode_seconds(seconds: f32) -> Vec<u8> {
        let frames = (BOUNCE_SAMPLE_RATE as f32 * seconds) as usize;
        let mut out: Vec<u8> = Vec::new();
        let mut sink = Mp3Sink {
            writer: &mut out,
            encoder: build_mp3_encoder().expect("the encoder should start"),
            left: Vec::with_capacity(MP3_BLOCK_FRAMES),
            right: Vec::with_capacity(MP3_BLOCK_FRAMES),
            encoded: Vec::new(),
        };
        for index in 0..frames {
            let t = index as f32 / BOUNCE_SAMPLE_RATE as f32;
            // Un grave franc et un aigu discret, pour que les deux se voient.
            let low = (std::f32::consts::TAU * 60.0 * t).sin() * 0.6;
            let high = (std::f32::consts::TAU * 9_000.0 * t).sin() * 0.15;
            sink.write_frame(&[low + high, low + high])
                .expect("a frame should encode");
        }
        sink.finish(frames).expect("the stream should close");
        out
    }

    /// Encode un ton pur, le redécode, et rend son niveau efficace.
    ///
    /// La mesure saute le début : encodeur et décodeur ajoutent chacun leur
    /// retard, et les premières dizaines de millisecondes ne sont pas du
    /// signal mais du remplissage.
    fn round_trip_rms(hz: f32, quality: Quality) -> f32 {
        use std::io::Cursor;

        let frames = BOUNCE_SAMPLE_RATE as usize * 2;
        let mut bytes: Vec<u8> = Vec::new();
        {
            let mut builder = Builder::new().expect("a builder");
            builder.set_num_channels(2).unwrap();
            builder.set_sample_rate(BOUNCE_SAMPLE_RATE).unwrap();
            builder.set_brate(Bitrate::Kbps320).unwrap();
            builder.set_mode(Mode::Stereo).unwrap();
            builder.set_quality(quality).unwrap();
            let mut sink = Mp3Sink {
                writer: &mut bytes,
                encoder: builder.build().expect("an encoder"),
                left: Vec::with_capacity(MP3_BLOCK_FRAMES),
                right: Vec::with_capacity(MP3_BLOCK_FRAMES),
                encoded: Vec::new(),
            };
            for index in 0..frames {
                let t = index as f32 / BOUNCE_SAMPLE_RATE as f32;
                let value = (std::f32::consts::TAU * hz * t).sin() * 0.5;
                sink.write_frame(&[value, value]).expect("a frame");
            }
            sink.finish(frames).expect("a closed stream");
        }

        let decoder = rodio::Decoder::new(Cursor::new(bytes)).expect("the MP3 should decode");
        let decoded: Vec<f32> = decoder.collect();
        let skip = BOUNCE_SAMPLE_RATE as usize / 2;
        let window: Vec<f32> = decoded
            .iter()
            .skip(skip)
            .take(BOUNCE_SAMPLE_RATE as usize)
            .copied()
            .collect();
        assert!(!window.is_empty(), "rien n'est ressorti du décodeur");
        (window.iter().map(|v| v * v).sum::<f32>() / window.len() as f32).sqrt()
    }

    /// Un 320 CBR doit rendre un ton pur à son niveau, grave comme aigu.
    ///
    /// Le niveau efficace d'une sinusoïde d'amplitude 0,5 vaut 0,3536. Une
    /// perte franche à 60 Hz serait le symptôme que Sébastien décrit, et elle
    /// ne s'expliquerait pas par la compression.
    /// Du matériel large bande, plus proche d'un mix qu'un ton pur.
    fn programme_material(frames: usize) -> Vec<[f32; 2]> {
        let mut state = 0x1234_5678_u32;
        let mut noise = || {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            (state as f32 / u32::MAX as f32) * 2.0 - 1.0
        };
        (0..frames)
            .map(|index| {
                let t = index as f32 / BOUNCE_SAMPLE_RATE as f32;
                // Un grave soutenu, une frappe périodique, et du bruit.
                let bass = (std::f32::consts::TAU * 55.0 * t).sin() * 0.35;
                let beat = if index % 22_050 < 400 {
                    noise() * 0.5
                } else {
                    0.0
                };
                let air = noise() * 0.05;
                let left = (bass + beat + air).clamp(-1.0, 1.0);
                let right = (bass + beat + air * 0.8).clamp(-1.0, 1.0);
                [left, right]
            })
            .collect()
    }

    /// L'énergie sous 200 Hz et au-dessus de 8 kHz, par filtrage à un pôle.
    fn band_energies(samples: &[f32]) -> (f32, f32) {
        let rate = BOUNCE_SAMPLE_RATE as f32;
        let coefficient = |hz: f32| (-std::f32::consts::TAU * hz / rate).exp();
        let (low_c, high_c) = (coefficient(200.0), coefficient(8_000.0));
        let (mut low, mut high) = (0.0_f32, 0.0_f32);
        let (mut low_sum, mut high_sum) = (0.0_f64, 0.0_f64);
        for &sample in samples {
            low = sample * (1.0 - low_c) + low * low_c;
            high = sample * (1.0 - high_c) + high * high_c;
            low_sum += f64::from(low * low);
            high_sum += f64::from((sample - high) * (sample - high));
        }
        let n = samples.len().max(1) as f64;
        ((low_sum / n).sqrt() as f32, (high_sum / n).sqrt() as f32)
    }

    #[test]
    #[ignore = "decoder comparison for learned beat analysis, not a bounce quality test"]
    fn profile_hot_mp3_decoders() {
        let path = std::env::temp_dir().join(format!("mixcanvas-hot-{}.mp3", uuid::Uuid::new_v4()));
        let mut bytes = Vec::new();
        let mut sink = Mp3Sink {
            writer: &mut bytes,
            encoder: build_mp3_encoder().unwrap(),
            left: Vec::new(),
            right: Vec::new(),
            encoded: Vec::new(),
        };
        let frames = BOUNCE_SAMPLE_RATE as usize * 2;
        for i in 0..frames {
            let v = if i % 100 < 50 { 0.999 } else { -0.999 };
            sink.write_frame(&[v, v]).unwrap();
        }
        sink.finish(frames).unwrap();
        std::fs::write(&path, bytes).unwrap();
        let a = crate::audio::open_audio_decoder(&path)
            .unwrap()
            .collect::<Vec<_>>();
        let b = beat_this::load_audio(&path, BOUNCE_SAMPLE_RATE).unwrap();
        std::fs::remove_file(&path).unwrap();
        let mismatch = a
            .chunks_exact(2)
            .zip(&b.samples)
            .filter(|(f, x)| (f[0] + f[1]) * 0.5 != **x)
            .count();
        eprintln!(
            "hot MP3: Rodio={} BeatThis={} different={mismatch}",
            a.len() / 2,
            b.samples.len()
        );
    }

    /// La comparaison que fait l'oreille : le même mix, en WAV et en MP3.
    ///
    /// Le grave est ce que Sébastien dit perdre. S'il manque ici, le défaut
    /// est chez nous; s'il est là, c'est ailleurs qu'il faut chercher.
    #[test]
    fn the_mp3_keeps_the_same_low_and_high_energy_as_the_wav() {
        use std::io::Cursor;

        let frames = BOUNCE_SAMPLE_RATE as usize * 3;
        let material = programme_material(frames);

        // La voie WAV, sans quantifier : c'est la référence.
        let reference: Vec<f32> = material.iter().flat_map(|f| [f[0], f[1]]).collect();

        let mut bytes: Vec<u8> = Vec::new();
        {
            let mut sink = Mp3Sink {
                writer: &mut bytes,
                encoder: build_mp3_encoder().expect("an encoder"),
                left: Vec::with_capacity(MP3_BLOCK_FRAMES),
                right: Vec::with_capacity(MP3_BLOCK_FRAMES),
                encoded: Vec::new(),
            };
            for frame in &material {
                sink.write_frame(frame).expect("a frame");
            }
            sink.finish(frames).expect("a closed stream");
        }
        let decoder = rodio::Decoder::new(Cursor::new(bytes)).expect("the MP3 should decode");
        let decoded: Vec<f32> = decoder.collect();

        let skip = BOUNCE_SAMPLE_RATE as usize;
        let take = BOUNCE_SAMPLE_RATE as usize;
        let cut = |data: &[f32]| {
            data.iter()
                .skip(skip)
                .take(take)
                .copied()
                .collect::<Vec<_>>()
        };
        let (wav_low, wav_high) = band_energies(&cut(&reference));
        let (mp3_low, mp3_high) = band_energies(&cut(&decoded));

        let low_db = 20.0 * (mp3_low / wav_low).log10();
        let high_db = 20.0 * (mp3_high / wav_high).log10();
        println!("grave : {low_db:+.2} dB   aigu : {high_db:+.2} dB");
        assert!(
            low_db.abs() < 1.0,
            "le grave du MP3 s'écarte de {low_db:+.2} dB du WAV"
        );
        assert!(
            high_db.abs() < 3.0,
            "l'aigu du MP3 s'écarte de {high_db:+.2} dB du WAV"
        );
    }

    #[test]
    fn a_pure_tone_survives_the_round_trip_at_every_frequency() {
        let expected = 0.5 / std::f32::consts::SQRT_2;
        for hz in [40.0, 60.0, 120.0, 1_000.0, 9_000.0, 14_000.0] {
            let rms = round_trip_rms(hz, Quality::Best);
            let db = 20.0 * (rms / expected).log10();
            assert!(
                db > -1.5,
                "{hz} Hz ressort {db:.2} dB sous son niveau (rms {rms:.4})"
            );
        }
    }

    #[test]
    fn the_encoder_writes_what_the_dialog_promises() {
        let bytes = encode_seconds(0.5);
        assert!(!bytes.is_empty(), "l'encodeur n'a rien écrit");
        let header = first_frame_header(&bytes).expect("a readable MPEG-1 Layer III frame");
        assert_eq!(
            header,
            FrameHeader {
                bitrate_kbps: 320,
                sample_rate: 44_100,
                channel_mode: "stereo",
            }
        );
    }

    /// Un demi-seconde à 320 kbit/s pèse environ vingt kilo-octets.
    ///
    /// Bien moins voudrait dire que des blocs se perdent en route — ce qui
    /// s'entendrait comme une perte de matière, pas comme de la compression.
    #[test]
    fn the_stream_weighs_what_its_bitrate_says() {
        let bytes = encode_seconds(1.0);
        let expected = 320_000 / 8;
        let ratio = bytes.len() as f64 / f64::from(expected);
        assert!(
            (0.9..1.1).contains(&ratio),
            "une seconde pèse {} octets, soit {ratio:.2} fois les {expected} attendus",
            bytes.len()
        );
    }
}
