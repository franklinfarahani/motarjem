use super::{
    Library, NO_CONSOLE, NOTO, PACKS, Progress, download, lookup, needs_conversion,
    transfer::run_install_step, verify,
};
use anyhow::{Context, Result, ensure};
use std::{
    fs::{self, File},
    io,
    os::windows::{fs::MetadataExt, process::CommandExt},
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::Ordering,
};
use tempfile::Builder;

impl Library {
    pub fn remove_legacy_python(&self) -> Result<()> {
        let folder = self.0.join("python");
        ensure!(
            self.has_legacy_python(),
            "Not a verified Motarjem Python runtime"
        );
        fs::remove_dir_all(folder)?;
        Ok(())
    }

    pub fn remove(&self, id: &str) -> Result<()> {
        let folder = self.path(id);
        ensure!(
            id != NOTO && folder.join(".complete").is_file(),
            "Not an app-managed download"
        );
        if id == "caption" || lookup(id).is_some() {
            crate::media::release_worker();
        }
        fs::remove_dir_all(folder)?;
        Ok(())
    }

    // Stage downloads next to their destination. Partial or invalid files never become selectable.
    pub fn install(&self, id: &str, existing: Option<&Path>, progress: &Progress) -> Result<()> {
        let files = PACKS.get(id).context("Unknown download")?;
        if id == "caption" {
            recover_caption_swap(&self.0)?;
        }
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
                if id == "caption" {
                    install_source(file, &dest, progress, prior)?;
                } else {
                    download(file, &dest, progress, prior)?;
                }
            }
            progress.done.store(prior + file.size, Ordering::Relaxed);
            verify(file, &dest)?;
            if matches!(id, "caption" | "video" | "argos" | "vosk") {
                unpack(id, &dest, dir)?;
                fs::remove_file(dest)?;
            } else if lookup(id).is_some() {
                fs::rename(dest, dir.join(name))?;
            } else {
                fs::rename(dest, dir.join("font.ttf"))?;
            }
        }
        if id == "caption" {
            ensure!(
                super::WORKER_FILES.iter().all(|f| dir.join(f).is_file()),
                "Incomplete caption engine"
            );
            let mut check = Command::new(dir.join("motarjem-worker.exe"));
            check.creation_flags(NO_CONSOLE).arg("check");
            run_install_step(check, progress, || {})?;
        }
        if needs_conversion(id) {
            ensure!(self.ready("caption"), "Install the caption engine first");
            let weights = match id {
                "hplt" => "model.npz.best-chrf.npz",
                "taraneh" => "model.safetensors",
                _ => unreachable!(),
            };
            let mut convert = Command::new(self.path("caption").join("motarjem-worker.exe"));
            convert
                .creation_flags(NO_CONSOLE)
                .args(["convert", id])
                .arg(dir);
            run_install_step(convert, progress, || {})?;
            fs::remove_file(dir.join(weights))?;
        }
        ensure!(!progress.cancel.load(Ordering::Relaxed), "Cancelled");
        let marker = if id == "caption" {
            files[0].sha.as_bytes().to_vec()
        } else if needs_conversion(id) || id == "vosk" {
            let mut files = Vec::new();
            installed_files(dir, dir, &mut files)?;
            serde_json::to_vec(&files)?
        } else {
            b"v2".to_vec()
        };
        fs::write(dir.join(".complete"), marker)?;
        let target = self.path(id);
        if id == "caption" {
            activate_caption(dir, &target)?;
        } else {
            if target.join(".complete").is_file() && !self.ready(id) {
                self.remove(id)?;
            }
            fs::rename(dir, target)?;
        }
        Ok(())
    }
}

const CAPTION_BACKUP: &str = ".caption-previous";
const CAPTION_LICENSES: &[&str] = &[
    "CTranslate2-LICENSE.txt",
    "onnxruntime-LICENSE.txt",
    "onnxruntime-ThirdPartyNotices.txt",
    "faster_whisper-1.2.1-LICENSE.txt",
    "Intel-license.txt",
    "Intel-third-party-programs.txt",
    "Silero-LICENSE.txt",
    "LICENSE",
    "Rust-NOTICES.txt",
];

// Older installs may have lost their marker during a failed in-place removal.
// Only move or delete flat engine directories containing known regular files.
#[derive(Default)]
struct CaptionTree {
    has_marker: bool,
    has_payload: bool,
}

fn inspect_caption(path: &Path) -> Result<CaptionTree> {
    let root = fs::symlink_metadata(path)?;
    ensure!(
        root.is_dir() && root.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0,
        "Invalid caption directory"
    );
    let mut tree = CaptionTree::default();
    for entry in fs::read_dir(path)? {
        let entry = entry?;
        let name = entry.file_name();
        let name = name.to_str().context("Invalid caption filename")?;
        let meta = fs::symlink_metadata(entry.path())?;
        ensure!(
            meta.is_file() && meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0,
            "Unexpected caption entry: {name}"
        );
        if name == ".complete" {
            ensure!(
                meta.len() == 64 && fs::read(entry.path())?.iter().all(u8::is_ascii_hexdigit),
                "Invalid caption installation marker"
            );
            tree.has_marker = true;
        } else {
            ensure!(
                super::WORKER_FILES.contains(&name) || CAPTION_LICENSES.contains(&name),
                "Unexpected file in caption directory: {name}"
            );
            tree.has_payload = true;
        }
    }
    Ok(tree)
}

pub(super) fn recover_caption_swap(library: &Path) -> Result<()> {
    let target = library.join("caption");
    let backup = library.join(CAPTION_BACKUP);
    if !backup.try_exists()? {
        return Ok(());
    }
    let previous = inspect_caption(&backup)?;
    if !previous.has_payload {
        fs::remove_dir_all(&backup).context("Could not clear interrupted caption cleanup")?;
    } else if target.try_exists()? {
        ensure!(
            inspect_caption(&target)?.has_marker,
            "Caption recovery found an incomplete installation"
        );
        // The new engine is active. A different instance may still hold an old DLL.
        let _ = fs::remove_dir_all(&backup);
    } else {
        fs::rename(&backup, &target).context("Could not restore the previous caption engine")?;
    }
    Ok(())
}

pub(super) fn activate_caption(stage: &Path, target: &Path) -> Result<()> {
    let library = target.parent().context("Caption library has no parent")?;
    let backup = library.join(CAPTION_BACKUP);
    if backup.try_exists()? {
        recover_caption_swap(library)?;
    }
    let had_previous = target.try_exists()?;
    crate::media::release_worker();
    if had_previous {
        inspect_caption(target)?;
        fs::rename(target, &backup).context("Could not preserve the previous caption engine")?;
    }

    if let Err(error) = fs::rename(stage, target) {
        if had_previous && let Err(rollback) = fs::rename(&backup, target) {
            return Err(error).context(format!(
                "Could not activate caption engine and rollback also failed: {rollback}"
            ));
        }
        return Err(error).context("Could not activate caption engine");
    }

    if had_previous && inspect_caption(&backup).is_ok() {
        // Cleanup is best-effort: an open file can keep the old directory around on Windows.
        // The next install attempt recognizes and retries this app-owned backup.
        let _ = fs::remove_dir_all(&backup);
    }
    Ok(())
}

const LEGACY_PYTHON_PTH: &[u8] = b"python312.zip\n.\nLib\\site-packages\nimport site\n";
// The embedded CPython 3.12.10 archive plus our launcher configuration and wheels.
const LEGACY_PYTHON_TOP_LEVEL: &[&str] = &[
    ".complete",
    "python.exe",
    "pythonw.exe",
    "python3.dll",
    "python312.dll",
    "python312.zip",
    "python312._pth",
    "vcruntime140.dll",
    "vcruntime140_1.dll",
    "LICENSE.txt",
    "Lib",
    "python.cat",
    "libcrypto-3.dll",
    "libffi-8.dll",
    "libssl-3.dll",
    "sqlite3.dll",
    "_asyncio.pyd",
    "_bz2.pyd",
    "_ctypes.pyd",
    "_decimal.pyd",
    "_elementtree.pyd",
    "_hashlib.pyd",
    "_lzma.pyd",
    "_msi.pyd",
    "_multiprocessing.pyd",
    "_overlapped.pyd",
    "_queue.pyd",
    "_socket.pyd",
    "_sqlite3.pyd",
    "_ssl.pyd",
    "_uuid.pyd",
    "_wmi.pyd",
    "_zoneinfo.pyd",
    "pyexpat.pyd",
    "select.pyd",
    "unicodedata.pyd",
    "winsound.pyd",
];

const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;

pub(super) fn legacy_python_is_managed(folder: &Path) -> bool {
    let Ok(meta) = fs::symlink_metadata(folder) else {
        return false;
    };
    if !meta.is_dir() || meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return false;
    }
    let Ok(marker) = fs::read(folder.join(".complete")) else {
        return false;
    };
    let Ok(pth) = fs::read(folder.join("python312._pth")) else {
        return false;
    };
    if marker != b"v2"
        || pth != LEGACY_PYTHON_PTH
        || !folder.join("python.exe").is_file()
        || !folder.join("python312.dll").is_file()
        || !folder.join("python312.zip").is_file()
        || !folder.join("Lib/site-packages").is_dir()
    {
        return false;
    }

    let Ok(entries) = fs::read_dir(folder) else {
        return false;
    };
    if entries.into_iter().any(|entry| {
        let Ok(entry) = entry else { return true };
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            return true;
        };
        !LEGACY_PYTHON_TOP_LEVEL.contains(&name)
            || !entry
                .file_type()
                .is_ok_and(|kind| kind.is_dir() == (name == "Lib"))
    }) {
        return false;
    }

    !contains_reparse_point(folder)
}

fn contains_reparse_point(folder: &Path) -> bool {
    let Ok(entries) = fs::read_dir(folder) else {
        return true;
    };
    for entry in entries {
        let Ok(entry) = entry else { return true };
        let Ok(meta) = entry.metadata() else {
            return true;
        };
        if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return true;
        }
        if meta.is_dir() && contains_reparse_point(&entry.path()) {
            return true;
        }
    }
    false
}

// Use an adjacent offline bundle or the versioned asset whose digest was baked into the app.
fn install_source(
    file: &super::FileSpec,
    dest: &Path,
    progress: &Progress,
    prior: u64,
) -> Result<()> {
    ensure!(
        file.size > 0,
        "Build the caption engine with package.ps1 before using this development build"
    );
    let local = std::env::current_exe()?.with_file_name("caption.zip");
    if local.is_file() && verify(file, &local).is_ok() {
        fs::copy(local, dest)?;
        return Ok(());
    }
    if option_env!("MOTARJEM_REPOSITORY").is_none() {
        let dev = Path::new(env!("CARGO_MANIFEST_DIR")).join("target/native/caption.zip");
        fs::copy(dev, dest).context("Place caption.zip beside Motarjem.exe")?;
        return Ok(());
    }
    if let Err(e) = download(file, dest, progress, prior) {
        if progress.cancel.load(Ordering::Relaxed) {
            return Err(e);
        }
        let feed = crate::update::Feed::configured().context("Missing release configuration")?;
        let mut gh = feed.private_asset("caption.zip").context(e)?;
        gh.arg(format!("v{}", env!("CARGO_PKG_VERSION")))
            .stdout(File::create(dest)?);
        super::run_download(gh, dest, progress, prior)?;
    }
    Ok(())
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
