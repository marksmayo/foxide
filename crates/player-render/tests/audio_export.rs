#![cfg(feature = "desktop")]

use player_render::{AudioExportFormat, export_audio, export_audio_with_cancel};
use std::{
    fs,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

#[test]
fn export_refuses_to_replace_an_existing_file() {
    let scratch = tempfile::tempdir().unwrap();
    let source = scratch.path().join("source.wav");
    let destination = scratch.path().join("existing.wav");
    fs::write(&source, b"source audio").unwrap();
    fs::write(&destination, b"keep this file").unwrap();

    let result = export_audio(&source, &destination, AudioExportFormat::WavPcm16);

    assert!(result.unwrap_err().contains("already exists"));
    assert_eq!(fs::read(destination).unwrap(), b"keep this file");
}

#[test]
fn export_rejects_a_destination_with_the_wrong_extension_before_loading_the_engine() {
    let scratch = tempfile::tempdir().unwrap();
    let source = scratch.path().join("source.wav");
    let destination = scratch.path().join("output.flac");
    fs::write(&source, b"source audio").unwrap();

    let result = export_audio(&source, &destination, AudioExportFormat::WavPcm16);

    assert!(result.unwrap_err().contains(".wav destination"));
    assert!(!destination.exists());
}

#[test]
fn export_rejects_a_missing_source_before_loading_the_engine() {
    let scratch = tempfile::tempdir().unwrap();
    let source = scratch.path().join("missing.wav");
    let destination = scratch.path().join("output.wav");

    let result = export_audio(&source, &destination, AudioExportFormat::WavPcm16);

    assert!(result.unwrap_err().contains("existing local media file"));
    assert!(!destination.exists());
}

#[test]
#[ignore = "Requires libmpv encoding support; run in the audio-export CI workflow"]
fn native_audio_export_creates_playable_wav_and_flac_files() {
    let scratch = tempfile::tempdir().unwrap();
    let source = scratch.path().join("source.wav");
    write_test_wav(&source, 1);
    let wav = scratch.path().join("export.wav");
    let flac = scratch.path().join("export.flac");

    export_audio(&source, &wav, AudioExportFormat::WavPcm16).unwrap();
    export_audio(&source, &flac, AudioExportFormat::Flac).unwrap();

    let wav_bytes = fs::read(wav).unwrap();
    assert_eq!(&wav_bytes[..4], b"RIFF");
    assert_eq!(&wav_bytes[8..12], b"WAVE");
    assert!(wav_bytes.len() >= 44 + 44_100 * 2);
    let flac_bytes = fs::read(flac).unwrap();
    assert_eq!(&flac_bytes[..4], b"fLaC");
    assert!(flac_bytes.len() > 100);
    let output_samples = (wav_pcm16_samples(&wav_bytes), flac_samples(&flac_bytes));
    assert_eq!(output_samples, (44_100, 44_100));
}

#[test]
#[ignore = "Requires libmpv encoding support; run in the audio-export CI workflow"]
fn native_audio_export_cancels_an_active_flac_without_publishing_partial_output() {
    let scratch = tempfile::tempdir().unwrap();
    let source = scratch.path().join("long-source.wav");
    write_test_wav(&source, 5 * 60);
    let destination = scratch.path().join("cancelled.flac");
    let cancel = Arc::new(AtomicBool::new(false));
    let worker_cancel = cancel.clone();
    let worker_source = source.clone();
    let worker_destination = destination.clone();
    let worker = thread::spawn(move || {
        export_audio_with_cancel(
            &worker_source,
            &worker_destination,
            AudioExportFormat::Flac,
            &worker_cancel,
        )
    });

    let deadline = Instant::now() + Duration::from_secs(20);
    let mut observed_partial_output = false;
    while Instant::now() < deadline && !worker.is_finished() {
        observed_partial_output = fs::read_dir(scratch.path())
            .unwrap()
            .filter_map(Result::ok)
            .any(|entry| {
                let name = entry.file_name();
                name.to_string_lossy().starts_with(".foxide-audio-export-")
                    && entry.metadata().is_ok_and(|metadata| metadata.len() > 100)
            });
        if observed_partial_output {
            cancel.store(true, Ordering::Release);
            break;
        }
        thread::sleep(Duration::from_millis(10));
    }
    if !observed_partial_output {
        cancel.store(true, Ordering::Release);
    }

    let result = worker.join().unwrap();
    assert!(
        observed_partial_output,
        "libmpv did not create partial FLAC output before the export ended"
    );
    assert_eq!(result.unwrap_err(), "Audio export cancelled");
    assert!(!destination.exists());
    assert_eq!(fs::read_dir(scratch.path()).unwrap().count(), 1);
}

fn wav_pcm16_samples(bytes: &[u8]) -> u32 {
    let mut offset = 12;
    while offset + 8 <= bytes.len() {
        let chunk = &bytes[offset..offset + 4];
        let size = u32::from_le_bytes(bytes[offset + 4..offset + 8].try_into().unwrap());
        if chunk == b"data" {
            assert_eq!(size % 2, 0, "PCM16 data must contain complete samples");
            return size / 2;
        }
        offset += 8 + size as usize + (size as usize % 2);
    }
    panic!("WAV export has no data chunk");
}

fn flac_samples(bytes: &[u8]) -> u64 {
    assert_eq!(&bytes[..4], b"fLaC");
    assert_eq!(
        bytes[4] & 0x7f,
        0,
        "first FLAC metadata block must be STREAMINFO"
    );
    assert_eq!(u32::from_be_bytes([0, bytes[5], bytes[6], bytes[7]]), 34);
    let stream_info = u64::from_be_bytes(bytes[18..26].try_into().unwrap());
    stream_info & ((1_u64 << 36) - 1)
}

fn write_test_wav(path: &std::path::Path, duration_seconds: u32) {
    let sample_rate = 44_100u32;
    let samples = sample_rate * duration_seconds;
    let data_len = samples * 2;
    let mut bytes = Vec::with_capacity(44 + data_len as usize);
    bytes.extend_from_slice(b"RIFF");
    bytes.extend_from_slice(&(36 + data_len).to_le_bytes());
    bytes.extend_from_slice(b"WAVEfmt ");
    bytes.extend_from_slice(&16u32.to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&sample_rate.to_le_bytes());
    bytes.extend_from_slice(&(sample_rate * 2).to_le_bytes());
    bytes.extend_from_slice(&2u16.to_le_bytes());
    bytes.extend_from_slice(&16u16.to_le_bytes());
    bytes.extend_from_slice(b"data");
    bytes.extend_from_slice(&data_len.to_le_bytes());
    let mut noise = 0x1234_5678_u32;
    for _ in 0..samples {
        noise ^= noise << 13;
        noise ^= noise >> 17;
        noise ^= noise << 5;
        let sample = (noise >> 16) as i16;
        bytes.extend_from_slice(&sample.to_le_bytes());
    }
    fs::write(path, bytes).unwrap();
}
