use super::*;
use super::{install::unpack, transfer::run_install_step};
use std::{os::windows::process::CommandExt, path::Path, process::Command, sync::atomic::Ordering};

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
fn conversion_plans_agree_with_caption_setup_and_block_offline_import() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let db = Library(temp.path().to_owned());
    for id in ["taraneh", "hplt"] {
        let plan = db.plan_package(id);
        assert_eq!(plan.packages, ["python", id]);
        assert_eq!(plan.after, AfterInstall::Choose(id.into()));
        assert_eq!(plan.total_bytes, size_of("python") + size_of(id));
        assert!(plan.requires_caption_tool());
    }
    let mut prefs = Settings::default();
    prefs.select_model("taraneh", "fa");
    let setup = db.plan_caption(&prefs, "fa");
    assert_eq!(setup.after, AfterInstall::Generate);
    assert_eq!(setup.packages, ["python", "taraneh"]);
    assert_eq!(setup.total_bytes, db.plan_package("taraneh").total_bytes);
    assert!(!db.plan_package("vosk").requires_caption_tool());
    Ok(())
}

#[test]
fn installed_tool_allows_offline_conversion_and_costs_nothing() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let db = Library(temp.path().to_owned());
    let runtime = db.path("python");
    fs::create_dir(&runtime)?;
    fs::write(runtime.join(".complete"), b"v2")?;
    fs::write(runtime.join("python.exe"), b"")?;
    for id in ["taraneh", "hplt"] {
        let plan = db.plan_package(id);
        assert_eq!(plan.packages, [id]);
        assert!(!plan.requires_caption_tool());
        assert_eq!(plan.total_bytes, size_of(id));
    }
    let installed = db.plan_package("python");
    assert!(installed.packages.is_empty());
    assert_eq!(installed.total_bytes, 0);
    assert_eq!(db.plan_package("video").after, AfterInstall::Preview);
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
