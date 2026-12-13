use super::{Cue, Style};
use anyhow::{Context, Result, ensure};
use std::{io::Write, path::Path};
use tempfile::Builder;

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

pub(super) fn captions(cues: &[Cue], style: &Style) -> String {
    // ASS stores opaque colors in &H00BBGGRR order.
    let [_, r, g, b] = style.color.to_be_bytes();
    let color = format!("&H00{b:02X}{g:02X}{r:02X}");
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
