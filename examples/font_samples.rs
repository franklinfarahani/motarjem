//! Regenerate the offline Fonts gallery from target/fonts/<name>.ttf.
//! Run with FFmpeg on PATH using cargo run --release --example font_samples.
use anyhow::{Context, Result, ensure};
use image::{GrayImage, imageops};
use motarjem::{
    library::{FONTS, Library, NOTO, Progress},
    media::{Cue, Style, preview},
};
use std::{path::PathBuf, process::Command};

fn main() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let db = Library(dir.path().to_owned());
    let source = dir.path().join("black.mp4");
    let status = Command::new(db.program("ffmpeg").context("Missing FFmpeg")?)
        .args([
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "color=black:s=540x960:d=1",
        ])
        .arg(&source)
        .status()?;
    ensure!(status.success(), "Could not generate blank frame");

    let cue = Cue {
        start: 0,
        end: 500,
        text: "سلام دنیا".into(),
    };
    let mut sheet = GrayImage::new(7 * 320, (FONTS.len() as u32).div_ceil(7) * 96);
    for (index, font) in FONTS.iter().enumerate() {
        let path = PathBuf::from(format!("target/fonts/{}.ttf", font.name));
        if font.name != NOTO {
            db.install(&font.name, Some(&path), &Progress::default())?;
        }
        let style = Style {
            font: font.name.clone(),
            crop: true,
            ..Style::default()
        };
        let frame =
            image::load_from_memory(&preview(&db, &source, Some(&cue), &style)?)?.into_luma8();
        // Drop the dark outline and shadow, then center the visible ink. Baselines
        // vary considerably between Nastaliq, Naskh and display faces.
        let mut mask = frame;
        let (mut left, mut top, mut right, mut bottom) = (mask.width(), mask.height(), 0, 0);
        for (x, y, p) in mask.enumerate_pixels_mut() {
            p[0] = (p[0].saturating_sub(30) as u16 * 255 / 225) as u8;
            if p[0] != 0 {
                left = left.min(x);
                top = top.min(y);
                right = right.max(x);
                bottom = bottom.max(y);
            }
        }
        ensure!(
            right > left && bottom > top,
            "Blank sample for {}",
            font.name
        );
        let tile = imageops::crop_imm(&mask, left, top, right - left + 1, bottom - top + 1);
        let tile = tile.to_image();
        let scale = 1.0_f32
            .max(38. / tile.height() as f32)
            .min(284. / tile.width() as f32)
            .min(64. / tile.height() as f32);
        let sample = imageops::resize(
            &tile,
            (tile.width() as f32 * scale).round() as u32,
            (tile.height() as f32 * scale).round() as u32,
            imageops::FilterType::Lanczos3,
        );
        let x = index as u32 % 7 * 320 + (320 - sample.width()) / 2;
        let y = index as u32 / 7 * 96 + (96 - sample.height()) / 2;
        imageops::replace(&mut sheet, &sample, x.into(), y.into());
    }
    sheet.save("assets/font-samples.png")?;
    Ok(())
}
