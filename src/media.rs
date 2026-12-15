//! FFmpeg rendering for still frames, playback and MP4 export.

mod generation;
pub mod player;
mod probe;
mod subtitles;
#[cfg(test)]
mod tests;

pub use generation::generate;
pub(crate) use generation::release_worker;
pub use probe::{MediaInfo, duration, probe};
use subtitles::captions;
pub use subtitles::{clock, persian_digits, save_srt, save_srt_with_digits};

use crate::library::{Library, NO_CONSOLE, NOTO, Settings};
use anyhow::{Context, Result, bail, ensure};
use serde::Deserialize;
use std::{
    fs,
    os::windows::process::CommandExt,
    path::Path,
    process::{Command, Output},
};
use tempfile::{Builder, TempDir};

pub const FONT: &[u8] = include_bytes!("../assets/NotoSansArabic.ttf");

#[derive(Clone, Debug, Deserialize)]
pub struct Cue {
    pub start: u64,
    pub end: u64,
    pub text: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    Outline,
    Box,
    None,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Alignment {
    Left,
    Center,
    Right,
}

/// Shared by the interactive preview, playback and the 1080 × 1920 export.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Appearance {
    pub size: u8,
    pub bold: bool,
    pub italic: bool,
    pub persian_digits: bool,
    pub effect: Effect,
    /// Outline or box color in 0xRRGGBB order.
    pub effect_color: u32,
    pub outline: u8,
    pub opacity: u8,
    pub shadow: u8,
    pub alignment: Alignment,
    pub max_width: u8,
}

impl Appearance {
    /// Horizontal bounds in the 1080px output frame, shared by libass and playback hit testing.
    pub fn wrap_region(self, caption_x: u8) -> std::ops::Range<u32> {
        let x = u32::from(caption_x.clamp(20, 80)) * 1080 / 100;
        // Narrow the region at either edge without moving its center or clipping the stroke.
        let half = (u32::from(self.max_width.clamp(45, 92)) * 540 / 100).min(x.min(1080 - x) - 24);
        x - half..x + half
    }
}

impl Default for Appearance {
    fn default() -> Self {
        Self {
            size: 123,
            bold: true,
            italic: false,
            persian_digits: true,
            effect: Effect::Outline,
            effect_color: 0x111018,
            outline: 6,
            opacity: 82,
            shadow: 3,
            alignment: Alignment::Center,
            max_width: 80,
        }
    }
}

#[derive(Clone)]
pub struct Style {
    pub appearance: Appearance,
    pub font: String,
    pub crop: bool,
    /// Caption fill in 0xRRGGBB order.
    pub color: u32,
    pub caption_x: u8,
    pub caption_y: u8,
}

impl Default for Style {
    fn default() -> Self {
        let prefs = Settings::default();
        Self {
            appearance: Appearance::default(),
            font: prefs.font,
            crop: false,
            color: 0xffffff,
            caption_x: prefs.caption_x,
            caption_y: prefs.caption_y,
        }
    }
}

fn checked(command: &mut Command) -> Result<Output> {
    let output = command
        .creation_flags(NO_CONSOLE)
        .output()
        .with_context(|| {
            format!(
                "Could not start {}",
                command.get_program().to_string_lossy()
            )
        })?;
    if !output.status.success() {
        let error = String::from_utf8_lossy(&output.stderr);
        let cause = error
            .lines()
            .rev()
            .find(|l| !l.is_empty())
            .unwrap_or("Process failed");
        bail!("{cause}");
    }
    Ok(output)
}

fn renderer(
    db: &Library,
    source: &Path,
    cues: &[Cue],
    style: &Style,
) -> Result<(TempDir, Command, String)> {
    let (dir, ffmpeg) = caption_renderer(db, cues, style)?;
    ensure!(source.is_absolute(), "Select a video using its full path");
    // Only fixed, relative names enter the filter graph. Drive letters and punctuation
    // in the user's paths are passed directly as process arguments.
    let layout = if style.crop {
        "scale=1080:1920:force_original_aspect_ratio=increase,crop=1080:1920"
    } else {
        "split[base][clip];[base]scale=270:480:force_original_aspect_ratio=increase,crop=270:480,boxblur=15:2,eq=brightness=-0.18,scale=1080:1920[bg];[clip]scale=1080:1920:force_original_aspect_ratio=decrease:force_divisible_by=2[fg];[bg][fg]overlay=(W-w)/2:(H-h)/2"
    };
    let ass = if cues.is_empty() {
        String::new()
    } else {
        format!(",{ASS}")
    };
    Ok((dir, ffmpeg, format!("[0:V:0]{layout},setsar=1{ass}")))
}

const ASS: &str = "ass=text.ass:fontsdir=fonts:shaping=complex";

fn caption_renderer(db: &Library, cues: &[Cue], style: &Style) -> Result<(TempDir, Command)> {
    let dir = TempDir::new()?;
    if !cues.is_empty() {
        fs::create_dir(dir.path().join("fonts"))?;
        fs::write(dir.path().join("fonts/NotoSansArabic.ttf"), FONT)?;
        if style.font != NOTO {
            fs::copy(
                db.path(&style.font).join("font.ttf"),
                dir.path().join("fonts/selected.ttf"),
            )?;
        }
        fs::write(dir.path().join("text.ass"), captions(cues, style))?;
    }
    let mut ffmpeg = Command::new(db.program("ffmpeg").context("FFmpeg is missing")?);
    ffmpeg.creation_flags(NO_CONSOLE);
    ffmpeg
        .current_dir(dir.path())
        .args(["-hide_banner", "-nostdin", "-loglevel", "error", "-y"]);
    Ok((dir, ffmpeg))
}

/// A transparent still of the same libass layer used in playback and export.
/// The UI moves this texture without running a decoder for every mouse event.
pub fn caption_layer(db: &Library, cue: &Cue, style: &Style) -> Result<image::RgbaImage> {
    let still = Cue {
        start: 0,
        end: 1000,
        text: cue.text.clone(),
    };
    let (_dir, mut cmd) = caption_renderer(db, &[still], style)?;
    let out = checked(cmd.args([
        "-f",
        "lavfi",
        "-i",
        "color=black@0:s=1080x1920,format=bgra",
        "-vf",
        &format!("{ASS}:alpha=1,scale=540:960"),
        "-frames:v",
        "1",
        "-pix_fmt",
        "bgra",
        "-f",
        "rawvideo",
        "pipe:1",
    ]))?;
    image::RgbaImage::from_raw(540, 960, out.stdout).context("Invalid caption layer")
}

pub fn preview(db: &Library, source: &Path, cue: Option<&Cue>, style: &Style) -> Result<Vec<u8>> {
    let time = cue.map_or(0, |c| c.start + (c.end - c.start) / 2);
    preview_at(db, source, cue, style, time)
}

pub fn preview_at(
    db: &Library,
    source: &Path,
    cue: Option<&Cue>,
    style: &Style,
    time: u64,
) -> Result<Vec<u8>> {
    // Seeking resets the filter clock. Hold the selected cue over the decoded frame.
    let still = cue.map(|c| Cue {
        start: 0,
        end: 60000,
        text: c.text.clone(),
    });
    let render = |seek: u64, tail: &str| -> Result<Vec<u8>> {
        let (_dir, mut cmd, graph) = renderer(db, source, still.as_slice(), style)?;
        let result = checked(
            cmd.arg("-ss")
                .arg(format!("{:.3}", seek as f64 / 1000.))
                .arg("-i")
                .arg(source)
                .arg("-filter_complex")
                .arg(format!("{graph},scale=540:960{tail}[v]"))
                .args([
                    "-map",
                    "[v]",
                    "-frames:v",
                    "1",
                    "-c:v",
                    "png",
                    "-f",
                    "image2pipe",
                    "pipe:1",
                ]),
        )?;
        Ok(result.stdout)
    };
    let mut frame = render(time, "")?;
    if frame.is_empty() && time > 0 {
        // The duration is past the last video timestamp. Retry an empty seek
        // with the last frame of a bounded, downscaled look-back window.
        frame = render(time.saturating_sub(1000), ",trim=duration=1,reverse")?;
    }
    ensure!(!frame.is_empty(), "No frame found at this caption time");
    Ok(frame)
}

pub fn export(
    db: &Library,
    source: &Path,
    target: &Path,
    cues: &[Cue],
    style: &Style,
) -> Result<()> {
    if target.exists() {
        return Err(std::io::Error::from(std::io::ErrorKind::AlreadyExists))
            .context("Choose a new filename. Existing files are protected.");
    }
    ensure!(
        cues.iter().any(|c| !c.text.trim().is_empty()),
        "Add caption text before exporting."
    );
    let (_dir, mut cmd, graph) = renderer(db, source, cues, style)?;
    let temp = Builder::new()
        .suffix(".mp4")
        .tempfile_in(target.parent().context("Invalid folder")?)?;
    checked(
        cmd.arg("-i")
            .arg(source)
            .arg("-filter_complex")
            .arg(format!("{graph}[v]"))
            .args([
                "-map",
                "[v]",
                "-map",
                "0:a:0?",
                "-c:v",
                "libx264",
                "-preset",
                "veryfast",
                "-crf",
                "18",
                "-pix_fmt",
                "yuv420p",
                "-c:a",
                "aac",
                "-b:a",
                "192k",
                "-movflags",
                "+faststart",
            ])
            .arg(temp.path()),
    )?;
    temp.persist_noclobber(target)
        .context("Could not save MP4")?;
    Ok(())
}
