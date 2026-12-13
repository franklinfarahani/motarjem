//! Local package inventory, file locations and saved preferences.

pub mod catalog;
mod install;
mod plan;
#[cfg(test)]
mod tests;
mod transfer;

pub use plan::{AfterInstall, DownloadPlan};
pub use transfer::Progress;
pub(crate) use transfer::{download, https_curl, run_download, verify};

use anyhow::Result;
use catalog::lookup;
use serde::{Deserialize, Serialize};
use std::{collections::HashMap, env, fs, path::PathBuf, sync::LazyLock};
use tempfile::NamedTempFile;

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
    pub light_mode: bool,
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
            light_mode: false,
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
}
