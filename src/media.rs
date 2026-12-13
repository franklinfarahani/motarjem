use crate::library::{Library, NO_CONSOLE, NOTO, Settings};
use anyhow::{Context, Result, bail, ensure};
use serde::Deserialize;
use std::{
    fs,
    io::Write,
    os::windows::process::CommandExt,
    path::Path,
    process::{Command, Output},
};
use tempfile::{Builder, TempDir};

pub const FONT: &[u8] = include_bytes!("../assets/NotoSansArabic.ttf");
const WORKER: &str = include_str!("inference.py");

#[derive(Clone, Debug, Deserialize)]
pub struct Cue {
    pub start: u64,
    pub end: u64,
    pub text: String,
}

#[derive(Clone)]
pub struct Style {
    pub font: String,
    pub crop: bool,
    pub yellow: bool,
    pub caption_x: u8,
    pub caption_y: u8,
}

impl Default for Style {
    fn default() -> Self {
        let prefs = Settings::default();
        Self {
            font: prefs.font,
            crop: false,
            yellow: false,
            caption_x: prefs.caption_x,
            caption_y: prefs.caption_y,
        }
    }
}

/// Only transform user-facing text. File paths, time codes in files and ASS
/// coordinates must retain their machine-readable digits.
pub fn persian_digits(text: &str) -> String {
    text.chars()
        .map(|c| match c {
            '0'..='9' => char::from_u32(0x06f0 + c as u32 - '0' as u32).unwrap(),
            '٠'..='٩' => char::from_u32(0x06f0 + c as u32 - '٠' as u32).unwrap(),
            _ => c,
        })
        .collect()
}

pub fn clock(ms: u64) -> String {
    format!(
        "{:02}:{:02}.{:02}",
        ms / 60000,
        ms / 1000 % 60,
        ms / 10 % 100
    )
}

fn ass_time(ms: u64) -> String {
    format!("{}:{}", ms / 3600000, clock(ms % 3600000))
}

fn captions(cues: &[Cue], style: &Style) -> String {
    let color = if style.yellow {
        "&H0045DEFF"
    } else {
        "&H00FFFFFF"
    };
    let font = crate::library::FONTS
        .iter()
        .find(|f| f.name == style.font)
        .map(|f| &f.family)
        .expect("validated Google font");
    let x = u32::from(style.caption_x.clamp(20, 80)) * 1080 / 100;
    // Reflow long lines as their centre approaches either edge of the frame.
    let margin = 122.max(540 - x.min(1080 - x) + 24);
    let mut script = format!("[Script Info]
ScriptType: v4.00+
PlayResX: 1080
PlayResY: 1920
WrapStyle: 0
ScaledBorderAndShadow: yes
YCbCr Matrix: TV.709

[V4+ Styles]
Format: Name,Fontname,Fontsize,PrimaryColour,SecondaryColour,OutlineColour,BackColour,Bold,Italic,Underline,StrikeOut,ScaleX,ScaleY,Spacing,Angle,BorderStyle,Outline,Shadow,Alignment,MarginL,MarginR,MarginV,Encoding
Style: Main,{font},123,{color},{color},&H00111018,&H80111018,-1,0,0,0,100,100,0,0,1,6,3,5,{margin},{margin},0,1

[Events]
Format: Layer,Start,End,Style,Name,MarginL,MarginR,MarginV,Effect,Text
");
    let y = u32::from(style.caption_y.clamp(15, 85)) * 1920 / 100;
    for c in cues.iter().filter(|c| !c.text.trim().is_empty()) {
        // Keep literal text out of the ASS override and escape syntax.
        let text = persian_digits(&c.text)
            .replace('{', "｛")
            .replace('}', "｝")
            .replace('\\', "＼")
            .replace('\r', "")
            // libass can resolve trailing neutral punctuation against its LTR
            // paragraph direction. Bound every explicit line with RTL marks.
            .replace('\n', "\u{200f}\\N\u{200f}");
        let text = if matches!(font.as_str(), "Alkalami" | "Ruwudu") {
            text.split(' ')
                .map(|w| {
                    if w.contains('چ') {
                        format!("{{\\fnNoto Sans Arabic}}{w}{{\\r}}")
                    } else {
                        w.into()
                    }
                })
                .collect::<Vec<_>>()
                .join(" ")
        } else {
            text
        };
        script.push_str(&format!(
            "Dialogue: 0,{},{},Main,,0,0,0,,{{\\pos({x},{y})}}\u{200f}{}\u{200f}\n",
            ass_time(c.start),
            ass_time(c.end),
            text
        ));
    }
    script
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

pub fn generate(db: &Library, source: &Path, language: &str, prefs: &Settings) -> Result<Vec<Cue>> {
    let python = db.path("python").join("python.exe");
    ensure!(
        db.needed(prefs, language).is_empty(),
        "Missing language resources"
    );
    let dir = TempDir::new()?;
    let worker = dir.path().join("inference.py");
    fs::write(&worker, WORKER)?;
    fs::write(
        dir.path().join("translators.py"),
        include_str!("translators.py"),
    )?;
    let result = checked(
        Command::new(python)
            .args(["-B", "-X", "utf8"])
            .arg(worker)
            .arg(&db.0)
            .arg(source)
            .arg(language)
            .arg(prefs.speech_for(language))
            .arg(prefs.translator_for(language))
            .arg(
                if language == "auto" && prefs.specialist && db.ready(&prefs.persian) {
                    &prefs.persian
                } else {
                    ""
                },
            ),
    )?;
    let mut cues: Vec<Cue> = serde_json::from_slice(&result.stdout)?;
    for c in &mut cues {
        c.text = persian_digits(&c.text).replace('ي', "ی").replace('ك', "ک");
    }
    ensure!(
        !cues.is_empty(),
        "No speech detected. Check the audio or choose a spoken language."
    );
    Ok(cues)
}

pub(super) fn renderer(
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

#[derive(Debug)]
pub struct MediaInfo {
    pub duration: u64,
    pub has_audio: bool,
}

fn parse_probe(bytes: &[u8]) -> Result<MediaInfo> {
    #[derive(Deserialize)]
    struct Probe {
        streams: Vec<Stream>,
        format: Format,
    }
    #[derive(Deserialize)]
    struct Stream {
        codec_type: String,
    }
    #[derive(Deserialize)]
    struct Format {
        duration: String,
    }
    let data: Probe = serde_json::from_slice(bytes)?;
    let seconds = data.format.duration.parse::<f64>()?;
    ensure!(
        seconds.is_finite() && seconds > 0.,
        "Invalid video duration"
    );
    ensure!(
        data.streams.iter().any(|s| s.codec_type == "video"),
        "No video track"
    );
    Ok(MediaInfo {
        duration: ((seconds * 1000.) as u64).max(1),
        has_audio: data.streams.iter().any(|s| s.codec_type == "audio"),
    })
}

pub fn probe(db: &Library, source: &Path) -> Result<MediaInfo> {
    let data = checked(
        Command::new(db.program("ffprobe").context("FFprobe is missing")?)
            .args([
                "-v",
                "error",
                "-show_entries",
                "format=duration:stream=codec_type",
                "-of",
                "json",
            ])
            .arg(source),
    )?;
    parse_probe(&data.stdout)
}

pub fn duration(db: &Library, source: &Path) -> Result<u64> {
    Ok(probe(db, source)?.duration)
}

#[test]
fn probe_distinguishes_preview_from_transcription() {
    let parse = |types: &[&str], duration: &str| {
        let streams: Vec<_> = types
            .iter()
            .map(|t| serde_json::json!({"codec_type":t}))
            .collect();
        parse_probe(
            serde_json::json!({"streams":streams,"format":{"duration":duration}})
                .to_string()
                .as_bytes(),
        )
    };
    let valid = parse(&["video", "audio"], "1.25").unwrap();
    assert_eq!(valid.duration, 1250);
    assert!(valid.has_audio);
    assert!(!parse(&["video", "subtitle"], "5").unwrap().has_audio);
    assert!(parse(&["audio"], "2").is_err());
    for duration in ["0", "-1", "NaN", "N/A", "inf"] {
        assert!(parse(&["video", "audio"], duration).is_err());
    }
    assert!(parse_probe(b"bad mp4").is_err());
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

pub fn save_srt(path: &Path, cues: &[Cue]) -> Result<()> {
    ensure!(
        cues.iter().any(|c| !c.text.trim().is_empty()),
        "Add caption text before exporting."
    );
    let mut temp = Builder::new().tempfile_in(path.parent().context("Invalid folder")?)?;
    let stamp = |ms: u64| {
        format!(
            "{:02}:{:02}:{:02},{:03}",
            ms / 3600000,
            ms / 60000 % 60,
            ms / 1000 % 60,
            ms % 1000
        )
    };
    for (i, c) in cues
        .iter()
        .filter(|c| !c.text.trim().is_empty())
        .enumerate()
    {
        // Blank lines terminate SRT cues, even when they came from a pasted caption.
        let text = c
            .text
            .trim()
            .split(['\r', '\n'])
            .filter(|line| !line.trim().is_empty())
            .collect::<Vec<_>>()
            .join("\r\n");
        writeln!(
            temp,
            "{}\r\n{} --> {}\r\n{}\r\n\r",
            i + 1,
            stamp(c.start),
            stamp(c.end),
            persian_digits(&text)
        )?;
    }
    temp.persist_noclobber(path).context("Could not save SRT")?;
    Ok(())
}

#[cfg(test)]
mod tests {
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
                yellow: crop,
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
}
