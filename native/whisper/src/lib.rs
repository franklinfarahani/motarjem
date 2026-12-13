//! Whisper feature preparation, token handling, long-audio segmentation, and word timing.
//!
//! Model execution is deliberately supplied by the host through [`Ct2Model`].

mod features;
mod pipeline;
mod tokenizer;
mod vad;
mod windows;

pub use features::{FeatureExtractor, ModelConfig};
pub use pipeline::{Ct2Model, Decoding, Transcription, TranscriptionOptions, Word, transcribe};
pub use tokenizer::WhisperTokenizer;
pub use vad::{SileroVad, SpeechChunk, VadOptions};
