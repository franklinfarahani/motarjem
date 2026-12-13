use super::{FileSpec, NO_CONSOLE};
use anyhow::{Context, Result, bail, ensure};
use sha2::{Digest, Sha256};
use std::{
    env,
    fs::File,
    io::{self, Read, Seek},
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::{AtomicBool, AtomicU64, Ordering},
    thread,
    time::Duration,
};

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

pub(super) fn run_install_step(
    mut command: Command,
    progress: &Progress,
    tick: impl Fn(),
) -> Result<()> {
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
