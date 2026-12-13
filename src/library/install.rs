use super::{
    Library, NO_CONSOLE, NOTO, PACKS, Progress, download, lookup, needs_conversion,
    transfer::run_install_step, verify,
};
use anyhow::{Context, Result, ensure};
use std::{
    fs::{self, File},
    io,
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::Ordering,
};
use tempfile::Builder;

impl Library {
    pub fn remove(&self, id: &str) -> Result<()> {
        let folder = self.path(id);
        ensure!(
            id != NOTO && folder.join(".complete").is_file(),
            "Not an app-managed download"
        );
        fs::remove_dir_all(folder)?;
        Ok(())
    }

    // Stage downloads next to their destination. Partial or invalid files never become selectable.
    pub fn install(&self, id: &str, existing: Option<&Path>, progress: &Progress) -> Result<()> {
        let files = PACKS.get(id).context("Unknown download")?;
        if self.ready(id) {
            return Ok(());
        }
        fs::create_dir_all(&self.0)?;
        let stage = Builder::new().prefix(".install-").tempdir_in(&self.0)?;
        let dir = stage.path();
        for file in files {
            let name = file.filename();
            let dest = dir.join("payload");
            let prior = progress.done.load(Ordering::Relaxed);
            if let Some(input) = existing {
                let input = if input.is_file() {
                    input.to_owned()
                } else {
                    input.join(name)
                };
                fs::copy(&input, &dest).with_context(|| format!("Missing {name}"))?;
            } else {
                download(file, &dest, progress, prior)?;
            }
            progress.done.store(prior + file.size, Ordering::Relaxed);
            verify(file, &dest)?;
            if matches!(id, "python" | "video" | "argos" | "vosk") {
                let out = if id == "python" && name.ends_with(".whl") {
                    dir.join("Lib/site-packages")
                } else {
                    dir.to_owned()
                };
                unpack(id, &dest, &out)?;
                fs::remove_file(dest)?;
            } else if lookup(id).is_some() {
                fs::rename(dest, dir.join(name))?;
            } else {
                fs::rename(dest, dir.join("font.ttf"))?;
            }
        }
        if id == "python" {
            fs::write(
                dir.join("python312._pth"),
                "python312.zip\n.\nLib\\site-packages\nimport site\n",
            )?;
            let check = Command::new(dir.join("python.exe"))
                .creation_flags(NO_CONSOLE)
                .args([
                    "-B",
                    "-c",
                    "import av, faster_whisper, ctranslate2, sentencepiece",
                ])
                .output()?;
            ensure!(
                check.status.success(),
                "{}",
                String::from_utf8_lossy(&check.stderr)
            );
        }
        if needs_conversion(id) {
            let (script, weights) = match id {
                "hplt" => (include_str!("../worker/hplt.py"), "model.npz.best-chrf.npz"),
                "taraneh" => (include_str!("../worker/taraneh.py"), "model.safetensors"),
                _ => unreachable!(),
            };
            let mut convert = Command::new(self.path("python").join("python.exe"));
            convert
                .creation_flags(NO_CONSOLE)
                .args(["-B", "-X", "utf8", "-c", script])
                .arg(dir);
            run_install_step(convert, progress, || {})?;
            fs::remove_file(dir.join(weights))?;
        }
        ensure!(!progress.cancel.load(Ordering::Relaxed), "Cancelled");
        let marker = if needs_conversion(id) || id == "vosk" {
            let mut files = Vec::new();
            installed_files(dir, dir, &mut files)?;
            serde_json::to_vec(&files)?
        } else {
            b"v2".to_vec()
        };
        fs::write(dir.join(".complete"), marker)?;
        let target = self.path(id);
        if target.join(".complete").is_file() && !self.ready(id) {
            self.remove(id)?;
        }
        fs::rename(dir, target)?;
        Ok(())
    }
}

fn installed_files(root: &Path, folder: &Path, files: &mut Vec<(String, u64)>) -> Result<()> {
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        let path = entry.path();
        if entry.file_type()?.is_dir() {
            installed_files(root, &path, files)?;
        } else {
            files.push((
                path.strip_prefix(root)?.to_string_lossy().into_owned(),
                entry.metadata()?.len(),
            ));
        }
    }
    Ok(())
}

pub(super) fn unpack(id: &str, archive: &Path, output: &Path) -> Result<()> {
    let mut zip = zip::ZipArchive::new(File::open(archive)?)?;
    for i in 0..zip.len() {
        let mut item = zip.by_index(i)?;
        if item.is_dir() {
            continue;
        }
        let path = item.enclosed_name().context("Invalid archive path")?;
        let relative = match id {
            "video" => match path.file_name().and_then(|v| v.to_str()) {
                Some(name @ ("ffmpeg.exe" | "ffprobe.exe" | "LICENSE")) => PathBuf::from(name),
                _ => continue,
            },
            "argos" => {
                let tail = path.strip_prefix("translate-en_fa-1_5")?;
                if tail.starts_with("stanza") {
                    continue;
                }
                tail.to_owned()
            }
            "vosk" => {
                if let Ok(tail) = path.strip_prefix("vosk-model-small-fa-0.42") {
                    if tail.starts_with("test") {
                        continue;
                    }
                    tail.to_owned()
                } else if path.starts_with("vosk")
                    && path.extension().is_some_and(|ext| ext == "dll")
                {
                    path.strip_prefix("vosk")?.to_owned()
                } else {
                    continue;
                }
            }
            _ => path,
        };
        let to = output.join(relative);
        fs::create_dir_all(to.parent().unwrap())?;
        io::copy(&mut item, &mut File::create(to)?)?;
    }
    Ok(())
}
