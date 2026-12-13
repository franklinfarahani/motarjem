use super::*;
use std::{env, path::PathBuf};
#[test]
fn safe_ass_and_timing() {
    let text = captions(
        &[Cue {
            start: 3599999,
            end: 3600012,
            text: "سلام\n{\\b1} تست".into(),
        }],
        &Style::default(),
    );
    assert!(text.contains("0:59:59.99,1:00:00.01"));
    assert!(text.contains("سلام\u{200f}\\N\u{200f}｛＼b۱｝ تست"));
    assert_eq!(text.matches("{\\").count(), 1);
    assert!(text.contains("{\\pos(540,1440)}"));
}

#[test]
fn caption_fill_uses_ass_channel_order_for_both_colors() {
    for (color, ass) in [
        (0xffffff, "FFFFFF"),
        (0xffde45, "45DEFF"),
        (0x0423bd, "BD2304"),
    ] {
        let style = Style {
            color,
            ..Style::default()
        };
        assert!(captions(&[], &style).contains(&format!(",&H00{ass},&H00{ass},")));
    }
}

#[test]
fn persian_caption_text_and_vertical_anchors() {
    let cue = Cue {
        start: 0,
        end: 1000,
        text: "من گرسنمه.\nساعت 12:٣۴!".into(),
    };
    for (percent, y) in [(0, 288), (20, 384), (50, 960), (75, 1440), (100, 1632)] {
        let style = Style {
            caption_x: percent,
            caption_y: percent,
            ..Style::default()
        };
        let x = u32::from(percent.clamp(20, 80)) * 1080 / 100;
        let script = captions(std::slice::from_ref(&cue), &style);
        assert!(script.ends_with(&format!(
            "{{\\pos({x},{y})}}\u{200f}من گرسنمه.\u{200f}\\N\u{200f}ساعت ۱۲:۳۴!\u{200f}\n"
        )));
    }
    assert_eq!(
        persian_digits("0123456789 ٠١٢٣٤٥٦٧٨٩"),
        "۰۱۲۳۴۵۶۷۸۹ ۰۱۲۳۴۵۶۷۸۹"
    );
}

#[test]
#[ignore = "requires FFmpeg with libass"]
fn rendered_persian_punctuation_and_position() -> Result<()> {
    let folder = TempDir::new()?;
    let db = Library(folder.path().into());
    let source = folder.path().join("black.mp4");
    checked(
        Command::new(db.program("ffmpeg").context("FFmpeg missing")?)
            .args([
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "color=black:s=540x960:d=1",
            ])
            .arg(&source),
    )?;
    // Check actual pixels through the BGRA overlay, playback graph and encoded MP4.
    let style = Style {
        color: 0x2ed1ac,
        ..Style::default()
    };
    let cue = Cue {
        start: 0,
        end: 1000,
        text: "سلام دنیا".into(),
    };
    let teal = |r: u8, g: u8, b: u8| r < 80 && g > 170 && b > 130;
    assert!(
        caption_layer(&db, &cue, &style)?
            .pixels()
            .any(|p| teal(p[2], p[1], p[0]))
    );
    let target = folder.path().join("teal.mp4");
    export(&db, &source, &target, std::slice::from_ref(&cue), &style)?;
    for bytes in [
        preview(&db, &source, Some(&cue), &style)?,
        preview_at(&db, &target, None, &style, 500)?,
    ] {
        let frame = image::load_from_memory(&bytes)?.into_rgb8();
        assert!(frame.pixels().any(|p| teal(p[0], p[1], p[2])));
    }
    let end = duration(&db, &source)?;
    assert!(preview_at(&db, &source, None, &Style::default(), end)?.starts_with(b"\x89PNG"));
    for (caption_x, caption_y) in [(35, 15), (50, 50), (50, 75), (65, 85)] {
        let style = Style {
            caption_x,
            caption_y,
            ..Style::default()
        };
        let cue = Cue {
            start: 0,
            end: 500,
            text: "من گرسنمه.".into(),
        };
        let frame =
            image::load_from_memory(&preview(&db, &source, Some(&cue), &style)?)?.into_luma8();
        let layer = caption_layer(&db, &cue, &style)?;
        assert_eq!(layer.get_pixel(0, 0)[3], 0);
        assert!(layer.pixels().any(|p| p[3] > 200));
        let mut columns = vec![0; frame.width() as usize];
        let mut ys = Vec::new();
        for (x, y, p) in frame.enumerate_pixels() {
            if p[0] > 120 {
                columns[x as usize] += 1;
                ys.push(y as i32);
            }
        }
        let left = columns
            .iter()
            .position(|&n| n > 0)
            .expect("visible caption");
        let right = columns.iter().rposition(|&n| n > 0).unwrap();
        let center = (left + right) / 2;
        assert!(
            center.abs_diff(usize::from(caption_x) * 540 / 100) < 12,
            "unexpected horizontal centre {center}"
        );
        let y = i32::from(caption_y) * 960 / 100;
        assert!(
            !ys.is_empty() && ys.iter().all(|v| (v - y).abs() < 45),
            "Wrong caption position at {caption_y}%"
        );
        // For this phrase the isolated period is the small leftmost component.
        let first = columns
            .iter()
            .skip_while(|n| **n == 0)
            .take_while(|n| **n > 0)
            .count();
        let last = columns
            .iter()
            .rev()
            .skip_while(|n| **n == 0)
            .take_while(|n| **n > 0)
            .count();
        assert!(
            first < 9 && last > first,
            "Unexpected edge glyph widths {first}, {last}"
        );
    }
    Ok(())
}

#[test]
fn srt_is_utf8_and_never_overwrites() -> Result<()> {
    let folder = TempDir::new()?;
    let file = folder.path().join("سلام.srt");
    let cues = [Cue {
        start: 67,
        end: 1289,
        text: "سلام 123!\n \n\r\nخط دوم".into(),
    }];
    save_srt(&file, &cues)?;
    let err = save_srt(&file, &cues).unwrap_err();
    assert_eq!(
        err.root_cause()
            .downcast_ref::<std::io::Error>()
            .unwrap()
            .kind(),
        std::io::ErrorKind::AlreadyExists
    );
    let empty = folder.path().join("empty.srt");
    assert!(save_srt(&empty, &[]).is_err());
    assert!(!empty.exists());
    assert_eq!(
        fs::read_to_string(file)?,
        "1\r\n00:00:00,067 --> 00:00:01,289\r\nسلام ۱۲۳!\r\nخط دوم\r\n\r\n"
    );
    Ok(())
}

#[test]
#[ignore = "requires local runtime, FFmpeg and MOTARJEM_SAMPLE pointing to speech video"]
fn workflow() -> Result<()> {
    let video = PathBuf::from(env::var("MOTARJEM_SAMPLE")?).canonicalize()?;
    let db = Library(std::path::absolute("target/test-library")?);
    let prefs = Settings {
        speech: "base".into(),
        translation: "argos".into(),
        ..Default::default()
    };
    let mut cues = generate(&db, &video, "auto", &prefs)?;
    println!("{cues:?}");
    assert!(
        cues.iter()
            .any(|c| c.text.chars().any(|v| ('\u{600}'..='\u{6ff}').contains(&v)))
    );
    cues[0].text = "سلام دنیا، چطوری؟".into();
    let folder = TempDir::new()?;
    let target = folder.path().join("ویدیو.mp4");
    for crop in [false, true] {
        let style = Style {
            crop,
            color: if crop { 0xffde45 } else { 0xffffff },
            caption_x: 50,
            caption_y: if crop { 20 } else { 75 },
            font: if crop {
                "Vazirmatn".into()
            } else {
                NOTO.into()
            },
        };
        let frame = preview(&db, &video, Some(&cues[0]), &style)?;
        assert!(frame.starts_with(b"\x89PNG"));
        let bare = preview(
            &db,
            &video,
            Some(&Cue {
                text: String::new(),
                ..cues[0].clone()
            }),
            &style,
        )?;
        assert_ne!(frame, bare, "Caption must change the rendered frame");
    }
    let moved = Style {
        caption_x: 35,
        caption_y: 28,
        ..Style::default()
    };
    export(&db, &video, &target, &cues, &moved)?;
    assert!(export(&db, &video, &target, &cues, &Style::default()).is_err());
    assert!(target.metadata()?.len() > 0);
    Ok(())
}
