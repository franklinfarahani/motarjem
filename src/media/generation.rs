use super::{Cue, checked, persian_digits};
use crate::library::{Library, Settings};
use anyhow::{Result, ensure};
use std::{fs, path::Path, process::Command};
use tempfile::TempDir;

const WORKER: &str = include_str!("../worker/inference.py");

pub fn generate(db: &Library, source: &Path, language: &str, prefs: &Settings) -> Result<Vec<Cue>> {
    let python = db.path("python").join("python.exe");
    ensure!(
        db.needed(prefs, language).is_empty(),
        "Missing language resources"
    );
    let dir = TempDir::new()?;
    let worker = dir.path().join("inference.py");
    fs::write(&worker, WORKER)?;
    fs::write(
        dir.path().join("translators.py"),
        include_str!("../worker/translators.py"),
    )?;
    let result = checked(
        Command::new(python)
            .args(["-B", "-X", "utf8"])
            .arg(worker)
            .arg(&db.0)
            .arg(source)
            .arg(language)
            .arg(prefs.speech_for(language))
            .arg(prefs.translator_for(language))
            .arg(
                if language == "auto" && prefs.specialist && db.ready(&prefs.persian) {
                    &prefs.persian
                } else {
                    ""
                },
            ),
    )?;
    let mut cues: Vec<Cue> = serde_json::from_slice(&result.stdout)?;
    for c in &mut cues {
        c.text = persian_digits(&c.text).replace('ي', "ی").replace('ك', "ک");
    }
    ensure!(
        !cues.is_empty(),
        "No speech detected. Check the audio or choose a spoken language."
    );
    Ok(cues)
}
