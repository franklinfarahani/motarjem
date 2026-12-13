use super::*;
use super::{install::unpack, transfer::run_install_step};
use std::{os::windows::process::CommandExt, path::Path, process::Command, sync::atomic::Ordering};

fn caption_fixture(path: &Path, marker: bool) -> Result<()> {
    fs::create_dir_all(path)?;
    for name in WORKER_FILES {
        fs::write(path.join(name), b"worker")?;
    }
    if marker {
        fs::write(path.join(".complete"), "b".repeat(64))?;
    }
    Ok(())
}

#[test]
fn caption_swap_rolls_back_when_activation_is_locked() -> Result<()> {
    use std::os::windows::fs::OpenOptionsExt;

    let temp = tempfile::tempdir()?;
    let target = temp.path().join("caption");
    let stage = temp.path().join("stage");
    caption_fixture(&target, true)?;
    caption_fixture(&stage, true)?;
    let locked = fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(stage.join("motarjem-worker.exe"))?;

    assert!(install::activate_caption(&stage, &target).is_err());
    assert!(target.join(".complete").is_file());
    assert!(!temp.path().join(".caption-previous").exists());
    drop(locked);
    Ok(())
}

#[test]
fn caption_swap_recovers_a_previous_engine_after_interruption() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let backup = temp.path().join(".caption-previous");
    caption_fixture(&backup, true)?;

    install::recover_caption_swap(temp.path())?;

    assert!(temp.path().join("caption/.complete").is_file());
    assert!(!backup.exists());
    Ok(())
}

#[test]
fn caption_swap_clears_interrupted_empty_or_marker_only_backups() -> Result<()> {
    for marker in [false, true] {
        let temp = tempfile::tempdir()?;
        let backup = temp.path().join(".caption-previous");
        fs::create_dir(&backup)?;
        if marker {
            fs::write(backup.join(".complete"), "b".repeat(64))?;
        }

        install::recover_caption_swap(temp.path())?;

        assert!(!backup.exists());
    }
    Ok(())
}

#[test]
fn caption_swap_accepts_a_previous_release_marker_and_license() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let target = temp.path().join("caption");
    let stage = temp.path().join("stage");
    caption_fixture(&target, true)?;
    fs::write(target.join(".complete"), "a".repeat(64))?;
    fs::write(target.join("faster_whisper-1.2.1-LICENSE.txt"), b"license")?;
    caption_fixture(&stage, true)?;

    install::activate_caption(&stage, &target)?;

    assert!(target.join(".complete").is_file());
    Ok(())
}

#[test]
fn caption_swap_recovers_and_replaces_an_orphan_partial_install() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let target = temp.path().join("caption");
    let stage = temp.path().join("stage");
    caption_fixture(&target, false)?;
    caption_fixture(&stage, true)?;

    install::activate_caption(&stage, &target)?;

    assert!(target.join(".complete").is_file());
    assert!(!temp.path().join(".caption-previous").exists());
    Ok(())
}

#[test]
fn caption_swap_refuses_to_move_unknown_files() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let target = temp.path().join("caption");
    let stage = temp.path().join("stage");
    caption_fixture(&target, true)?;
    fs::write(target.join("user-data.txt"), b"keep")?;
    caption_fixture(&stage, true)?;

    assert!(install::activate_caption(&stage, &target).is_err());
    assert_eq!(fs::read(target.join("user-data.txt"))?, b"keep");
    Ok(())
}

fn library_with_ffmpeg(temp: &tempfile::TempDir) -> Result<Library> {
    let db = Library(temp.path().to_owned());
    fs::create_dir_all(db.path("video"))?;
    fs::write(db.path("video").join("ffmpeg.exe"), b"")?;
    Ok(db)
}

#[test]
fn cancellation_stops_an_active_install_step() {
    let mut command = Command::new("powershell.exe");
    command
        .creation_flags(NO_CONSOLE)
        .args(["-NoProfile", "-Command", "Start-Sleep -Seconds 3"]);
    let progress = Progress::default();
    let result = run_install_step(command, &progress, || {
        progress.cancel.store(true, Ordering::Relaxed)
    });
    assert_eq!(result.unwrap_err().to_string(), "Cancelled");
}

#[test]
fn caption_setup_only_downloads_missing_packages() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let db = library_with_ffmpeg(&temp)?;
    let mut prefs = Settings::default();
    assert_eq!(
        prefs.caption_packages("auto"),
        ["caption", "small", "madlad"]
    );
    assert_eq!(prefs.caption_packages("fa"), ["caption", "persian"]);
    let runtime = db.path("caption");
    fs::create_dir(&runtime)?;
    fs::write(runtime.join(".complete"), &PACKS["caption"][0].sha)?;
    for name in WORKER_FILES {
        fs::write(runtime.join(name), b"")?;
    }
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
    let db = library_with_ffmpeg(&temp)?;
    let mut p = Settings::default();
    assert_eq!(FONTS.len(), 56);
    assert_eq!(db.needed(&p, "fa"), ["caption", "persian"]);
    assert_eq!(db.needed(&p, "en"), ["caption", "small", "madlad"]);
    p.fa = true;
    p.light_mode = true;
    p.zoom = 130;
    p.caption_x = 32;
    p.caption_y = 35;
    p.speech = "base".into();
    p.translation = "argos".into();
    db.save(&p)?;
    assert!(db.load().fa);
    assert!(db.load().light_mode);
    assert_eq!(db.load().caption_x, 32);
    assert_eq!((db.load().zoom, db.load().caption_y), (130, 35));
    let legacy: Settings = serde_json::from_str(r#"{"fa":true}"#)?;
    assert!(legacy.fa);
    assert!(!legacy.light_mode);
    assert_eq!(legacy.caption_x, 50);
    assert_eq!((legacy.zoom, legacy.caption_y), (100, 75));
    assert_eq!(db.needed(&db.load(), "en"), ["caption", "base", "argos"]);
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
    let db = library_with_ffmpeg(&temp)?;
    let dir = db.path("persian");
    fs::create_dir(&dir)?;
    fs::write(dir.join(".complete"), b"v2")?;
    fs::write(dir.join("model.bin"), b"truncated")?;
    assert!(!db.ready("persian"));
    let prefs = Settings::default();
    assert_eq!(db.needed(&prefs, "fa"), ["caption", "persian"]);
    assert_eq!(db.needed(&prefs, "auto"), ["caption", "small", "madlad"]);
    Ok(())
}

#[test]
fn invalid_import_cannot_be_selected() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let db = library_with_ffmpeg(&temp)?;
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
fn legacy_python_runtime_requires_old_app_markers_and_known_layout() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let runtime = temp.path().join("python");
    fs::create_dir_all(runtime.join("Lib/site-packages"))?;
    fs::write(runtime.join(".complete"), b"v2")?;
    fs::write(
        runtime.join("python312._pth"),
        b"python312.zip\n.\nLib\\site-packages\nimport site\n",
    )?;
    fs::write(runtime.join("python.exe"), b"exe")?;
    fs::write(runtime.join("python312.dll"), b"dll")?;
    fs::write(runtime.join("python312.zip"), b"stdlib")?;
    for name in [
        "python.cat",
        "_ctypes.pyd",
        "libcrypto-3.dll",
        "unicodedata.pyd",
    ] {
        fs::write(runtime.join(name), b"runtime")?;
    }
    assert!(install::legacy_python_is_managed(&runtime));

    fs::write(runtime.join("personal.txt"), b"keep")?;
    assert!(!install::legacy_python_is_managed(&runtime));
    fs::remove_file(runtime.join("personal.txt"))?;
    fs::write(runtime.join(".complete"), b"unknown")?;
    assert!(!install::legacy_python_is_managed(&runtime));
    Ok(())
}

#[test]
#[ignore = "requires the app-managed legacy library fixture"]
fn recognizes_installed_legacy_runtime() {
    assert!(install::legacy_python_is_managed(std::path::Path::new(
        "target/test-library/python"
    )));
}

#[test]
fn conversion_plans_agree_with_caption_setup_and_block_offline_import() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let db = library_with_ffmpeg(&temp)?;
    for id in ["taraneh", "hplt"] {
        let plan = db.plan_package(id);
        assert_eq!(plan.packages, ["caption", id]);
        assert_eq!(plan.after, AfterInstall::Choose(id.into()));
        assert_eq!(plan.total_bytes, size_of("caption") + size_of(id));
        assert!(plan.requires_caption_tool());
    }
    let mut prefs = Settings::default();
    prefs.select_model("taraneh", "fa");
    let setup = db.plan_caption(&prefs, "fa");
    assert_eq!(setup.after, AfterInstall::Generate);
    assert_eq!(setup.packages, ["caption", "taraneh"]);
    assert_eq!(setup.total_bytes, db.plan_package("taraneh").total_bytes);
    assert!(!db.plan_package("vosk").requires_caption_tool());
    Ok(())
}

#[test]
fn installed_tool_allows_offline_conversion_and_costs_nothing() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let db = library_with_ffmpeg(&temp)?;
    let runtime = db.path("caption");
    fs::create_dir(&runtime)?;
    fs::write(runtime.join(".complete"), &PACKS["caption"][0].sha)?;
    for name in WORKER_FILES {
        fs::write(runtime.join(name), b"")?;
    }
    for id in ["taraneh", "hplt"] {
        let plan = db.plan_package(id);
        assert_eq!(plan.packages, [id]);
        assert!(!plan.requires_caption_tool());
        assert_eq!(plan.total_bytes, size_of(id));
    }
    let installed = db.plan_package("caption");
    assert!(installed.packages.is_empty());
    assert_eq!(installed.total_bytes, 0);
    assert_eq!(db.plan_package("video").after, AfterInstall::Preview);
    Ok(())
}

#[test]
#[ignore = "downloads the standalone inference runtime and font"]
fn downloads() -> Result<()> {
    let db = Library(std::path::absolute("target/test-library")?);
    for id in ["Vazirmatn", "caption", "argos", "base"] {
        db.install(id, None, &Progress::default())?;
        assert!(db.ready(id));
    }
    Ok(())
}
