//! Only tagged release builds have a feed and trust anchor. No runtime URL
//! overrides. The version, platform, size and digest must all be signed.
use crate::library::{FileSpec, NO_CONSOLE, Progress, download, run_download, verify};
use anyhow::{Context, Result, ensure};
use ring::signature::{ED25519, UnparsedPublicKey};
use semver::Version;
use serde::Deserialize;
use std::{
    env, fs,
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::atomic::Ordering,
};
use tempfile::{Builder, TempPath};

#[derive(Deserialize)]
struct Envelope {
    payload: String,
    signature: Vec<u8>,
}

#[derive(Clone, Deserialize)]
pub struct Release {
    target: String,
    pub version: String,
    pub size: u64,
    sha: String,
    #[serde(skip)]
    private: bool,
}

impl Release {
    fn newer(self) -> Result<Option<Self>> {
        Ok(
            (Version::parse(&self.version)? > Version::parse(env!("CARGO_PKG_VERSION"))?)
                .then_some(self),
        )
    }
}

#[derive(Clone)]
pub struct Feed {
    repo: String,
    key: [u8; 32],
}

impl Feed {
    pub fn configured() -> Option<Self> {
        let repo = option_env!("MOTARJEM_REPOSITORY")?;
        let key = serde_json::from_str(option_env!("MOTARJEM_UPDATE_KEY")?).ok()?;
        Some(Self {
            repo: repo.into(),
            key,
        })
    }

    // Use the user's existing GitHub CLI session for private releases. No
    // token is read by the app, embedded in a binary or passed on a command line.
    fn private_asset(&self, asset: &str) -> Result<Command> {
        let gh = ["ProgramFiles", "LOCALAPPDATA"]
            .into_iter()
            .filter_map(env::var_os)
            .map(PathBuf::from)
            .flat_map(|dir| {
                [
                    dir.join("GitHub CLI/gh.exe"),
                    dir.join("Programs/GitHub CLI/gh.exe"),
                ]
            })
            .find(|p| p.is_file())
            .context("Private updates require GitHub CLI. Install it and run gh auth login.")?;
        let mut command = Command::new(gh);
        command
            .creation_flags(NO_CONSOLE)
            .env("GH_PROMPT_DISABLED", "1")
            .env("GH_NO_UPDATE_NOTIFIER", "1")
            .stdin(Stdio::null())
            .args([
                "release",
                "download",
                "--repo",
                &format!("github.com/{}", self.repo),
                "--pattern",
                asset,
                "--output",
                "-",
            ]);
        Ok(command)
    }

    pub fn check(&self) -> Result<Option<Release>> {
        self.latest()?.newer()
    }

    fn latest(&self) -> Result<Release> {
        let curl = PathBuf::from(env::var_os("SystemRoot").context("Windows directory missing")?)
            .join("System32/curl.exe");
        let out = Command::new(curl)
            .creation_flags(NO_CONSOLE)
            .args([
                "-q",
                "--proto",
                "=https",
                "--proto-redir",
                "=https",
                "-fsSL",
                "--max-time",
                "20",
                "--max-filesize",
                "16384",
            ])
            .arg(format!(
                "https://github.com/{}/releases/latest/download/update.json",
                self.repo
            ))
            .output()?;
        let private = out.status.code() == Some(22);
        let out = if private {
            let out = self.private_asset("update.json")?.output()?;
            ensure!(
                out.status.success(),
                "Cannot read private releases. Check repository access and gh auth login."
            );
            out
        } else {
            out
        };
        ensure!(
            out.status.success() && out.stdout.len() <= 16384,
            "Could not check for updates"
        );
        let mut release = self.authenticated(&out.stdout)?;
        release.private = private;
        Ok(release)
    }

    fn authenticated(&self, data: &[u8]) -> Result<Release> {
        let signed: Envelope = serde_json::from_slice(data)?;
        UnparsedPublicKey::new(&ED25519, self.key)
            .verify(signed.payload.as_bytes(), &signed.signature)
            .map_err(|_| anyhow::anyhow!("Invalid app update signature"))?;
        let release: Release = serde_json::from_str(&signed.payload)?;
        let version = Version::parse(&release.version)?;
        ensure!(
            release.target == "motarjem-windows-x64"
                && version.pre.is_empty()
                && version.build.is_empty()
                && (1..=256 * 1024 * 1024).contains(&release.size)
                && release.sha.len() == 64
                && release.sha.bytes().all(|b| b.is_ascii_hexdigit()),
            "Invalid app update"
        );
        Ok(release)
    }

    pub fn stage(&self, release: &Release, progress: &Progress) -> Result<Staged> {
        let exe = env::current_exe()?;
        let path = Builder::new()
            .prefix(".motarjem-")
            .suffix(".tmp")
            .tempfile_in(exe.parent().context("Missing app directory")?)
            .context("Move Motarjem to a writable folder to update")?
            .into_temp_path();
        let file = FileSpec {
            url: format!(
                "https://github.com/{}/releases/download/v{}/Motarjem.exe",
                self.repo, release.version
            ),
            size: release.size,
            sha: release.sha.clone(),
        };
        if release.private {
            let mut command = self.private_asset("Motarjem.exe")?;
            command
                .arg(format!("v{}", release.version))
                .stdout(fs::File::create(&path)?);
            run_download(command, &path, progress, 0)?;
        } else {
            download(&file, &path, progress, 0)?;
        }
        verify(&file, &path)?;
        ensure!(!progress.cancel.load(Ordering::Relaxed), "Cancelled");
        Ok(Staged { path, file })
    }
}

pub struct Staged {
    path: TempPath,
    file: FileSpec,
}

impl Staged {
    pub fn restart(&self) -> Result<()> {
        self.replace(&env::current_exe()?, |exe| {
            Command::new(exe).spawn()?;
            Ok(())
        })
    }

    fn replace(&self, exe: &Path, launch: impl FnOnce(&Path) -> Result<()>) -> Result<()> {
        // Windows permits renaming a running executable. Keep the old binary
        // beside it for recovery and roll back immediately on launch failure.
        verify(&self.file, &self.path)?;
        let backup = exe.with_extension("exe.previous");
        fs::rename(exe, &backup)
            .context("Cannot back up Motarjem. Close other copies and retry.")?;
        if let Err(err) = fs::rename(&self.path, exe)
            .map_err(anyhow::Error::from)
            .and_then(|()| launch(exe))
        {
            fs::rename(&backup, exe).context("Restore Motarjem from the .previous file")?;
            return Err(err);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ring::signature::{Ed25519KeyPair, KeyPair};
    use serde_json::json;
    use sha2::{Digest, Sha256};

    #[test]
    fn only_newer_signed_stable_windows_releases() {
        let key = Ed25519KeyPair::from_seed_unchecked(&[12; 32]).unwrap();
        let feed = Feed {
            repo: String::new(),
            key: key.public_key().as_ref().try_into().unwrap(),
        };
        let manifest = |version: &str, target: &str, tamper: bool| {
            let payload = json!({"version":version,"target":target,"size":10,"sha":"a".repeat(64)})
                .to_string();
            let signature = key.sign(payload.as_bytes());
            let payload = if tamper {
                payload.replace("10", "11")
            } else {
                payload
            };
            json!({"payload":payload,"signature":signature.as_ref()}).to_string()
        };
        let target = "motarjem-windows-x64";
        let check = |v| {
            feed.authenticated(manifest(v, target, false).as_bytes())
                .and_then(Release::newer)
        };
        assert!(check("999.0.0").unwrap().is_some());
        assert!(check(env!("CARGO_PKG_VERSION")).unwrap().is_none());
        assert!(check("0.0.1").unwrap().is_none());
        assert!(check("999.0.0-beta.1").is_err());
        assert!(
            feed.authenticated(manifest("999.0.0", "another-app", false).as_bytes())
                .is_err()
        );
        assert!(
            feed.authenticated(manifest("999.0.0", target, true).as_bytes())
                .is_err()
        );
    }

    #[test]
    #[ignore = "requires configured feed and access to the published release"]
    fn download_published_app() -> Result<()> {
        let feed = Feed::configured().context("Missing release public key")?;
        let release = feed.latest()?;
        assert_eq!(release.version, env!("CARGO_PKG_VERSION"));
        let staged = feed.stage(&release, &Progress::default())?;
        assert_eq!(staged.path.metadata()?.len(), release.size);
        Ok(())
    }

    #[test]
    #[ignore = "runs after signing the Windows release in CI"]
    fn verify_packaged_release() -> Result<()> {
        let feed = Feed::configured().context("Missing release public key")?;
        let release = feed.authenticated(&fs::read("dist/update.json")?)?;
        assert_eq!(release.version, env!("CARGO_PKG_VERSION"));
        verify(
            &FileSpec {
                url: String::new(),
                size: release.size,
                sha: release.sha,
            },
            Path::new("dist/Motarjem/Motarjem.exe"),
        )
    }

    #[test]
    fn replace_running_windows_binary() -> Result<()> {
        use std::process::Stdio;
        // The copied test process waits on its private input pipe while this
        // process swaps it. Never replace the actual test runner.
        if env::var_os("MOTARJEM_TEST_WAIT").is_some() {
            std::io::stdin().read_line(&mut String::new())?;
            return Ok(());
        }
        let dir = tempfile::tempdir()?;
        let exe = dir.path().join("Motarjem.exe");
        fs::copy(env::current_exe()?, &exe)?;
        let path = tempfile::NamedTempFile::new_in(dir.path())?.into_temp_path();
        fs::copy(&exe, &path)?;
        let file = FileSpec {
            url: String::new(),
            size: path.metadata()?.len(),
            sha: format!("{:x}", Sha256::digest(fs::read(&path)?)),
        };
        let mut child = Command::new(&exe)
            .args(["--exact", "update::tests::replace_running_windows_binary"])
            .env("MOTARJEM_TEST_WAIT", "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()?;
        let result = Staged { path, file }.replace(&exe, |new| {
            ensure!(
                Command::new(new)
                    .arg("--list")
                    .stdout(Stdio::null())
                    .status()?
                    .success(),
                "Relaunch failed"
            );
            Ok(())
        });
        drop(child.stdin.take());
        assert!(child.wait()?.success());
        result
    }

    #[test]
    fn reverify_before_swap_and_restore_on_failure() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let exe = dir.path().join("Motarjem.exe");
        fs::write(&exe, b"old")?;
        let stage = || -> Result<Staged> {
            let path = tempfile::NamedTempFile::new_in(dir.path())?.into_temp_path();
            fs::write(&path, b"new")?;
            Ok(Staged {
                path,
                file: FileSpec {
                    url: String::new(),
                    size: 3,
                    sha: format!("{:x}", Sha256::digest(b"new")),
                },
            })
        };
        let invalid = stage()?;
        fs::write(&invalid.path, b"bad")?;
        assert!(invalid.replace(&exe, |_| panic!()).is_err());
        assert_eq!(fs::read(&exe)?, b"old");
        assert!(
            stage()?
                .replace(&exe, |_| anyhow::bail!("failed to launch"))
                .is_err()
        );
        assert_eq!(fs::read(&exe)?, b"old");
        stage()?.replace(&exe, |p| {
            assert_eq!(fs::read(p)?, b"new");
            Ok(())
        })?;
        assert_eq!(fs::read(exe.with_extension("exe.previous"))?, b"old");
        Ok(())
    }
}
