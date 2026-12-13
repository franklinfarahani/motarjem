use super::{Cue, persian_digits};
use crate::library::{Library, NO_CONSOLE, Settings};
use anyhow::{Context, Result, ensure};
use std::{
    io::{BufRead, BufReader, Write},
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::{Child, ChildStdout, Command, Stdio},
    sync::Mutex,
};

#[path = "../../native/protocol.rs"]
mod protocol;
use protocol::{Reply, Request};

static WORKER: Mutex<Option<Worker>> = Mutex::new(None);

struct Worker {
    root: PathBuf,
    child: Child,
    output: BufReader<ChildStdout>,
}

impl Drop for Worker {
    fn drop(&mut self) {
        drop(self.child.stdin.take());
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Worker {
    fn start(db: &Library) -> Result<Self> {
        let mut child = Command::new(db.path("caption").join("motarjem-worker.exe"))
            .creation_flags(NO_CONSOLE)
            .arg("serve")
            .current_dir(&db.0)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .context("Starting the caption engine")?;
        let output = BufReader::new(child.stdout.take().unwrap());
        Ok(Self {
            root: db.0.clone(),
            child,
            output,
        })
    }

    fn request(&mut self, request: &Request) -> Result<Reply> {
        let input = self.child.stdin.as_mut().unwrap();
        let mut line = serde_json::to_vec(request)?;
        line.push(b'\n');
        input.write_all(&line)?;
        input.flush()?;
        let mut response = String::new();
        ensure!(
            self.output.read_line(&mut response)? > 0,
            "Caption engine exited unexpectedly"
        );
        Ok(serde_json::from_str(&response)?)
    }
}

pub(crate) fn release_worker() {
    *WORKER.lock().unwrap_or_else(|p| p.into_inner()) = None;
}

fn run(db: &Library, request: &Request) -> Result<Reply> {
    let mut worker = WORKER.lock().unwrap_or_else(|p| p.into_inner());
    if let Some(current) = worker.as_mut()
        && current.root == db.0
        && current.child.try_wait()?.is_none()
    {
        // Idle workers may close their pipe between try_wait and the write.
        if let Ok(reply) = current.request(request) {
            return Ok(reply);
        }
    }
    *worker = None;
    let mut next = Worker::start(db)?;
    let reply = next.request(request)?;
    *worker = Some(next);
    Ok(reply)
}

pub fn generate(db: &Library, source: &Path, language: &str, prefs: &Settings) -> Result<Vec<Cue>> {
    ensure!(
        db.needed(prefs, language).is_empty(),
        "Missing language resources"
    );
    let request = Request {
        source: std::path::absolute(source)?,
        ffmpeg: db.program("ffmpeg").context("FFmpeg is missing")?,
        language: language.into(),
        speech: prefs.speech_for(language).into(),
        translation: prefs.translator_for(language).into(),
        specialist: (language == "auto" && prefs.specialist && db.ready(&prefs.persian))
            .then(|| prefs.persian.clone()),
    };
    let result = run(db, &request)?.map_err(anyhow::Error::msg)?;
    ensure!(
        !result.is_empty(),
        "No speech detected. Check the audio or choose a spoken language."
    );
    Ok(result
        .into_iter()
        .map(|c| Cue {
            start: c.start,
            end: c.end,
            text: persian_digits(&c.text).replace('ي', "ی").replace('ك', "ک"),
        })
        .collect())
}
