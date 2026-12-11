use mastering_core::config::Config;
use mastering_core::types::*;
use std::io::Write;
use tempfile::NamedTempFile;

fn create_test_wav() -> NamedTempFile {
    let mut file = NamedTempFile::with_suffix(".wav").unwrap();

    let sample_rate: u32 = 44100;
    let channels: u16 = 2;
    let bits_per_sample: u16 = 16;
    let num_samples: u32 = sample_rate * 2; // 2 seconds
    let data_size: u32 = num_samples * channels as u32 * (bits_per_sample / 8) as u32;
    let file_size: u32 = 36 + data_size;

    // RIFF header
    file.write_all(b"RIFF").unwrap();
    file.write_all(&file_size.to_le_bytes()).unwrap();
    file.write_all(b"WAVE").unwrap();

    // fmt chunk
    file.write_all(b"fmt ").unwrap();
    file.write_all(&16u32.to_le_bytes()).unwrap(); // chunk size
    file.write_all(&1u16.to_le_bytes()).unwrap(); // PCM
    file.write_all(&channels.to_le_bytes()).unwrap();
    file.write_all(&sample_rate.to_le_bytes()).unwrap();
    let byte_rate = sample_rate * channels as u32 * (bits_per_sample / 8) as u32;
    file.write_all(&byte_rate.to_le_bytes()).unwrap();
    let block_align = channels * (bits_per_sample / 8);
    file.write_all(&block_align.to_le_bytes()).unwrap();
    file.write_all(&bits_per_sample.to_le_bytes()).unwrap();

    // data chunk
    file.write_all(b"data").unwrap();
    file.write_all(&data_size.to_le_bytes()).unwrap();

    // Write a 440Hz sine wave
    for i in 0..num_samples {
        let t = i as f64 / sample_rate as f64;
        let sample_l = (16000.0 * (2.0 * std::f64::consts::PI * 440.0 * t).sin()) as i16;
        let sample_r = (14000.0 * (2.0 * std::f64::consts::PI * 660.0 * t).sin()) as i16;
        file.write_all(&sample_l.to_le_bytes()).unwrap();
        file.write_all(&sample_r.to_le_bytes()).unwrap();
    }

    file.flush().unwrap();
    file
}

#[test]
fn test_config_defaults() {
    let config = Config::default();
    assert_eq!(config.general.default_backend, Backend::Auto);
    assert_eq!(config.general.default_bit_depth, 24);
    assert_eq!(config.general.target_lufs, -14.0);
    assert_eq!(config.ai.default_provider, AiProvider::Ollama);
}

#[test]
fn test_config_roundtrip() {
    let config = Config::default();
    let toml_str = toml::to_string_pretty(&config).unwrap();
    let parsed: Config = toml::from_str(&toml_str).unwrap();
    assert_eq!(parsed.general.default_backend, Backend::Auto);
    assert_eq!(parsed.ai.ollama.model, "llama3");
}

#[test]
fn test_backend_parsing() {
    assert_eq!("auto".parse::<Backend>().unwrap(), Backend::Auto);
    assert_eq!("native".parse::<Backend>().unwrap(), Backend::Native);
    assert_eq!(
        "matchering".parse::<Backend>().unwrap(),
        Backend::Matchering
    );
    assert_eq!("ai".parse::<Backend>().unwrap(), Backend::Ai);
    assert_eq!("local-ml".parse::<Backend>().unwrap(), Backend::LocalMl);
    assert!("invalid".parse::<Backend>().is_err());
}

#[test]
fn test_ai_provider_parsing() {
    assert_eq!("ollama".parse::<AiProvider>().unwrap(), AiProvider::Ollama);
    assert_eq!(
        "keyhanstudio".parse::<AiProvider>().unwrap(),
        AiProvider::KeyhanStudio
    );
    assert_eq!("openai".parse::<AiProvider>().unwrap(), AiProvider::OpenAi);
    assert_eq!(
        "anthropic".parse::<AiProvider>().unwrap(),
        AiProvider::Anthropic
    );
    assert_eq!(
        "claude".parse::<AiProvider>().unwrap(),
        AiProvider::Anthropic
    );
    assert_eq!(
        "lmstudio".parse::<AiProvider>().unwrap(),
        AiProvider::LmStudio
    );
    assert_eq!(
        "lm_studio".parse::<AiProvider>().unwrap(),
        AiProvider::LmStudio
    );
}

#[test]
fn test_preset_values() {
    assert_eq!(Preset::Streaming.target_lufs(), -14.0);
    assert_eq!(Preset::Cd.target_lufs(), -9.0);
    assert_eq!(Preset::Vinyl.target_lufs(), -12.0);
    assert_eq!(Preset::Loud.target_lufs(), -6.0);
}

#[tokio::test]
async fn test_audio_analysis() {
    let wav_file = create_test_wav();

    let analysis = mastering_core::analysis::analyze_file(wav_file.path())
        .await
        .unwrap();

    assert_eq!(analysis.metadata.sample_rate, 44100);
    assert_eq!(analysis.metadata.channels, 2);
    assert!((analysis.metadata.duration_secs - 2.0).abs() < 0.1);

    // LUFS should be reasonable for our test tone
    assert!(analysis.lufs_integrated > -20.0);
    assert!(analysis.lufs_integrated < 0.0);

    // Peak should be below 0 dB
    assert!(analysis.peak_db < 0.0);

    // Stereo width should be ~1.0 for uncorrelated stereo
    assert!(analysis.stereo_width > 0.5);
}

#[test]
fn test_mastering_job_output_path() {
    use mastering_core::pipeline::MasteringJob;
    use std::path::PathBuf;

    let config = Config::default();
    let job = MasteringJob {
        input_path: PathBuf::from("/tmp/my_song.wav"),
        output_path: None,
        reference_path: None,
        backend: Backend::Auto,
        ai_provider: None,
        lmstudio_model: None,
        bit_depth: None,
        format: None,
        target_lufs: None,
        no_limiter: false,
        preset: None,
        dry_run: false,
    };

    let output = job.resolved_output_path(&config);
    assert_eq!(output, PathBuf::from("/tmp/my_song_mastered.wav"));
}

#[test]
fn test_mastering_job_auto_backend() {
    use mastering_core::pipeline::MasteringJob;
    use std::path::PathBuf;

    let job_no_ref = MasteringJob {
        input_path: PathBuf::from("song.wav"),
        output_path: None,
        reference_path: None,
        backend: Backend::Auto,
        ai_provider: None,
        lmstudio_model: None,
        bit_depth: None,
        format: None,
        target_lufs: None,
        no_limiter: false,
        preset: None,
        dry_run: false,
    };
    assert_eq!(job_no_ref.resolved_backend(), Backend::Native);

    let job_with_ref = MasteringJob {
        input_path: PathBuf::from("song.wav"),
        output_path: None,
        reference_path: Some(PathBuf::from("ref.wav")),
        backend: Backend::Auto,
        ai_provider: None,
        lmstudio_model: None,
        bit_depth: None,
        format: None,
        target_lufs: None,
        no_limiter: false,
        preset: None,
        dry_run: false,
    };
    assert_eq!(job_with_ref.resolved_backend(), Backend::Matchering);
}

#[test]
fn test_audio_format_parsing() {
    use std::str::FromStr;

    assert_eq!(AudioFormat::from_str("wav").unwrap(), AudioFormat::Wav);
    assert_eq!(AudioFormat::from_str("WAV").unwrap(), AudioFormat::Wav);
    assert_eq!(AudioFormat::from_str("flac").unwrap(), AudioFormat::Flac);
    assert_eq!(AudioFormat::from_str("mp3").unwrap(), AudioFormat::Mp3);
    assert_eq!(AudioFormat::from_str("aif").unwrap(), AudioFormat::Aiff);
    assert_eq!(AudioFormat::from_str("AIFF").unwrap(), AudioFormat::Aiff);
    assert_eq!(AudioFormat::from_str("aac").unwrap(), AudioFormat::Aac);
    assert_eq!(AudioFormat::from_str("m4a").unwrap(), AudioFormat::Aac);
    assert!(AudioFormat::from_str("invalid").is_err());
}

#[test]
fn test_config_with_custom_values() {
    let mut config = Config::default();
    config.general.target_lufs = -16.0;
    config.general.default_bit_depth = 16;

    assert_eq!(config.general.target_lufs, -16.0);
    assert_eq!(config.general.default_bit_depth, 16);
}

#[test]
fn test_preset_descriptions() {
    assert!(Preset::Streaming.description().contains("streaming"));
    assert!(Preset::Cd.description().contains("CD"));
    assert!(Preset::Vinyl.description().contains("Vinyl"));
    assert!(Preset::Loud.description().contains("loud"));
}

#[test]
fn test_mastering_job_with_preset() {
    use mastering_core::pipeline::MasteringJob;
    use std::path::PathBuf;

    let job = MasteringJob {
        input_path: PathBuf::from("song.wav"),
        output_path: None,
        reference_path: None,
        backend: Backend::Auto,
        ai_provider: None,
        lmstudio_model: None,
        bit_depth: None,
        format: None,
        target_lufs: None,
        no_limiter: false,
        preset: Some(Preset::Vinyl),
        dry_run: false,
    };

    // Preset should be Vinyl
    assert_eq!(job.preset, Some(Preset::Vinyl));
}

#[test]
fn test_backend_display() {
    assert_eq!(Backend::Auto.to_string(), "auto");
    assert_eq!(Backend::Native.to_string(), "native");
    assert_eq!(Backend::Matchering.to_string(), "matchering");
    assert_eq!(Backend::Ai.to_string(), "ai");
    assert_eq!(Backend::LocalMl.to_string(), "local-ml");
}

#[tokio::test]
async fn test_native_pipeline_renders_and_verifies_wav() {
    use mastering_core::pipeline::{self, MasteringJob};

    let input = create_test_wav();
    let output_dir = tempfile::tempdir().unwrap();
    let output = output_dir.path().join("mastered.wav");
    let job = MasteringJob {
        input_path: input.path().to_path_buf(),
        output_path: Some(output.clone()),
        reference_path: None,
        backend: Backend::Native,
        ai_provider: None,
        lmstudio_model: None,
        bit_depth: Some(24),
        format: Some(AudioFormat::Wav),
        target_lufs: Some(-14.0),
        no_limiter: false,
        preset: None,
        dry_run: false,
    };

    let result = pipeline::run(&job, &Config::default()).await.unwrap();
    let post = result
        .post_analysis
        .expect("delivered file should be verified");
    assert!(output.exists());
    assert_eq!(result.backend_used, "native");
    assert!(post.true_peak_db <= -0.9);
    assert!((post.lufs_integrated - (-14.0)).abs() <= 1.0);
    assert_eq!(std::fs::read_dir(output_dir.path()).unwrap().count(), 1);
}

#[tokio::test]
async fn test_native_pipeline_converts_and_verifies_mp3() {
    use mastering_core::pipeline::{self, MasteringJob};

    if std::process::Command::new("ffmpeg")
        .arg("-version")
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_err()
    {
        eprintln!("skipping MP3 conversion test because ffmpeg is unavailable");
        return;
    }

    let input = create_test_wav();
    let output_dir = tempfile::tempdir().unwrap();
    let output = output_dir.path().join("mastered.mp3");
    let job = MasteringJob {
        input_path: input.path().to_path_buf(),
        output_path: Some(output.clone()),
        reference_path: None,
        backend: Backend::Native,
        ai_provider: None,
        lmstudio_model: None,
        bit_depth: Some(24),
        format: Some(AudioFormat::Mp3),
        target_lufs: Some(-14.0),
        no_limiter: false,
        preset: None,
        dry_run: false,
    };

    let result = pipeline::run(&job, &Config::default()).await.unwrap();
    let post = result
        .post_analysis
        .expect("encoded delivery should be verified");
    assert!(output.exists());
    assert_eq!(post.metadata.format, "MP3");
    assert_eq!(post.metadata.path, output);
    assert!(post.true_peak_db <= -0.85);
}

#[tokio::test]
async fn test_album_pipeline_publishes_complete_verified_set() {
    use mastering_core::album::{self, AlbumJob};

    let first = create_test_wav();
    let second = create_test_wav();
    let output_dir = tempfile::tempdir().unwrap();
    let job = AlbumJob {
        input_paths: vec![first.path().to_path_buf(), second.path().to_path_buf()],
        output_directory: output_dir.path().to_path_buf(),
        reference_path: None,
        backend: Backend::Native,
        ai_provider: None,
        bit_depth: Some(24),
        format: Some(AudioFormat::Wav),
        target_lufs: Some(-14.0),
        no_limiter: false,
        preset: None,
        max_relative_offset_lu: 1.5,
        track_offsets_lu: vec![0.0, 0.0],
    };

    let result = album::run(&job, &Config::default()).await.unwrap();
    assert_eq!(result.tracks.len(), 2);
    assert!(result
        .tracks
        .iter()
        .all(|track| track.result.output_path.exists()));
    assert!(result.report_path.exists());
    assert!(result.tracks.iter().all(|track| track.sha256.len() == 64));
    assert!(result
        .tracks
        .iter()
        .all(
            |track| track.result.post_analysis.as_ref().is_some_and(|analysis| {
                analysis.metadata.path == track.result.output_path && analysis.true_peak_db <= -0.85
            })
        ));
    assert!(std::fs::read_dir(output_dir.path())
        .unwrap()
        .all(|entry| !entry
            .unwrap()
            .file_name()
            .to_string_lossy()
            .starts_with(".audiomaster-album")));
}

#[tokio::test]
async fn test_aiff_and_aac_delivery_paths() {
    use mastering_core::pipeline::{self, MasteringJob};

    if std::process::Command::new("ffmpeg")
        .arg("-version")
        .output()
        .is_err()
    {
        eprintln!("skipping delivery codec test because ffmpeg is unavailable");
        return;
    }
    for (format, extension) in [(AudioFormat::Aiff, "aiff"), (AudioFormat::Aac, "m4a")] {
        let input = create_test_wav();
        let output_dir = tempfile::tempdir().unwrap();
        let output = output_dir.path().join(format!("mastered.{extension}"));
        let job = MasteringJob {
            input_path: input.path().to_path_buf(),
            output_path: Some(output.clone()),
            reference_path: None,
            backend: Backend::Native,
            ai_provider: None,
            lmstudio_model: None,
            bit_depth: Some(24),
            format: Some(format),
            target_lufs: Some(-14.0),
            no_limiter: false,
            preset: None,
            dry_run: false,
        };
        let result = pipeline::run(&job, &Config::default()).await.unwrap();
        assert!(output.exists());
        assert!(result.post_analysis.is_some());
    }
}

#[tokio::test]
async fn test_pipeline_rejects_format_extension_mismatch_before_render() {
    use mastering_core::pipeline::{self, MasteringJob};

    let input = create_test_wav();
    let output_dir = tempfile::tempdir().unwrap();
    let output = output_dir.path().join("wrong-extension.flac");
    let job = MasteringJob {
        input_path: input.path().to_path_buf(),
        output_path: Some(output.clone()),
        reference_path: None,
        backend: Backend::Native,
        ai_provider: None,
        lmstudio_model: None,
        bit_depth: Some(24),
        format: Some(AudioFormat::Mp3),
        target_lufs: Some(-14.0),
        no_limiter: false,
        preset: None,
        dry_run: false,
    };

    let error = pipeline::run(&job, &Config::default()).await.unwrap_err();
    assert!(error.to_string().contains("extension"));
    assert!(!output.exists());
}

#[tokio::test]
async fn pipeline_requires_overwrite_authorization_and_preserves_existing_file() {
    use mastering_core::pipeline::{self, MasteringJob};

    let input = create_test_wav();
    let output_dir = tempfile::tempdir().unwrap();
    let output = output_dir.path().join("existing.wav");
    std::fs::write(&output, b"existing delivery").unwrap();
    let job = MasteringJob {
        input_path: input.path().to_path_buf(),
        output_path: Some(output.clone()),
        reference_path: None,
        backend: Backend::Native,
        ai_provider: None,
        lmstudio_model: None,
        bit_depth: Some(24),
        format: Some(AudioFormat::Wav),
        target_lufs: Some(-14.0),
        no_limiter: false,
        preset: None,
        dry_run: false,
    };
    let error = pipeline::run(&job, &Config::default()).await.unwrap_err();
    assert!(error.to_string().contains("overwrite confirmation"));
    assert_eq!(std::fs::read(&output).unwrap(), b"existing delivery");
}

#[tokio::test]
async fn cancelled_job_never_publishes_output() {
    use mastering_core::control::ProcessingControl;
    use mastering_core::pipeline::{self, MasteringJob};

    let input = create_test_wav();
    let output_dir = tempfile::tempdir().unwrap();
    let output = output_dir.path().join("cancelled.wav");
    let job = MasteringJob {
        input_path: input.path().to_path_buf(),
        output_path: Some(output.clone()),
        reference_path: None,
        backend: Backend::Native,
        ai_provider: None,
        lmstudio_model: None,
        bit_depth: Some(24),
        format: Some(AudioFormat::Wav),
        target_lufs: Some(-14.0),
        no_limiter: false,
        preset: None,
        dry_run: false,
    };
    let control = ProcessingControl::default();
    control.cancel();
    let error = pipeline::run_with_control(&job, &Config::default(), control)
        .await
        .unwrap_err();
    assert!(error.to_string().contains("cancelled"));
    assert!(!output.exists());
}

#[tokio::test]
async fn unicode_output_path_is_supported() {
    use mastering_core::pipeline::{self, MasteringJob};

    let input = create_test_wav();
    let output_dir = tempfile::tempdir().unwrap();
    let output = output_dir.path().join("Müzik_日本語_🎵.wav");
    let job = MasteringJob {
        input_path: input.path().to_path_buf(),
        output_path: Some(output.clone()),
        reference_path: None,
        backend: Backend::Native,
        ai_provider: None,
        lmstudio_model: None,
        bit_depth: Some(24),
        format: Some(AudioFormat::Wav),
        target_lufs: Some(-14.0),
        no_limiter: false,
        preset: None,
        dry_run: false,
    };
    pipeline::run(&job, &Config::default()).await.unwrap();
    assert!(output.exists());
}

#[test]
fn test_ai_provider_display() {
    assert_eq!(AiProvider::Ollama.to_string(), "ollama");
    assert_eq!(AiProvider::OpenAi.to_string(), "openai");
    assert_eq!(AiProvider::Anthropic.to_string(), "anthropic");
    assert_eq!(AiProvider::KeyhanStudio.to_string(), "keyhanstudio");
}

#[test]
fn test_multiple_config_updates() {
    let mut config = Config::default();

    // Update multiple fields
    config.general.target_lufs = -18.0;
    config.ai.default_provider = AiProvider::OpenAi;
    config.backends.matchering.python_path = "python3.10".to_string();

    assert_eq!(config.general.target_lufs, -18.0);
    assert_eq!(config.ai.default_provider, AiProvider::OpenAi);
    assert_eq!(config.backends.matchering.python_path, "python3.10");
}

#[tokio::test]
async fn test_analysis_with_short_audio() {
    // Create a very short audio file (0.1 seconds)
    let mut file = NamedTempFile::with_suffix(".wav").unwrap();

    let sample_rate: u32 = 44100;
    let channels: u16 = 2;
    let bits_per_sample: u16 = 16;
    let num_samples: u32 = sample_rate / 10; // 0.1 seconds
    let data_size: u32 = num_samples * channels as u32 * (bits_per_sample / 8) as u32;
    let file_size: u32 = 36 + data_size;

    // Write WAV header
    file.write_all(b"RIFF").unwrap();
    file.write_all(&file_size.to_le_bytes()).unwrap();
    file.write_all(b"WAVE").unwrap();
    file.write_all(b"fmt ").unwrap();
    file.write_all(&16u32.to_le_bytes()).unwrap();
    file.write_all(&1u16.to_le_bytes()).unwrap();
    file.write_all(&channels.to_le_bytes()).unwrap();
    file.write_all(&sample_rate.to_le_bytes()).unwrap();
    let byte_rate = sample_rate * channels as u32 * (bits_per_sample / 8) as u32;
    file.write_all(&byte_rate.to_le_bytes()).unwrap();
    let block_align = channels * (bits_per_sample / 8);
    file.write_all(&block_align.to_le_bytes()).unwrap();
    file.write_all(&bits_per_sample.to_le_bytes()).unwrap();
    file.write_all(b"data").unwrap();
    file.write_all(&data_size.to_le_bytes()).unwrap();

    // Write samples
    for i in 0..num_samples {
        let t = i as f64 / sample_rate as f64;
        let sample = (10000.0 * (2.0 * std::f64::consts::PI * 440.0 * t).sin()) as i16;
        file.write_all(&sample.to_le_bytes()).unwrap();
        file.write_all(&sample.to_le_bytes()).unwrap();
    }
    file.flush().unwrap();

    // Analysis should handle short audio gracefully
    let result = mastering_core::analysis::analyze_file(file.path()).await;
    assert!(result.is_ok(), "Should handle short audio files");

    let analysis = result.unwrap();
    assert!(analysis.metadata.duration_secs < 1.0);
}

/// Requires real Matchering and FFmpeg. Run explicitly in the Matchering CI job.
#[tokio::test]
#[ignore = "requires a configured Matchering Python environment and FFmpeg"]
async fn test_matchering_pipeline_delivers_verified_formats() {
    use mastering_core::backends::MasteringEngine;
    use mastering_core::pipeline::{self, MasteringJob};

    let fixtures = tempfile::tempdir().unwrap();
    let target = fixtures.path().join("target with spaces.wav");
    let reference = fixtures.path().join("reference.wav");
    for (path, amplitude, seed) in [(&target, "0.15", 42), (&reference, "0.45", 123)] {
        let noise = format!("anoisesrc=color=pink:amplitude={amplitude}:duration=20:seed={seed}");
        let result = std::process::Command::new("ffmpeg")
            .args(["-v", "error", "-f", "lavfi", "-i", &noise])
            .args(["-af", "pan=stereo|c0=c0|c1=0.8*c0", "-c:a", "pcm_s24le"])
            .arg(path)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
    }

    let mut config = Config::default();
    config.backends.matchering.python_path =
        std::env::var("MATCHERING_TEST_PYTHON").unwrap_or_else(|_| "python3".into());
    assert!(MasteringEngine::from_config(Backend::Matchering, &config)
        .check_available()
        .await
        .unwrap());

    // Verify the exact delivery after lossy encoding, not only the bridge WAV.
    for (format, extension, target_lufs) in [
        (AudioFormat::Wav, "wav", -20.0),
        (AudioFormat::Wav, "wav", -10.0),
        (AudioFormat::Mp3, "mp3", -14.0),
        (AudioFormat::Aac, "m4a", -14.0),
    ] {
        let output_dir = tempfile::tempdir().unwrap();
        let output = output_dir.path().join(format!("mastered.{extension}"));
        let job = MasteringJob {
            input_path: target.clone(),
            output_path: Some(output.clone()),
            reference_path: Some(reference.clone()),
            backend: Backend::Matchering,
            ai_provider: None,
            lmstudio_model: None,
            bit_depth: Some(24),
            format: Some(format),
            target_lufs: Some(target_lufs),
            no_limiter: false,
            preset: None,
            dry_run: false,
        };
        let result = pipeline::run(&job, &config).await.unwrap();
        assert_eq!(result.backend_used, "matchering");
        let post = result.post_analysis.unwrap();
        assert_eq!(post.metadata.path, output);
        assert_eq!(post.clipped_samples, 0);
        assert!((post.lufs_integrated - target_lufs).abs() <= 1.0);
        assert!(post.true_peak_db <= -1.0);
        assert_eq!(std::fs::read_dir(output_dir.path()).unwrap().count(), 1);

        let meter = std::process::Command::new("ffmpeg")
            .args(["-nostdin", "-hide_banner", "-nostats", "-i"])
            .arg(&output)
            .args([
                "-af",
                "loudnorm=I=-23:TP=-1:LRA=7:print_format=json",
                "-f",
                "null",
                "-",
            ])
            .output()
            .unwrap();
        assert!(meter.status.success());
        let log = String::from_utf8_lossy(&meter.stderr);
        let report: serde_json::Value =
            serde_json::from_str(&log[log.rfind('{').unwrap()..=log.rfind('}').unwrap()]).unwrap();
        let lufs: f64 = report["input_i"].as_str().unwrap().parse().unwrap();
        let peak: f64 = report["input_tp"].as_str().unwrap().parse().unwrap();
        assert!((lufs - target_lufs).abs() <= 1.0);
        assert!(peak <= -1.0);
        assert!((post.lufs_integrated - lufs).abs() < 0.01);
        assert!((post.true_peak_db - peak).abs() < 0.01);
    }
}

#[tokio::test]
async fn native_cancellation_during_verification_cleans_artifacts() {
    use mastering_core::control::ProcessingControl;
    use mastering_core::pipeline::{self, MasteringJob};
    use std::sync::{Arc, Mutex};

    let input = create_test_wav();
    let output_dir = tempfile::tempdir().unwrap();
    let output = output_dir.path().join("cancelled.wav");
    let job = MasteringJob {
        input_path: input.path().to_path_buf(),
        output_path: Some(output.clone()),
        reference_path: None,
        backend: Backend::Native,
        ai_provider: None,
        lmstudio_model: None,
        bit_depth: Some(24),
        format: Some(AudioFormat::Wav),
        target_lufs: Some(-14.0),
        no_limiter: false,
        preset: None,
        dry_run: false,
    };
    let holder = Arc::new(Mutex::new(None::<ProcessingControl>));
    let callback_holder = Arc::downgrade(&holder);
    let control = ProcessingControl::with_callback(move |progress| {
        if progress.stage == "verification" {
            if let Some(holder) = callback_holder.upgrade() {
                if let Some(control) = holder.lock().unwrap().take() {
                    control.cancel();
                }
            }
        }
    });
    *holder.lock().unwrap() = Some(control.clone());
    let error = pipeline::run_with_control(&job, &Config::default(), control)
        .await
        .unwrap_err();
    assert!(error.to_string().contains("cancelled"), "{error:#}");
    assert!(!output.exists());
    assert_eq!(std::fs::read_dir(output_dir.path()).unwrap().count(), 0);
}

#[tokio::test]
async fn auto_reports_unavailable_matchering_and_cleans_artifacts() {
    use mastering_core::pipeline::{self, MasteringJob};

    let input = create_test_wav();
    let reference = create_test_wav();
    let output_dir = tempfile::tempdir().unwrap();
    let output = output_dir.path().join("fallback.wav");
    let mut config = Config::default();
    config.backends.matchering.python_path = output_dir
        .path()
        .join("nonexistent-python")
        .to_string_lossy()
        .into_owned();
    let job = MasteringJob {
        input_path: input.path().to_path_buf(),
        output_path: Some(output.clone()),
        reference_path: Some(reference.path().to_path_buf()),
        backend: Backend::Auto,
        ai_provider: None,
        lmstudio_model: None,
        bit_depth: Some(24),
        format: Some(AudioFormat::Wav),
        target_lufs: Some(-14.0),
        no_limiter: false,
        preset: None,
        dry_run: false,
    };
    let result = pipeline::run(&job, &config).await.unwrap();
    assert_eq!(result.backend_used, "native/reference");
    assert!(result
        .warnings
        .iter()
        .any(|warning| { warning.message.contains("Auto fell back after: matchering") }));
    assert!(output.exists());
    assert_eq!(std::fs::read_dir(output_dir.path()).unwrap().count(), 1);
}
