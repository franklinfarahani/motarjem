use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Serialize, Deserialize)]
pub struct Request {
    pub ffmpeg: PathBuf,
    pub source: PathBuf,
    pub language: String,
    pub speech: String,
    pub translation: String,
    pub specialist: Option<String>,
}

#[derive(Serialize, Deserialize, Debug, PartialEq, Clone)]
pub struct Caption {
    pub start: u64,
    pub end: u64,
    pub text: String,
}

pub type Reply = Result<Vec<Caption>, String>;
