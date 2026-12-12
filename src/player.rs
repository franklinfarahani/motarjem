//! Bounded preview pipeline. The export ASS graph runs at the original cue times.
//! Dropping the receiver stops both decoders, including when the window closes.
use crate::{
    library::{Library, NO_CONSOLE},
    media::{self, Cue, Style},
};
use anyhow::{Context, Result, ensure};
use async_channel::{Receiver, Sender};
use gpui::RenderImage;
use image::{Frame, RgbaImage};
use rodio::{OutputStream, Sink, buffer::SamplesBuffer};
use std::os::windows::process::CommandExt;
use std::{
    io::{ErrorKind, Read},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

const W: u32 = 360;
const H: u32 = 640;
const FPS: u64 = 24;

pub struct Picture {
    pub ms: u64,
    pub data: Arc<RenderImage>,
    pub sound: bool,
}
pub type Stream = Receiver<Result<Picture>>;

struct Decoder(Child);
impl Drop for Decoder {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn decoder(command: &mut Command) -> Result<Decoder> {
    Ok(Decoder(
        command
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .creation_flags(NO_CONSOLE)
            .spawn()?,
    ))
}

fn chunk(reader: &mut impl Read) -> Option<SamplesBuffer<i16>> {
    let mut bytes = vec![0u8; 19200]; // 100 ms of 48 kHz stereo PCM
    let mut n = 0;
    while n < bytes.len() {
        match reader.read(&mut bytes[n..]) {
            Ok(0) | Err(_) => break,
            Ok(count) => n += count,
        }
    }
    if n < 4 {
        return None;
    }
    let pcm = bytes[..n / 4 * 4]
        .chunks_exact(2)
        .map(|b| i16::from_le_bytes([b[0], b[1]]))
        .collect::<Vec<_>>();
    Some(SamplesBuffer::new(2, 48000, pcm))
}

fn sound(db: &Library, path: &Path, seek: &str) -> Option<(OutputStream, Arc<Sink>)> {
    let mut child = decoder(
        Command::new(db.program("ffmpeg")?)
            .args(["-v", "error", "-ss", seek, "-i"])
            .arg(path)
            .args([
                "-map", "0:a:0", "-vn", "-ar", "48000", "-ac", "2", "-f", "s16le", "pipe:1",
            ]),
    )
    .ok()?;
    let mut pipe = child.0.stdout.take()?;
    let first = chunk(&mut pipe)?;
    let (output, handle) = OutputStream::try_default().ok()?;
    let sink = Arc::new(Sink::try_new(&handle).ok()?);
    sink.pause();
    sink.append(first);
    let weak = Arc::downgrade(&sink);
    thread::spawn(move || {
        let _guard = child;
        while let Some(samples) = chunk(&mut pipe) {
            loop {
                let Some(s) = weak.upgrade() else { return };
                if s.len() < 6 {
                    s.append(samples);
                    break;
                }
                drop(s);
                thread::sleep(Duration::from_millis(15));
            }
        }
    });
    Some((output, sink))
}

pub fn play(
    db: Library,
    path: PathBuf,
    cues: Vec<Cue>,
    style: Style,
    start: u64,
    mute: bool,
) -> Stream {
    let (tx, rx) = async_channel::bounded(1);
    thread::spawn(move || {
        if let Err(e) = stream(&db, &path, &cues, &style, start, mute, &tx) {
            let _ = tx.force_send(Err(e));
        }
    });
    rx
}

fn stream(
    db: &Library,
    path: &Path,
    cues: &[Cue],
    style: &Style,
    start: u64,
    mute: bool,
    tx: &Sender<Result<Picture>>,
) -> Result<()> {
    let seek = format!("{:.3}", start as f64 / 1000.);
    let shifted = cues
        .iter()
        .filter(|c| c.end > start)
        .map(|c| Cue {
            start: c.start.saturating_sub(start),
            end: c.end - start,
            text: c.text.clone(),
        })
        .collect::<Vec<_>>();
    let (_dir, mut cmd, graph) = media::renderer(db, path, &shifted, style)?;
    let mut decoder = decoder(
        cmd.args(["-ss", &seek, "-i"])
            .arg(path)
            .arg("-filter_complex")
            .arg(format!("{graph},fps={FPS},scale={W}:{H}[v]"))
            .args([
                "-map", "[v]", "-an", "-pix_fmt", "bgra", "-f", "rawvideo", "pipe:1",
            ]),
    )?;
    let mut reader = decoder.0.stdout.take().context("Missing frame stream")?;
    let audio = if mute { None } else { sound(db, path, &seek) };
    let mut clock = None;
    let mut index = 0;
    while !tx.is_closed() {
        let mut pixels = vec![0; (W * H * 4) as usize];
        if let Err(e) = reader.read_exact(&mut pixels) {
            if e.kind() != ErrorKind::UnexpectedEof {
                return Err(e.into());
            }
            ensure!(
                decoder.0.wait()?.success() && index > 0,
                "Unable to decode this video"
            );
            break;
        }
        let origin = clock.get_or_insert_with(|| {
            if let Some((_, s)) = &audio {
                s.play();
            }
            Instant::now()
        });
        let elapsed = Duration::from_millis(index * 1000 / FPS);
        index += 1;
        if origin.elapsed() > elapsed + Duration::from_millis(85) {
            continue;
        }
        thread::sleep(elapsed.saturating_sub(origin.elapsed()));
        let rgba = RgbaImage::from_raw(W, H, pixels).unwrap();
        let data = Arc::new(RenderImage::new([Frame::new(rgba)]));
        if tx
            .force_send(Ok(Picture {
                ms: start + elapsed.as_millis() as u64,
                data,
                sound: audio.is_some(),
            }))
            .is_err()
        {
            break;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires local video with audio and FFmpeg"]
    fn timed_preview() -> Result<()> {
        let db = Library(std::path::absolute("target/test-library")?);
        let path = std::path::absolute(std::env::var("MOTARJEM_SAMPLE")?)?;
        let duration = media::duration(&db, &path)?;
        let start = duration - 1200;
        let cue = Cue {
            start,
            end: duration,
            text: "آزمایش پخش ویدیو".into(),
        };
        let rx = play(db, path, vec![cue], Style::default(), start, false);
        let mut frames = vec![];
        while let Ok(picture) = rx.recv_blocking() {
            let frame = picture?;
            assert!(frame.ms >= start && frame.ms <= duration + 150);
            frames.push((frame.ms, frame.sound));
        }
        println!(
            "Received {} frames, audio output {:?}",
            frames.len(),
            frames.first()
        );
        assert!(frames.len() > 10 && frames.last().unwrap().0 > start + 850);
        Ok(())
    }
}
