//! Native worker integration checks. These never fetch model weights.
use anyhow::Result;
use motarjem::{
    catalog::presets,
    library::{Library, Progress, Settings},
    media::generate,
};
use std::{fs, path::Path, sync::Mutex, time::Instant};

#[test]
fn packaged_engine_upgrades_and_repairs_offline() -> Result<()> {
    let Some(sha) = option_env!("MOTARJEM_WORKER_SHA") else {
        // Plain Cargo builds can run without a prepared engine.
        return Ok(());
    };
    let temp = tempfile::tempdir()?;
    let db = Library(temp.path().to_owned());
    let engine = db.path("caption");
    let install = || {
        db.install(
            "caption",
            Some(Path::new("target/native/caption.zip")),
            &Progress::default(),
        )
    };
    fs::create_dir(&engine)?;
    fs::write(engine.join(".complete"), "a".repeat(64))?;
    fs::write(engine.join("motarjem-worker.exe"), "old")?;
    install()?;
    assert_eq!(fs::read_to_string(engine.join(".complete"))?, sha);
    for file in [
        "LICENSE",
        "Intel-license.txt",
        "Intel-third-party-programs.txt",
        "Silero-LICENSE.txt",
        "Rust-NOTICES.txt",
        "msvcp140.dll",
        "msvcp140_1.dll",
        "vcruntime140.dll",
        "vcruntime140_1.dll",
    ] {
        assert!(fs::metadata(engine.join(file))?.len() > 0, "{file}");
    }
    fs::remove_file(engine.join("msvcp140_1.dll"))?;
    assert!(!db.ready("caption"));
    install()?;
    assert!(db.ready("caption"));
    assert!(!temp.path().join(".caption-previous").exists());
    Ok(())
}

fn staged_library() -> Result<Library> {
    static INSTALL: Mutex<()> = Mutex::new(());
    let _guard = INSTALL.lock().unwrap();
    let db = Library(std::path::absolute("target/test-library")?);
    db.install(
        "caption",
        Some(Path::new("target/native/caption.zip")),
        &Progress::default(),
    )?;
    Ok(db)
}

#[test]
#[ignore = "requires package.ps1 output and original HPLT and Taraneh files"]
fn offline_converters() -> Result<()> {
    let temp = tempfile::tempdir_in("target")?;
    let db = Library(std::path::absolute(temp.path().join("کتابخانه"))?);
    let progress = Progress::default();
    let zip = Path::new("target/native/caption.zip");
    db.install("caption", Some(zip), &progress)?;
    for id in ["taraneh", "hplt"] {
        db.install(
            id,
            Some(&Path::new("target/catalog-check").join(id)),
            &progress,
        )?;
        assert!(db.ready(id));
        let file = if id == "hplt" {
            "model/model.bin"
        } else {
            "model.bin"
        };
        let reference = Path::new("target/test-library").join(id).join(file);
        assert_eq!(
            std::fs::metadata(reference)?.len(),
            std::fs::metadata(db.path(id).join(file))?.len()
        );
    }
    db.remove("caption")?;
    assert!(!db.ready("caption"));
    Ok(())
}

#[test]
#[ignore = "requires FFmpeg, all staged models and sample clips"]
fn native_presets() -> Result<()> {
    let db = staged_library()?;
    for language in ["en", "auto", "fa"] {
        let video = std::path::absolute(if language == "fa" {
            "target/مثال فارسی.mp4"
        } else {
            "target/sample.mp4"
        })?;
        for preset in presets(language) {
            let mut settings = Settings::default();
            settings.select_model(preset.speech, language);
            if let Some(engine) = preset.translation {
                settings.select_model(engine, language);
            }
            let mut previous = None;
            for run in 0..if language == "en" { 4 } else { 1 } {
                let start = Instant::now();
                let cues = generate(&db, &video, language, &settings)?;
                println!(
                    "{language} {} run {run} {:?} {} cues",
                    preset.key,
                    start.elapsed(),
                    cues.len()
                );
                assert!(
                    cues.iter()
                        .all(|c| c.start < c.end && !c.text.trim().is_empty())
                );
                assert!(cues.windows(2).all(|p| p[0].end <= p[1].start));
                let text = cues
                    .iter()
                    .map(|c| c.text.as_str())
                    .collect::<Vec<_>>()
                    .join(" ");
                assert!(
                    text.contains(if language == "fa" {
                        "رنگین"
                    } else {
                        "سلام"
                    }),
                    "{text}"
                );
                assert!(text.split_whitespace().count() > 5, "{text}");
                let result = cues
                    .into_iter()
                    .map(|c| (c.start, c.end, c.text))
                    .collect::<Vec<_>>();
                if let Some(ref prior) = previous {
                    assert_eq!(&result, prior);
                }
                previous = Some(result);
            }
        }
    }
    Ok(())
}

#[test]
#[ignore = "requires 41-second repeated Farsi fixture and staged Base and Taraneh models"]
fn long_auto_farsi() -> Result<()> {
    let db = staged_library()?;
    let settings = Settings {
        persian: "taraneh".into(),
        speech: "base".into(),
        translation: "argos".into(),
        ..Default::default()
    };
    let cues = generate(
        &db,
        Path::new("target/catalog-check/long-fa.wav"),
        "auto",
        &settings,
    )?;
    assert!(cues.last().unwrap().end > 39000);
    assert!(cues.iter().all(|c| c.end - c.start <= 5500));
    assert!(
        cues.windows(2)
            .all(|p| p[0].end <= p[1].start && p[1].start - p[0].end < 2000)
    );
    Ok(())
}
