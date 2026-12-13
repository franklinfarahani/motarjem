use std::path::PathBuf;

use motarjem_marian::Marian;

fn repo_target_path(relative: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../target")
        .join(relative)
}

fn assert_persian_captions(translations: &[String]) {
    assert_eq!(translations.len(), 5);
    assert_eq!(translations[2], "");
    for (index, keyword) in [(0, "سلام"), (1, "کلید"), (3, "قطار"), (4, "ببند")] {
        assert!(
            translations[index].replace('ي', "ی").contains(keyword),
            "missing {keyword:?} in {:?}",
            translations[index]
        );
    }
}

#[test]
#[ignore = "requires the Marian model pack and native ONNX Runtime fixture"]
fn marian_fixture_regressions() -> anyhow::Result<()> {
    let pack = repo_target_path("test-library/marian");
    let ort_dll = repo_target_path("native/runtime/onnxruntime.dll");
    let mut marian = Marian::load(&pack, &ort_dll, 2)?;

    let english = vec![
        "Hello, how are you?".to_owned(),
        "I forgot my keys at home.".to_owned(),
        String::new(),
        "The train leaves at seven o'clock.".to_owned(),
        "Please close the door.".to_owned(),
    ];
    assert_persian_captions(&marian.translate(&english)?);

    let thank_you = marian.translate(&["Thank you.".to_owned()])?;
    assert!(!thank_you[0]
        .chars()
        .any(|character| matches!(character as u32, 0x202a..=0x202e | 0x2066..=0x2069)));

    let long = format!(
        "{}The train leaves at seven o'clock.",
        "Hello, how are you? ".repeat(30)
    );
    let translated = marian.translate(&[long])?;
    assert!(
        translated[0].contains("قطار"),
        "long-context translation lost the final sentence: {:?}",
        translated[0]
    );

    assert_eq!(marian.translate(&[])?, Vec::<String>::new());
    assert_eq!(marian.translate(&["  ".to_owned()])?, vec![String::new()]);
    Ok(())
}
