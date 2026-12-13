use crate::{
    FeatureExtractor, ModelConfig, SileroVad, VadOptions, WhisperTokenizer,
    tokenizer::is_unspaced_language, vad::SpeechChunk, windows::SpeechWindows,
};
use anyhow::{Context, Result};
use std::path::PathBuf;

pub struct Decoding {
    pub tokens: Vec<usize>,
    pub silence: f32,
    pub avg_logprob: f32,
}

impl Decoding {
    fn should_skip(&self, threshold: f32) -> bool {
        // Confident text overrides the initial no-speech prediction.
        self.silence > threshold && self.avg_logprob <= -1.0
    }
}

/// Boundary to CTranslate2. `mel` is row-major `[n_mels, frames]`; inputs are padded to 3000 frames.
pub trait Ct2Model {
    fn generate(
        &mut self,
        mel: &[f32],
        n_mels: usize,
        prompt: &[usize],
        beam_size: usize,
        without_timestamps: bool,
    ) -> Result<Decoding>;
    fn detect_language(&mut self, mel: &[f32], n_mels: usize) -> Result<(String, f32)>;
    /// Returns dynamic-time-warping token/frame index pairs. `num_frames` is the feature frame count.
    fn align(
        &mut self,
        mel: &[f32],
        n_mels: usize,
        start_sequence: &[usize],
        text_tokens: &[usize],
        num_frames: usize,
    ) -> Result<Vec<(usize, usize)>>;
}

#[derive(Debug, Clone)]
pub struct TranscriptionOptions {
    pub model_dir: PathBuf,
    pub language: Option<String>,
    pub taraneh: bool,
    pub beam_size: usize,
    pub vad_filter: bool,
    pub vad: VadOptions,
    pub no_speech_threshold: f32,
}

impl TranscriptionOptions {
    pub fn new(model_dir: impl Into<PathBuf>) -> Self {
        Self {
            model_dir: model_dir.into(),
            language: None,
            taraneh: false,
            beam_size: 5,
            vad_filter: true,
            vad: VadOptions::default(),
            no_speech_threshold: 0.6,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Word {
    pub start: f64,
    pub end: f64,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Transcription {
    pub language: String,
    pub words: Vec<Word>,
}

/// Transcribe 16 kHz mono s16le PCM, restoring source times after silence removal.
pub fn transcribe<M: Ct2Model, F: FnOnce(&str) -> Option<bool>>(
    model: &mut M,
    pcm: impl std::io::Read,
    options: &TranscriptionOptions,
    vad: Option<&mut SileroVad>,
    task: F,
) -> Result<Transcription> {
    let config = ModelConfig::load(&options.model_dir).context("loading Whisper model config")?;
    let extractor = FeatureExtractor::new(config.n_mels);
    let mut stream = SpeechWindows::new(pcm, vad.filter(|_| options.vad_filter), &options.vad);
    let Some(mut window) = stream.next_window()? else {
        return Ok(Transcription {
            language: options.language.clone().unwrap_or_default(),
            words: vec![],
        });
    };
    let mut first_mel = None;
    let language = if let Some(lang) = &options.language {
        lang.clone()
    } else {
        // Detect across the first packed window and reuse it for generation.
        let tail = stream.detection_tail(&window);
        let mel = if tail.is_empty() {
            extractor.extract_padded(&window.samples)?
        } else {
            extractor.extract_padded(&[window.samples.as_slice(), tail].concat())?
        };
        let detected = model.detect_language(&mel, config.n_mels)?.0;
        if tail.is_empty() {
            first_mel = Some(mel);
        }
        detected
            .trim_start_matches("<|")
            .trim_end_matches("|>")
            .to_owned()
    };
    let task = match task(&language) {
        Some(true) => "translate",
        Some(false) => "transcribe",
        None => {
            return Ok(Transcription {
                language,
                words: vec![],
            });
        }
    };
    let tokenizer = WhisperTokenizer::load(&options.model_dir, &language, task)?;
    let start: Vec<_> = tokenizer.sot_sequence.iter().map(|&v| v as usize).collect();
    let mut prompt = start.clone();
    if options.taraneh {
        prompt.push(tokenizer.no_timestamps as usize);
    }
    let mut words = Vec::new();
    loop {
        let mut windows = vec![SpeechChunk {
            start: 0,
            end: window.samples.len(),
        }];
        while let Some(SpeechChunk { start: lo, end }) = windows.pop() {
            let samples = &window.samples[lo..end];
            let mel = match first_mel.take() {
                Some(features) => features,
                None => extractor.extract_padded(samples)?,
            };
            let decoding = model.generate(
                &mel,
                config.n_mels,
                &prompt,
                options.beam_size,
                options.taraneh,
            )?;
            if decoding.should_skip(options.no_speech_threshold) {
                continue;
            }
            // Align all text tokens in the encoder window together. Aligning each
            // timestamp segment against the whole clip repeats work and shifts words.
            let mut tokens = decoding.tokens;
            let mut covered_samples = samples.len();
            if !options.taraneh {
                let begin = tokenizer.timestamp_begin as usize;
                tokens.retain(|&v| v < tokenizer.eot as usize || v >= begin);
                if let Some(split) = unfinished_timestamp_segment(&tokens, begin, samples.len()) {
                    tokens.truncate(split.completed_token_count);
                    covered_samples = split.retry_offset;
                    // Push the tail first so any shorter retries below run before it.
                    windows.push(SpeechChunk {
                        start: lo + covered_samples,
                        end,
                    });
                }
            }
            tokens.retain(|&v| v < tokenizer.eot as usize);
            if tokens.is_empty() {
                continue;
            }
            let frames = (covered_samples / 160 + 1).min(3000);
            let path = model.align(&mel, config.n_mels, &start, &tokens, frames)?;
            let ids: Vec<_> = tokens.iter().map(|&v| v as u32).collect();
            let (texts, groups) = tokenizer.split_to_word_tokens(&ids);
            let covered_end = lo + covered_samples;
            let timed = align_words(texts, groups, &path, lo, covered_end);
            // Repetitive speech can collapse to a single long token. Re-decode
            // shorter windows at a nearby quiet point, keeping original sample offsets.
            if let Some(mid) = retry_boundary(&samples[..covered_samples], lo, &timed) {
                windows.push(SpeechChunk {
                    start: lo + mid,
                    end: covered_end,
                });
                windows.push(SpeechChunk {
                    start: lo,
                    end: lo + mid,
                });
                continue;
            }
            let mut timed = timed;
            if !words.is_empty()
                && let Some(first) = timed.first_mut()
                && !first.text.starts_with(char::is_whitespace)
                && !is_unspaced_language(&language)
            {
                first.text.insert(0, ' ');
            }
            for word in &mut timed {
                window.restore(word);
            }
            words.extend(timed);
        }
        let Some(next) = stream.next_window()? else {
            break;
        };
        window = next;
    }
    Ok(Transcription { language, words })
}

struct UnfinishedTimestampSegment {
    completed_token_count: usize,
    retry_offset: usize,
}

/// Return the timestamp-delimited text covered by the final completed segment
/// and the sample offset where decoding should resume.
fn unfinished_timestamp_segment(
    tokens: &[usize],
    timestamp_begin: usize,
    sample_len: usize,
) -> Option<UnfinishedTimestampSegment> {
    // A final timestamp closes the last segment; this is valid terminal output.
    if tokens.len() >= 2
        && tokens[tokens.len() - 2] < timestamp_begin
        && tokens[tokens.len() - 1] >= timestamp_begin
    {
        return None;
    }

    let consecutive = (1..tokens.len())
        .rfind(|&i| tokens[i] >= timestamp_begin && tokens[i - 1] >= timestamp_begin)?;
    let end_timestamp = tokens[consecutive - 1];

    // Reject malformed timestamp sequences and boundaries outside this audio
    // window. Repeated timestamps can otherwise cause zero-progress retries.
    let mut previous = None;
    for &token in tokens.iter().filter(|&&token| token >= timestamp_begin) {
        let position = token - timestamp_begin;
        if position > sample_len / 320 || previous.is_some_and(|prev| position < prev) {
            return None;
        }
        previous = Some(position);
    }

    let retry_offset = (end_timestamp - timestamp_begin) * 320;
    const TIMESTAMP_TICK_SAMPLES: usize = 320;
    if retry_offset < TIMESTAMP_TICK_SAMPLES
        || retry_offset >= sample_len
        || sample_len - retry_offset < TIMESTAMP_TICK_SAMPLES
    {
        return None;
    }

    Some(UnfinishedTimestampSegment {
        completed_token_count: consecutive,
        retry_offset,
    })
}

fn retry_boundary(samples: &[f32], offset: usize, words: &[Word]) -> Option<usize> {
    if samples.len() < 8 * 16000 {
        return None;
    }
    let tail = (offset + samples.len()) as f64 / 16000. - words.last()?.end;
    if tail <= 4. && !words.iter().any(|w| w.end - w.start > 4.) {
        return None;
    }
    let third = samples.len() / 3;
    let quiet = samples[third..2 * third]
        .chunks_exact(320)
        .enumerate()
        .min_by(|(_, a), (_, b)| {
            let energy = |s: &[f32]| s.iter().map(|x| x * x).sum::<f32>();
            energy(a).total_cmp(&energy(b))
        })?
        .0;
    Some(third + quiet * 320 + 160)
}

fn align_words(
    texts: Vec<String>,
    groups: Vec<Vec<u32>>,
    path: &[(usize, usize)],
    lo: usize,
    hi: usize,
) -> Vec<Word> {
    let mut boundaries = Vec::new();
    for &(token, frame) in path {
        if token == boundaries.len() {
            boundaries.push((lo + frame * 320).min(hi));
        }
    }
    let time = |i: usize| boundaries.get(i).copied().unwrap_or(hi) as f64 / 16000.;
    let mut cursor = 0;
    let mut words = Vec::<Word>::new();
    for (text, ids) in texts.into_iter().zip(groups) {
        let start = time(cursor);
        cursor += ids.len();
        let end = time(cursor);
        if text.is_empty() {
            continue;
        }
        // DTW can assign no frames to a trailing token at a splice. Keep its
        // text with the preceding word instead of flashing a 10 ms caption.
        if (start == end || text.chars().all(|ch| ".,!?;:،؛؟。！？".contains(ch)))
            && let Some(last) = words.last_mut()
        {
            last.text.push_str(&text);
            continue;
        }
        words.push(Word { start, end, text });
    }
    words
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;
    #[test]
    fn zero_frame_suffix_stays_with_the_preceding_word() {
        let words = align_words(
            vec!["the".into(), " weather".into(), " Hello".into()],
            vec![vec![1], vec![2], vec![3]],
            &[(0, 0), (1, 50), (2, 50), (3, 80)],
            0,
            32000,
        );
        assert_eq!(words.len(), 2);
        assert_eq!(words[0].text, "the weather");
        assert_eq!(words[0].end, 1.);
    }

    #[test]
    fn confident_text_overrides_silence() {
        let mut output = Decoding {
            tokens: vec![1],
            silence: 0.9,
            avg_logprob: -0.2,
        };
        assert!(!output.should_skip(0.6));
        output.avg_logprob = -1.;
        assert!(output.should_skip(0.6));
        output.silence = 0.6;
        assert!(!output.should_skip(0.6));
    }
    #[test]
    fn collapsed_word_is_redecoded_on_bounded_windows() {
        let word = Word {
            start: 9.,
            end: 28.,
            text: " کمان".into(),
        };
        let cut = retry_boundary(&vec![0.; 30 * 16000], 0, std::slice::from_ref(&word)).unwrap();
        assert!((10 * 16000..20 * 16000).contains(&cut));
        assert!(retry_boundary(&vec![0.; 7 * 16000], 0, &[word]).is_none());
    }

    #[test]
    fn unfinished_timestamp_segment_keeps_covered_text_and_retries_from_its_end() {
        let timestamp_begin = 50_000;
        let split = unfinished_timestamp_segment(
            &[
                timestamp_begin,
                10,
                timestamp_begin + 50,
                timestamp_begin + 50,
                11,
            ],
            timestamp_begin,
            3 * 16_000,
        )
        .unwrap();
        assert_eq!(split.completed_token_count, 3);
        assert_eq!(split.retry_offset, 16_000);
    }

    #[test]
    fn timestamp_split_validates_terminal_and_subsecond_boundaries() {
        let begin = 50_000;
        assert!(
            unfinished_timestamp_segment(&[begin, 10, begin + 50], begin, 3 * 16_000,).is_none()
        );
        let short =
            unfinished_timestamp_segment(&[begin, 10, begin + 1, begin + 1, 11], begin, 3 * 16_000)
                .unwrap();
        assert_eq!(short.retry_offset, 320);
        assert!(
            unfinished_timestamp_segment(&[begin, 10, begin, begin, 11], begin, 3 * 16_000,)
                .is_none()
        );
        assert!(
            unfinished_timestamp_segment(
                &[begin, 10, begin + 50, begin + 40, 11],
                begin,
                3 * 16_000,
            )
            .is_none()
        );
    }

    struct FakeCt2 {
        tokens: Vec<usize>,
        responses: Vec<Vec<usize>>,
        detected: (&'static str, f32),
        detects: usize,
        timestamps: Vec<bool>,
        align_calls: usize,
    }
    impl Ct2Model for FakeCt2 {
        fn generate(
            &mut self,
            _: &[f32],
            _: usize,
            _: &[usize],
            _: usize,
            without_timestamps: bool,
        ) -> Result<Decoding> {
            self.timestamps.push(without_timestamps);
            let tokens = if self.responses.is_empty() {
                self.tokens.clone()
            } else {
                self.responses.remove(0)
            };
            Ok(Decoding {
                tokens,
                silence: 0.9,
                avg_logprob: -0.3,
            })
        }
        fn detect_language(&mut self, _: &[f32], _: usize) -> Result<(String, f32)> {
            self.detects += 1;
            Ok((self.detected.0.into(), self.detected.1))
        }
        fn align(
            &mut self,
            _: &[f32],
            _: usize,
            _: &[usize],
            text_tokens: &[usize],
            _: usize,
        ) -> Result<Vec<(usize, usize)>> {
            self.align_calls += 1;
            Ok(text_tokens
                .iter()
                .enumerate()
                .map(|(i, _)| (i, i))
                .collect())
        }
    }

    #[test]
    #[ignore = "requires local base model tokenizer fixture"]
    fn detects_language_generates_words_and_skips_when_routed() {
        let model_dir =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/test-library/base");
        if !model_dir.exists() {
            return;
        }
        let tokenizer = WhisperTokenizer::load(&model_dir, "en", "transcribe").unwrap();
        let words = tokenizer.encode("hello world");
        let mut tokens = vec![tokenizer.timestamp_begin as usize];
        tokens.extend(words.iter().map(|v| *v as usize));
        tokens.push((tokenizer.timestamp_begin + 50) as usize);
        let mut fake = FakeCt2 {
            tokens,
            responses: vec![],
            detected: ("<|en|>", 0.98),
            detects: 0,
            timestamps: vec![],
            align_calls: 0,
        };
        let mut opts = TranscriptionOptions::new(&model_dir);
        opts.vad_filter = false;
        let result = transcribe(&mut fake, vec![0; 32_000].as_slice(), &opts, None, |lang| {
            assert_eq!(lang, "en");
            Some(false)
        })
        .unwrap();
        assert_eq!(result.language, "en");
        assert_eq!(fake.detects, 1);
        assert_eq!(fake.timestamps, vec![false]);
        assert_eq!(fake.align_calls, 1);
        assert!(!result.words.is_empty());

        let routed =
            transcribe(&mut fake, vec![0; 32_000].as_slice(), &opts, None, |_| None).unwrap();
        assert!(routed.words.is_empty());
        assert_eq!(fake.timestamps.len(), 1);
    }

    #[test]
    #[ignore = "requires local base model tokenizer fixture"]
    fn truncated_timestamp_decode_redecodes_short_tail_once() {
        let model_dir =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/test-library/base");
        let tokenizer = WhisperTokenizer::load(&model_dir, "en", "transcribe").unwrap();
        let timestamp_begin = tokenizer.timestamp_begin as usize;
        let mut truncated = vec![timestamp_begin];
        truncated.extend(tokenizer.encode("hello").into_iter().map(|v| v as usize));
        truncated.extend([timestamp_begin + 50, timestamp_begin + 50]);
        truncated.extend(tokenizer.encode(" world").into_iter().map(|v| v as usize));

        let mut completed = vec![timestamp_begin];
        completed.extend(tokenizer.encode(" world").into_iter().map(|v| v as usize));
        completed.push(timestamp_begin + 75);
        let mut fake = FakeCt2 {
            tokens: completed.clone(),
            responses: vec![truncated, completed],
            detected: ("en", 0.99),
            detects: 0,
            timestamps: vec![],
            align_calls: 0,
        };
        let mut options = TranscriptionOptions::new(&model_dir);
        options.language = Some("en".into());
        options.vad_filter = false;
        let result = transcribe(
            &mut fake,
            vec![0; 6 * 16_000].as_slice(),
            &options,
            None,
            |_| Some(false),
        )
        .unwrap();

        let text = result
            .words
            .iter()
            .map(|word| word.text.as_str())
            .collect::<String>();
        assert!(text.contains("hello"), "{text:?}");
        assert!(text.contains("world"), "{text:?}");
        assert_eq!(text.matches("hello").count(), 1, "{text:?}");
        assert_eq!(text.matches("world").count(), 1, "{text:?}");
        assert!(result.words[0].end <= 1.0, "{:?}", result.words);
        assert!(result.words[1].start >= 1.0, "{:?}", result.words);
        assert_eq!(fake.timestamps.len(), 2);
        assert_eq!(fake.align_calls, 2);
    }

    #[test]
    #[ignore = "requires local Taraneh model tokenizer fixture"]
    fn taraneh_uses_timestamp_free_generation_then_alignment() {
        let model_dir =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/test-library/taraneh");
        if !model_dir.exists() {
            return;
        }
        let tokenizer = WhisperTokenizer::load(&model_dir, "fa", "transcribe").unwrap();
        let mut fake = FakeCt2 {
            tokens: tokenizer
                .encode("hello world")
                .into_iter()
                .map(|v| v as usize)
                .collect(),
            responses: vec![],
            detected: ("fa", 0.99),
            detects: 0,
            timestamps: vec![],
            align_calls: 0,
        };
        let mut opts = TranscriptionOptions::new(&model_dir);
        opts.language = Some("fa".into());
        opts.taraneh = true;
        opts.vad_filter = false;
        let result = transcribe(&mut fake, vec![0; 32_000].as_slice(), &opts, None, |_| {
            Some(false)
        })
        .unwrap();
        assert_eq!(fake.timestamps, vec![true]);
        assert_eq!(fake.detects, 0);
        assert_eq!(fake.align_calls, 1);
        assert!(!result.words.is_empty());
    }
}
