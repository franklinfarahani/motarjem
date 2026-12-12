use anyhow::Result;
use motarjem::{
    library::{FONTS, Library, NOTO, Progress, Settings},
    media::{Cue, Style, generate, preview},
};
use std::{
    env,
    path::{Path, PathBuf},
};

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
