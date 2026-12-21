use super::*;
use std::time::Instant;

fn fixtures() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/audio")
}

fn models() -> BeatModelPaths {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("resources/models");
    BeatModelPaths {
        mel: root.join("mel_spectrogram.onnx"),
        beats: root.join("beat_this_small.onnx"),
    }
}

#[test]
#[ignore = "compare the batch with a fresh tracker, requires both Beat This models"]
fn batch_matches_fresh_model_grid_and_waveform() {
    let paths = models();
    let click = fixtures().join("clicks-120bpm.flac");
    let wav = std::env::temp_dir().join(format!("mixcanvas-shift-{}.wav", uuid::Uuid::new_v4()));
    let mut signal = vec![0.0; 11_025];
    signal.extend(open_audio_decoder(&click).unwrap());
    crate::audio::stems::write_stereo_wav(&wav, &signal, &signal).unwrap();
    let mut batch = BatchAnalyzer::new(&paths);
    for (path, hint) in [(&click, None), (&wav, None), (&click, Some(120.0))] {
        let fresh = BatchAnalyzer::new(&paths).analyze(path, hint).unwrap();
        let actual = batch.analyze(path, hint).unwrap();
        assert!(batch.tracker.is_some());
        assert_eq!(actual.bpm, fresh.bpm);
        assert_eq!(actual.first_beat_ms, fresh.first_beat_ms);
        assert_eq!(actual.beats_ms, fresh.beats_ms);
        assert_eq!(actual.confidence, fresh.confidence);
        assert_eq!(
            serde_json::to_vec(&actual.waveform).unwrap(),
            serde_json::to_vec(&fresh.waveform).unwrap()
        );
        eprintln!(
            "hint={hint:?}: {} BPM, {} ms, {} beats",
            actual.bpm,
            actual.first_beat_ms,
            actual.beats_ms.len()
        );
    }
    std::fs::remove_file(wav).unwrap();
}

#[test]
#[ignore = "local timing and decoder comparison, requires both Beat This models"]
fn profile_analysis_stages() {
    for name in [
        "tagged-stereo.mp3",
        "clicks-120bpm.flac",
        "tagged-stereo.flac",
        "pcm24-stereo.wav",
        "float32-mono.wav",
    ] {
        let path = fixtures().join(name);
        let decoder = open_audio_decoder(&path).unwrap();
        let rate = decoder.sample_rate().get();
        let channels = decoder.channels().get() as usize;
        let samples: Vec<_> = decoder.collect();
        let mono: Vec<_> = samples
            .chunks(channels)
            .map(|frame| frame.iter().sum::<f32>() / channels as f32)
            .collect();
        let model = beat_this::load_audio(&path, rate).unwrap();
        let mismatch = mono
            .iter()
            .zip(&model.samples)
            .filter(|(a, b)| a != b)
            .count();
        eprintln!(
            "{name}: Rodio={} BeatThis={} different={mismatch}",
            mono.len(),
            model.samples.len()
        );
    }
    let path = fixtures().join("clicks-120bpm.flac");
    let models = models();
    let mut times = [const { Vec::new() }; 7];
    for _ in 0..5 {
        let t = Instant::now();
        let decoder = open_audio_decoder(&path).unwrap();
        let (rate, channels, duration) = (
            decoder.sample_rate().get(),
            decoder.channels().get(),
            decoder.total_duration().unwrap(),
        );
        let features =
            collect_audio_features(decoder, rate, channels, duration, WAVEFORM_BUCKET_COUNT);
        times[0].push(t.elapsed());
        let t = Instant::now();
        std::hint::black_box((
            onset_envelope(&features.energy),
            onset_envelope(&features.kick_energy),
        ));
        times[1].push(t.elapsed());
        let t = Instant::now();
        let mut tracker = BeatThis::new(&RtenRuntime, &models.mel, &models.beats).unwrap();
        times[2].push(t.elapsed());
        let t = Instant::now();
        let raw = beat_this::load_audio(&path, rate).unwrap();
        times[6].push(t.elapsed());
        let t = Instant::now();
        let input = beat_this::load_audio(&path, 22_050).unwrap();
        times[3].push(t.elapsed());
        let t = Instant::now();
        let first = tracker
            .analyze_audio(&input.samples, input.sample_rate)
            .unwrap();
        times[4].push(t.elapsed());
        let t = Instant::now();
        let second = tracker
            .analyze_audio(&raw.samples, raw.sample_rate)
            .unwrap();
        times[5].push(t.elapsed());
        assert_eq!(first.beats, second.beats);
        assert_eq!(first.downbeats, second.downbeats);
        assert!(first.beats.len() > 20);
    }
    for (name, mut timings) in [
        "features",
        "onsets",
        "load",
        "decode+resample",
        "inference",
        "reuse+resample",
        "decode+mono",
    ]
    .into_iter()
    .zip(times)
    {
        timings.sort();
        eprintln!("{name}: {:?}", timings[2]);
    }
}
