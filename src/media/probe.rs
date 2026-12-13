use super::checked;
use crate::library::Library;
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use std::{path::Path, process::Command};

#[derive(Debug)]
pub struct MediaInfo {
    pub duration: u64,
    pub has_audio: bool,
}

fn parse_probe(bytes: &[u8]) -> Result<MediaInfo> {
    #[derive(Deserialize)]
    struct Probe {
        streams: Vec<Stream>,
        format: Format,
    }
    #[derive(Deserialize)]
    struct Stream {
        codec_type: String,
    }
    #[derive(Deserialize)]
    struct Format {
        duration: String,
    }
    let data: Probe = serde_json::from_slice(bytes)?;
    let seconds = data.format.duration.parse::<f64>()?;
    ensure!(
        seconds.is_finite() && seconds > 0.,
        "Invalid video duration"
    );
    ensure!(
        data.streams.iter().any(|s| s.codec_type == "video"),
        "No video track"
    );
    Ok(MediaInfo {
        duration: ((seconds * 1000.) as u64).max(1),
        has_audio: data.streams.iter().any(|s| s.codec_type == "audio"),
    })
}

pub fn probe(db: &Library, source: &Path) -> Result<MediaInfo> {
    let data = checked(
        Command::new(db.program("ffprobe").context("FFprobe is missing")?)
            .args([
                "-v",
                "error",
                "-show_entries",
                "format=duration:stream=codec_type",
                "-of",
                "json",
            ])
            .arg(source),
    )?;
    parse_probe(&data.stdout)
}

pub fn duration(db: &Library, source: &Path) -> Result<u64> {
    Ok(probe(db, source)?.duration)
}

#[test]
fn probe_distinguishes_preview_from_transcription() {
    let parse = |types: &[&str], duration: &str| {
        let streams: Vec<_> = types
            .iter()
            .map(|t| serde_json::json!({"codec_type":t}))
            .collect();
        parse_probe(
            serde_json::json!({"streams":streams,"format":{"duration":duration}})
                .to_string()
                .as_bytes(),
        )
    };
    let valid = parse(&["video", "audio"], "1.25").unwrap();
    assert_eq!(valid.duration, 1250);
    assert!(valid.has_audio);
    assert!(!parse(&["video", "subtitle"], "5").unwrap().has_audio);
    assert!(parse(&["audio"], "2").is_err());
    for duration in ["0", "-1", "NaN", "N/A", "inf"] {
        assert!(parse(&["video", "audio"], duration).is_err());
    }
    assert!(parse_probe(b"bad mp4").is_err());
}
