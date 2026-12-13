use crate::catalog::lookup;
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    env,
    fs::{self, File},
    io::{self, Read, Seek},
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::Command,
    sync::{
        LazyLock,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    thread,
    time::Duration,
};
use tempfile::{Builder, NamedTempFile};

pub const NOTO: &str = "Noto Sans Arabic";
pub const NO_CONSOLE: u32 = 0x08000000;
pub const TOOLS: [&str; 2] = ["python", "video"];

#[derive(Clone, Debug, Deserialize)]
pub struct FileSpec {
    pub url: String,
    pub sha: String,
    pub size: u64,
}

impl FileSpec {
    fn filename(&self) -> &str {
        self.url.rsplit('/').next().unwrap()
    }
}

#[derive(Deserialize)]
pub struct Font {
    pub name: String,
    pub family: String,
    pub fallback: bool,
    #[serde(flatten)]
    pub file: FileSpec,
}

pub static FONTS: LazyLock<Vec<Font>> =
    LazyLock::new(|| serde_json::from_str(include_str!("../assets/fonts.json")).unwrap());
static PACKS: LazyLock<HashMap<String, Vec<FileSpec>>> = LazyLock::new(|| {
    let mut packs: HashMap<String, Vec<FileSpec>> =
        serde_json::from_str(include_str!("../assets/downloads.json")).unwrap();
    let wheels: Vec<FileSpec> =
        serde_json::from_str(include_str!("../assets/wheels.json")).unwrap();
    packs.get_mut("python").unwrap().extend(wheels);
    for font in FONTS.iter() {
        packs.insert(font.name.clone(), vec![font.file.clone()]);
    }
    packs
});

pub fn size_of(id: &str) -> u64 {
    PACKS[id].iter().map(|f| f.size).sum()
}

pub fn needs_conversion(id: &str) -> bool {
    matches!(id, "hplt" | "taraneh")
}
pub fn amount(n: u64) -> String {
    if n >= 1_000_000_000 {
        format!("{:.2} GB", n as f64 / 1e9)
    } else if n >= 1_000_000 {
        format!("{:.1} MB", n as f64 / 1e6)
    } else {
        format!("{} KB", n.div_ceil(1000))
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub fa: bool,
    pub zoom: u16,
    pub caption_x: u8,
    pub caption_y: u8,
    pub speech: String,
    pub english: Option<String>,
    pub english_translation: Option<String>,
    pub persian: String,
    pub translation: String,
    pub specialist: bool,
    pub font: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            fa: false,
            zoom: 100,
            caption_x: 50,
            caption_y: 75,
            speech: "small".into(),
            english: None,
            english_translation: None,
            persian: "persian".into(),
            translation: "madlad".into(),
            specialist: true,
            font: NOTO.into(),
        }
    }
}

#[derive(Clone)]
pub struct Library(pub PathBuf);
impl Library {
    pub fn local() -> Self {
        let dir = env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(env::temp_dir);
        Self(dir.join("Motarjem").join("v2"))
    }
    pub fn path(&self, id: &str) -> PathBuf {
        assert!(PACKS.contains_key(id));
        self.0.join(id)
    }
    pub fn load(&self) -> Settings {
        let mut s: Settings = fs::read(self.0.join("preferences.json"))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        s.zoom = s.zoom.clamp(80, 150);
        s.caption_x = s.caption_x.clamp(20, 80);
        s.caption_y = s.caption_y.clamp(15, 85);
        s.validate_models();
        if !FONTS.iter().any(|f| f.name == s.font) || !self.ready(&s.font) {
            s.font = NOTO.into();
        }
        s
    }
    pub fn save(&self, s: &Settings) -> Result<()> {
        fs::create_dir_all(&self.0)?;
        let mut tmp = NamedTempFile::new_in(&self.0)?;
        serde_json::to_writer(&mut tmp, s)?;
        tmp.persist(self.0.join("preferences.json"))?;
        Ok(())
    }
    pub fn program(&self, name: &str) -> Option<PathBuf> {
        let file = format!("{name}.exe");
        let installed = self.path("video").join(&file);
        if installed.is_file() {
            return Some(installed);
        }
        static SYSTEM: LazyLock<HashMap<String, PathBuf>> = LazyLock::new(|| {
            let paths = env::var_os("PATH").unwrap_or_default();
            ["ffmpeg.exe", "ffprobe.exe"]
                .into_iter()
                .filter_map(|exe| {
                    env::split_paths(&paths)
                        .filter(|p| p.is_absolute())
                        .map(|p| p.join(exe))
                        .find(|p| p.is_file())
                        .map(|path| (exe.to_owned(), path))
                })
                .collect()
        });
        SYSTEM.get(&file).cloned()
    }
    pub fn ready(&self, id: &str) -> bool {
        if id == NOTO {
            return true;
        }
        if id == "video" {
            return self.program("ffmpeg").is_some() && self.program("ffprobe").is_some();
        }
        let dir = self.path(id);
        dir.join(".complete").is_file()
            && match id {
                "python" => dir.join("python.exe").is_file(),
                "argos" => {
                    dir.join("model/model.bin").is_file()
                        && dir.join("sentencepiece.model").is_file()
                }
                "vosk" | "hplt" | "taraneh" => fs::read(dir.join(".complete"))
                    .ok()
                    .and_then(|bytes| serde_json::from_slice::<Vec<(String, u64)>>(&bytes).ok())
                    .is_some_and(|files| {
                        !files.is_empty()
                            && files.iter().all(|(file, size)| {
                                dir.join(file)
                                    .metadata()
                                    .is_ok_and(|m| m.is_file() && m.len() == *size)
                            })
                    }),
                _ if lookup(id).is_some() => PACKS[id].iter().all(|spec| {
                    dir.join(spec.filename())
                        .metadata()
                        .is_ok_and(|m| m.is_file() && m.len() == spec.size)
                }),
                _ => dir.join("font.ttf").is_file(),
            }
    }
    pub fn needed(&self, prefs: &Settings, lang: &str) -> Vec<String> {
        prefs
            .caption_packages(lang)
            .into_iter()
            .filter(|id| !self.ready(id))
            .map(str::to_owned)
            .collect()
    }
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
                "hplt" => (include_str!("hplt.py"), "model.npz.best-chrf.npz"),
                "taraneh" => (include_str!("taraneh.py"), "model.safetensors"),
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

#[derive(Default)]
pub struct Progress {
    pub done: AtomicU64,
    pub cancel: AtomicBool,
}

pub(crate) fn https_curl() -> Result<Command> {
    let curl = PathBuf::from(env::var_os("SystemRoot").context("Windows directory missing")?)
        .join("System32/curl.exe");
    let mut command = Command::new(curl);
    command.creation_flags(NO_CONSOLE).args([
        "-q",
        "--proto",
        "=https",
        "--proto-redir",
        "=https",
        "-fsSL",
    ]);
    Ok(command)
}

pub(crate) fn download(
    spec: &FileSpec,
    dest: &Path,
    progress: &Progress,
    prior: u64,
) -> Result<()> {
    let mut command = https_curl()?;
    command
        .args([
            "--retry",
            "3",
            "--connect-timeout",
            "20",
            "--speed-limit",
            "1024",
            "--speed-time",
            "60",
            "--max-filesize",
            &spec.size.to_string(),
            "-o",
        ])
        .arg(dest)
        .arg(&spec.url);
    run_download(command, dest, progress, prior)
}

pub(crate) fn run_download(
    command: Command,
    dest: &Path,
    progress: &Progress,
    prior: u64,
) -> Result<()> {
    run_install_step(command, progress, || {
        if let Ok(meta) = dest.metadata() {
            progress.done.store(prior + meta.len(), Ordering::Relaxed);
        }
    })
}

fn run_install_step(mut command: Command, progress: &Progress, tick: impl Fn()) -> Result<()> {
    ensure!(!progress.cancel.load(Ordering::Relaxed), "Cancelled");
    let mut errors = tempfile::tempfile()?;
    let mut child = command.stderr(errors.try_clone()?).spawn()?;
    let status = loop {
        if progress.cancel.load(Ordering::Relaxed) {
            let _ = child.kill();
            let _ = child.wait();
            bail!("Cancelled");
        }
        if let Some(status) = child.try_wait()? {
            break status;
        }
        tick();
        thread::sleep(Duration::from_millis(80));
    };
    if !status.success() {
        errors.rewind()?;
        let mut message = Vec::new();
        errors.take(65536).read_to_end(&mut message)?;
        bail!("{status} {}", String::from_utf8_lossy(&message).trim());
    }
    Ok(())
}

pub(crate) fn verify(spec: &FileSpec, path: &Path) -> Result<()> {
    let mut f = File::open(path)?;
    ensure!(f.metadata()?.len() == spec.size, "File size mismatch");
    let mut h = Sha256::new();
    io::copy(&mut f, &mut h)?;
    ensure!(
        format!("{:x}", h.finalize()) == spec.sha,
        "Checksum mismatch"
    );
    Ok(())
}

fn unpack(id: &str, archive: &Path, output: &Path) -> Result<()> {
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

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cancellation_stops_an_active_install_step() {
        let mut command = Command::new("powershell.exe");
        command.creation_flags(NO_CONSOLE).args([
            "-NoProfile",
            "-Command",
            "Start-Sleep -Seconds 3",
        ]);
        let progress = Progress::default();
        let result = run_install_step(command, &progress, || {
            progress.cancel.store(true, Ordering::Relaxed)
        });
        assert_eq!(result.unwrap_err().to_string(), "Cancelled");
    }

    #[test]
    fn caption_setup_only_downloads_missing_packages() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let db = Library(temp.path().to_owned());
        let mut prefs = Settings::default();
        assert_eq!(
            prefs.caption_packages("auto"),
            ["python", "small", "madlad"]
        );
        assert_eq!(prefs.caption_packages("fa"), ["python", "persian"]);
        let runtime = db.path("python");
        fs::create_dir(&runtime)?;
        fs::write(runtime.join(".complete"), b"v2")?;
        fs::write(runtime.join("python.exe"), b"")?;
        assert_eq!(db.needed(&prefs, "fa"), ["persian"]);
        prefs.specialist = false;
        prefs.speech = "base".into();
        prefs.translation = "argos".into();
        assert_eq!(db.needed(&prefs, "fa"), ["base"]);
        assert_eq!(db.needed(&prefs, "auto"), ["base", "argos"]);
        assert_eq!(db.needed(&prefs, "en"), ["base", "argos"]);
        Ok(())
    }

    #[test]
    fn choices_and_dependencies() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let db = Library(temp.path().to_owned());
        let mut p = Settings::default();
        assert_eq!(FONTS.len(), 56);
        assert_eq!(db.needed(&p, "fa"), ["python", "persian"]);
        assert_eq!(db.needed(&p, "en"), ["python", "small", "madlad"]);
        p.fa = true;
        p.zoom = 130;
        p.caption_x = 32;
        p.caption_y = 35;
        p.speech = "base".into();
        p.translation = "argos".into();
        db.save(&p)?;
        assert!(db.load().fa);
        assert_eq!(db.load().caption_x, 32);
        assert_eq!((db.load().zoom, db.load().caption_y), (130, 35));
        let legacy: Settings = serde_json::from_str(r#"{"fa":true}"#)?;
        assert!(legacy.fa);
        assert_eq!(legacy.caption_x, 50);
        assert_eq!((legacy.zoom, legacy.caption_y), (100, 75));
        assert_eq!(db.needed(&db.load(), "en"), ["python", "base", "argos"]);
        assert!(db.remove(NOTO).is_err());
        Ok(())
    }
    #[test]
    #[ignore = "requires the pinned FFmpeg archive"]
    fn ffmpeg_pack() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let db = Library(folder.path().to_owned());
        let zip = Path::new("target/ffmpeg.zip");
        verify(&PACKS["video"][0], zip)?;
        unpack("video", zip, &db.path("video"))?;
        assert!(db.ready("video"));
        let path = db.program("ffmpeg").unwrap();
        assert!(path.starts_with(&db.0));
        let output = Command::new(path)
            .args(["-hide_banner", "-filters"])
            .output()?;
        assert!(output.status.success());
        assert!(String::from_utf8_lossy(&output.stdout).contains(" ass "));
        Ok(())
    }

    #[test]
    fn incomplete_model_needs_repair() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let db = Library(temp.path().to_owned());
        let dir = db.path("persian");
        fs::create_dir(&dir)?;
        fs::write(dir.join(".complete"), b"v2")?;
        fs::write(dir.join("model.bin"), b"truncated")?;
        assert!(!db.ready("persian"));
        let prefs = Settings::default();
        assert_eq!(db.needed(&prefs, "fa"), ["python", "persian"]);
        assert_eq!(db.needed(&prefs, "auto"), ["python", "small", "madlad"]);
        Ok(())
    }

    #[test]
    fn invalid_import_cannot_be_selected() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let db = Library(temp.path().to_owned());
        let f = temp.path().join("bad.ttf");
        fs::write(&f, b"abc")?;
        assert!(
            db.install("Vazirmatn", Some(&f), &Progress::default())
                .is_err()
        );
        assert!(!db.ready("Vazirmatn"));
        Ok(())
    }
    #[test]
    #[ignore = "downloads the standalone inference runtime and font"]
    fn downloads() -> Result<()> {
        let db = Library(std::path::absolute("target/test-library")?);
        for id in ["Vazirmatn", "python", "argos", "base"] {
            db.install(id, None, &Progress::default())?;
            assert!(db.ready(id));
        }
        Ok(())
    }
}
