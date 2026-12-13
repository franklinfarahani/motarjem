//! One worker per open library. Its working directory is the library root so that
//! native model readers also work under a non-ASCII Windows account name.
mod captions;
#[path = "../protocol.rs"]
mod protocol;
mod translation;
mod vosk;

use anyhow::{Context, Result, ensure};
use motarjem_ct2 as ct;
use motarjem_whisper::{Ct2Model, Decoding, SileroVad, TranscriptionOptions, Word};
use protocol::{Caption, Reply, Request};
use std::{
    env,
    io::{self, BufRead, Read, Write},
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::{ChildStdout, Command, Stdio},
    sync::mpsc,
    thread,
    time::Duration,
};
use translation::{Translator, through_english};

struct Whisper(ct::UniquePtr<ct::Speech>);
impl Ct2Model for Whisper {
    fn generate(
        &mut self,
        mel: &[f32],
        bins: usize,
        prompt: &[usize],
        beam: usize,
        _without_timestamps: bool,
    ) -> Result<Decoding> {
        let out = self.0.pin_mut().generate(mel, bins, prompt, beam)?;
        Ok(Decoding {
            tokens: out.ids,
            silence: out.silence,
            avg_logprob: out.avg_logprob,
        })
    }
    fn detect_language(&mut self, mel: &[f32], bins: usize) -> Result<(String, f32)> {
        let lang = self.0.pin_mut().detect(mel, bins)?;
        Ok((lang.code, lang.probability))
    }
    fn align(
        &mut self,
        mel: &[f32],
        bins: usize,
        start: &[usize],
        tokens: &[usize],
        frames: usize,
    ) -> Result<Vec<(usize, usize)>> {
        let points = self.0.pin_mut().align(mel, bins, start, tokens, frames)?;
        Ok(points.into_iter().map(|p| (p.token, p.frame)).collect())
    }
}

enum Speech {
    Whisper(Whisper),
    Vosk(vosk::Vosk),
}

struct Worker {
    runtime: PathBuf,
    threads: usize,
    speech: Option<(String, Speech)>,
    translation: Option<(String, Translator)>,
    vad: Option<SileroVad>,
}

// Reserve headroom for the editor, decoded audio, and transient inference buffers.
fn can_keep_models() -> bool {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    let mut info = MEMORYSTATUSEX {
        dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    unsafe { GlobalMemoryStatusEx(&mut info) != 0 && info.ullAvailPhys > 5 * 1024 * 1024 * 1024 }
}

// A None result requests an early stop when auto-detection routes to a specialist.
fn decode<T>(
    req: &Request,
    consume: impl FnOnce(ChildStdout) -> Result<Option<T>>,
) -> Result<Option<T>> {
    let mut child = Command::new(&req.ffmpeg)
        .creation_flags(0x08000000)
        .args(["-nostdin", "-v", "error", "-i"])
        .arg(&req.source)
        .args([
            "-map", "0:a:0", "-ac", "1", "-ar", "16000", "-f", "s16le", "pipe:1",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .context("Starting FFmpeg")?;
    let mut stderr = child.stderr.take().unwrap();
    // Keep draining diagnostics even after the cap so neither pipe can block the other.
    let diagnostics = thread::spawn(move || {
        let mut errors = Vec::new();
        let _ = stderr.by_ref().take(65536).read_to_end(&mut errors);
        let _ = io::copy(&mut stderr, &mut io::sink());
        errors
    });
    let result = consume(child.stdout.take().unwrap());
    let interrupted = !matches!(result, Ok(Some(_)));
    if interrupted {
        let _ = child.kill();
    }
    let status = child.wait()?;
    let errors = diagnostics.join().unwrap_or_default();
    if !status.success() && (!interrupted || (result.is_err() && !errors.is_empty())) {
        anyhow::bail!("Cannot decode audio: {}", String::from_utf8_lossy(&errors));
    }
    result
}

impl Worker {
    fn transcribe(&mut self, req: &Request) -> Result<(String, Vec<Word>)> {
        let mut id = req.speech.as_str();
        let mut language = (req.language != "auto").then(|| req.language.clone());
        loop {
            if self.speech.as_ref().is_none_or(|(name, _)| name != id) {
                self.speech = None;
                let engine = if id == "vosk" {
                    Speech::Vosk(vosk::Vosk::load()?)
                } else {
                    Speech::Whisper(Whisper(ct::speech(id, self.threads)?))
                };
                self.speech = Some((id.to_owned(), engine));
            }
            let model = match &mut self.speech.as_mut().unwrap().1 {
                Speech::Vosk(v) => {
                    let words = decode(req, |pcm| v.words(pcm).map(Some))?.unwrap();
                    return Ok(("fa".into(), words));
                }
                Speech::Whisper(w) => w,
            };
            if self.vad.is_none() {
                self.vad = Some(SileroVad::load(
                    &self.runtime.join("silero_vad_v6.onnx"),
                    &self.runtime.join("onnxruntime.dll"),
                )?);
            }
            let mut opts = TranscriptionOptions::new(id);
            opts.language = language.clone();
            opts.taraneh = id == "taraneh";
            opts.vad.min_silence_duration_ms = 450;
            let specialist = req
                .specialist
                .as_deref()
                .filter(|s| language.is_none() && *s != id);
            let mut to_english = false;
            let result = decode(req, |pcm| {
                let transcript =
                    motarjem_whisper::transcribe(model, pcm, &opts, self.vad.as_mut(), |lang| {
                        if lang == "fa" && specialist.is_some() {
                            return None;
                        }
                        to_english = through_english(&req.translation, lang);
                        Some(to_english)
                    })?;
                Ok((transcript.language != "fa" || specialist.is_none()).then_some(transcript))
            })?;
            let Some(result) = result else {
                language = Some("fa".into());
                id = specialist.unwrap();
                continue;
            };
            let source = if to_english {
                "en".into()
            } else {
                result.language
            };
            return Ok((source, result.words));
        }
    }

    fn generate(&mut self, req: Request) -> Result<Vec<Caption>> {
        ensure!(
            req.source.is_absolute() && req.ffmpeg.is_absolute(),
            "Expected absolute media paths"
        );
        if !can_keep_models()
            || self
                .translation
                .as_ref()
                .is_some_and(|(id, _)| id != &req.translation)
            || req.language == "fa"
        {
            self.translation = None;
        }
        let (lang, words) = self.transcribe(&req)?;
        let mut cues = captions::phrases(words, lang != "fa");
        if lang != "fa" && !cues.is_empty() {
            if !can_keep_models() {
                self.speech = None;
            }
            if self.translation.is_none() {
                let model = Translator::load(&req.translation, &self.runtime, self.threads)?;
                self.translation = Some((req.translation, model));
            }
            let texts = cues
                .iter_mut()
                .map(|cue| std::mem::take(&mut cue.text))
                .collect::<Vec<_>>();
            let output = self
                .translation
                .as_mut()
                .unwrap()
                .1
                .translate(&texts, &lang)?;
            ensure!(output.len() == cues.len(), "Wrong translation count");
            for (cue, text) in cues.iter_mut().zip(output) {
                ensure!(!text.trim().is_empty(), "Empty translation");
                cue.text = text.trim().into();
            }
            cues = cues.into_iter().flat_map(captions::split).collect();
        }
        if !can_keep_models() {
            self.speech = None;
            self.translation = None;
        }
        Ok(cues)
    }
}

fn main() -> Result<()> {
    let runtime = env::current_exe()?
        .parent()
        .context("Missing runtime folder")?
        .to_owned();
    match env::args().nth(1).as_deref() {
        Some("convert") => {
            return motarjem_convert::convert(
                &env::args().nth(2).context("Missing model")?,
                Path::new(&env::args_os().nth(3).context("Missing folder")?),
            );
        }
        Some("check") => {
            SileroVad::load(
                &runtime.join("silero_vad_v6.onnx"),
                &runtime.join("onnxruntime.dll"),
            )?;
            return Ok(());
        }
        Some("serve") => {}
        _ => anyhow::bail!("Expected check, convert or serve"),
    }
    let mut worker = Worker {
        runtime,
        threads: thread::available_parallelism()
            .map_or(2, usize::from)
            .min(6),
        speech: None,
        translation: None,
        vad: None,
    };
    let (tx, rx) = mpsc::sync_channel(1);
    thread::spawn(move || {
        for line in io::stdin().lock().lines().map_while(Result::ok) {
            if tx.send(line).is_err() {
                break;
            }
        }
    });
    let mut out = io::stdout().lock();
    while let Ok(line) = rx.recv_timeout(Duration::from_secs(90)) {
        let reply: Reply = serde_json::from_str(&line)
            .map_err(anyhow::Error::from)
            .and_then(|req| worker.generate(req))
            .map_err(|e| format!("{e:#}"));
        serde_json::to_writer(&mut out, &reply)?;
        writeln!(out)?;
        out.flush()?;
    }
    Ok(())
}
