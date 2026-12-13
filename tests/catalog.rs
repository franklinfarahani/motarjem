use anyhow::Result;
use motarjem::{
    catalog::{MODELS, Role, presets, role},
    library::{FONTS, Library, NOTO, Progress, Settings},
    media::{Cue, Style, generate, preview},
};
use std::{
    env,
    path::{Path, PathBuf},
};

#[test]
fn presets_request_only_compatible_models() {
    let mut prefs = Settings::default();
    for lang in ["auto", "en", "fa"] {
        for preset in presets(lang) {
            prefs.select_model(preset.speech, lang);
            if let Some(id) = preset.translation {
                prefs.select_model(id, lang);
            }
            let packs = prefs.caption_packages(lang);
            assert_eq!(packs[0], "caption");
            assert_eq!(packs[1], preset.speech);
            let expected = match lang {
                "en" => Role::English,
                "fa" => Role::Persian,
                _ => Role::General,
            };
            assert_eq!(role(packs[1]), Some(expected));
            if lang == "fa" {
                assert_eq!(packs.len(), 2);
            } else {
                assert_eq!(role(packs[2]), Some(Role::Translation));
                assert_eq!(Some(packs[2]), preset.translation);
            }
        }
    }
    assert_eq!(
        prefs.caption_packages("en"),
        ["caption", "small.en", "madlad"]
    );
    assert_eq!(
        prefs.caption_packages("auto"),
        ["caption", "small", "madlad"]
    );
    for model in MODELS {
        assert!(motarjem::library::size_of(model.id) > 0);
    }
}

#[test]
fn existing_choices_migrate_and_invalid_cross_language_settings_are_rejected() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let db = Library(dir.path().to_owned());
    let file = dir.path().join("preferences.json");
    std::fs::write(
        &file,
        r#"{"speech":"base","translation":"argos","specialist":false}"#,
    )?;
    let mut prefs = db.load();
    assert_eq!(prefs.caption_packages("en"), ["caption", "base", "argos"]);
    assert_eq!(prefs.caption_packages("fa"), ["caption", "base"]);
    prefs.select_model("tiny.en", "en");
    prefs.select_model("marian", "en");
    prefs.select_model("vosk", "fa");
    prefs.select_model("hplt", "fa");
    db.save(&prefs)?;
    let mut saved = db.load();
    assert_eq!(saved.caption_packages("auto"), ["caption", "base", "argos"]);
    assert_eq!(
        saved.caption_packages("en"),
        ["caption", "tiny.en", "marian"]
    );
    assert_eq!(saved.caption_packages("fa"), ["caption", "vosk"]);
    for id in ["vosk", "tiny.en", "marian"] {
        saved.forget_model(id);
    }
    assert_eq!(saved.caption_packages("en"), ["caption", "base", "argos"]);
    assert_eq!(saved.caption_packages("fa"), ["caption", "base"]);
    std::fs::write(
        file,
        r#"{"speech":"base.en","persian":"m2m","translation":"tiny","english":"vosk","english_translation":"base"}"#,
    )?;
    let sanitized = db.load();
    assert_eq!(
        sanitized.caption_packages("auto"),
        ["caption", "small", "madlad"]
    );
    assert_eq!(
        sanitized.caption_packages("en"),
        ["caption", "small", "madlad"]
    );
    assert_eq!(sanitized.caption_packages("fa"), ["caption", "persian"]);
    Ok(())
}

#[test]
#[ignore = "downloads missing models and requires English and Farsi sample videos"]
fn expanded_catalog() -> Result<()> {
    let db = Library(std::path::absolute("target/catalog-check/کتابخانه")?);
    let source = Path::new("target/catalog-check");
    for id in [
        "caption", "tiny", "tiny.en", "base.en", "small.en", "vosk", "taraneh", "marian", "m2m",
        "hplt", "argos",
    ] {
        let folder = source.join(id);
        db.install(
            id,
            folder.is_dir().then_some(folder.as_path()),
            &Progress::default(),
        )?;
        assert!(db.ready(id), "Installation failed for {id}");
    }
    for (lang, speech, translator) in [
        ("en", "tiny.en", "argos"),
        ("en", "base.en", "marian"),
        ("en", "small.en", "hplt"),
        ("auto", "tiny", "m2m"),
        ("fa", "vosk", "argos"),
        ("fa", "taraneh", "argos"),
    ] {
        let file = if lang == "fa" {
            "target/مثال فارسی.mp4"
        } else {
            "target/sample.mp4"
        };
        let mut prefs = Settings::default();
        prefs.select_model(speech, lang);
        prefs.select_model(translator, lang);
        let cues = generate(&db, &std::path::absolute(file)?, lang, &prefs)?;
        println!("{lang} {speech} {translator} {cues:?}");
        assert!(cues.iter().any(|c| {
            c.text
                .chars()
                .any(|ch| ('\u{620}'..='\u{6ff}').contains(&ch))
        }));
        assert!(
            cues.iter()
                .all(|c| !c.text.trim().is_empty() && c.start < c.end)
        );
        assert!(cues.windows(2).all(|pair| pair[0].end <= pair[1].start));
    }
    Ok(())
}
#[test]
#[ignore = "requires local font fixture folder and speech video"]
fn all_google_fonts() -> Result<()> {
    let folder = tempfile::tempdir()?;
    let db = Library(folder.path().to_owned());
    let source = std::path::absolute(env::var("MOTARJEM_SAMPLE")?)?;
    let mut frames = std::collections::HashSet::new();
    let cue = Cue {
        start: 0,
        end: 1000,
        text: "پژوهش فارسی، چطور هستید؟".into(),
    };
    for font in FONTS.iter() {
        let path = PathBuf::from(format!("target/fonts/{}.ttf", font.name));
        let data = std::fs::read(&path)?;
        let face = ttf_parser::Face::parse(&data, 0).unwrap();
        assert!(
            face.names()
                .into_iter()
                .any(|n| n.name_id == 1 && n.to_string().as_deref() == Some(&font.family))
        );
        assert_eq!(face.glyph_index('چ').is_none(), font.fallback);
        if font.name != NOTO {
            db.install(&font.name, Some(&path), &Progress::default())?;
        }
        let style = Style {
            font: font.name.clone(),
            ..Style::default()
        };
        let bytes = preview(&db, &source, Some(&cue), &style)?;
        if !frames.insert(bytes) {
            println!("Identical output for {}", font.name);
        }
    }
    println!("{} different frames", frames.len());
    assert!(frames.len() >= 54);
    Ok(())
}

#[test]
#[ignore = "requires staged speech models and MADLAD weights"]
fn quality_models() -> Result<()> {
    let db = Library(std::path::absolute("target/test-library")?);
    let p = Settings::default();
    db.install("caption", None, &Progress::default())?;
    for (id, folder) in [
        ("madlad", "target/madlad"),
        ("small", "models"),
        ("persian", "models/persian"),
    ] {
        db.install(id, Some(Path::new(folder)), &Progress::default())?;
    }
    for (input, lang) in [("target/sample.mp4", "en"), ("target/مثال فارسی.mp4", "fa")] {
        let path = std::path::absolute(input)?;
        let cues = generate(&db, &path, lang, &p)?;
        println!("{cues:?}");
        assert!(!cues.is_empty() && cues.iter().all(|c| c.start < c.end));
        assert!(cues.windows(2).all(|w| w[0].end <= w[1].start));
        assert!(cues.iter().any(|c| {
            c.text
                .chars()
                .any(|ch| ('\u{600}'..='\u{6ff}').contains(&ch))
        }));
    }
    Ok(())
}
