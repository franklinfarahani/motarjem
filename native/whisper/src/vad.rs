use anyhow::{Context, Result, ensure};
use ort::{
    session::{Session, builder::GraphOptimizationLevel},
    value::Tensor,
};
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SpeechChunk {
    pub start: usize,
    pub end: usize,
}

#[derive(Debug, Clone)]
pub struct VadOptions {
    pub threshold: f32,
    pub neg_threshold: Option<f32>,
    pub min_speech_duration_ms: usize,
    pub max_speech_duration_s: f32,
    pub min_silence_duration_ms: usize,
    pub speech_pad_ms: usize,
}

impl Default for VadOptions {
    fn default() -> Self {
        Self {
            threshold: 0.5,
            neg_threshold: None,
            min_speech_duration_ms: 0,
            max_speech_duration_s: 30.0,
            min_silence_duration_ms: 2000,
            speech_pad_ms: 400,
        }
    }
}

/// Silero VAD v6 adapter. Pass the runtime DLL explicitly so the host controls its deployment.
pub struct SileroVad {
    session: Session,
}

const WINDOW: usize = 512;
const CONTEXT: usize = 64;
const MAX_BATCH: usize = 512;
const STATE: usize = 128;

impl SileroVad {
    pub fn load(model_path: &Path, runtime_dll: &Path) -> Result<Self> {
        ort::init_from(runtime_dll)
            .context("loading ONNX Runtime dynamic library")?
            .commit();
        let session = Session::builder()
            .map_err(|e| anyhow::anyhow!("creating VAD session: {e}"))?
            .with_inter_threads(1)
            .map_err(|e| anyhow::anyhow!("setting VAD inter-op threads: {e}"))?
            .with_intra_threads(1)
            .map_err(|e| anyhow::anyhow!("setting VAD intra-op threads: {e}"))?
            .with_optimization_level(GraphOptimizationLevel::Level3)
            .map_err(|e| anyhow::anyhow!("setting VAD optimization: {e}"))?
            .commit_from_file(model_path)
            .with_context(|| format!("loading Silero VAD model {}", model_path.display()))?;
        Ok(Self { session })
    }

    pub fn load_from_executable_dir(model_path: &Path) -> Result<Self> {
        let dll = std::env::current_exe()?
            .parent()
            .context("worker executable has no parent directory")?
            .join("onnxruntime.dll");
        Self::load(model_path, &dll)
    }

    pub fn speech_chunks(
        &mut self,
        audio: &[f32],
        options: &VadOptions,
    ) -> Result<Vec<SpeechChunk>> {
        ensure!(!audio.is_empty(), "audio is empty");
        let mut stream = self.stream();
        let probs = stream.push(audio, true)?;
        Ok(segment_probabilities(&probs, audio.len(), options))
    }

    pub fn stream(&mut self) -> VadStream<'_> {
        VadStream {
            session: &mut self.session,
            state_h: vec![0.0; STATE],
            state_c: vec![0.0; STATE],
            context: [0.0; CONTEXT],
            pending: Vec::with_capacity(WINDOW),
            finished: false,
        }
    }
}

/// Stateful bounded-memory stream over Silero's 512-sample windows.
pub struct VadStream<'a> {
    session: &'a mut Session,
    state_h: Vec<f32>,
    state_c: Vec<f32>,
    context: [f32; CONTEXT],
    pending: Vec<f32>,
    finished: bool,
}

impl VadStream<'_> {
    /// Consume audio and return one probability per 512-sample window. Only the final
    /// partial window is zero-padded. Non-final partial input is retained for the next call.
    pub fn push(&mut self, audio: &[f32], last: bool) -> Result<Vec<f32>> {
        ensure!(!self.finished, "VAD stream is already finished");
        let mut probabilities = Vec::new();
        for block in audio.chunks(MAX_BATCH * WINDOW) {
            self.pending.extend_from_slice(block);
            self.process_available(&mut probabilities)?;
        }
        if last {
            if !self.pending.is_empty() {
                self.pending.resize(WINDOW, 0.0);
                self.process_batch(1, &mut probabilities)?;
            }
            self.finished = true;
        }
        Ok(probabilities)
    }

    fn process_available(&mut self, probabilities: &mut Vec<f32>) -> Result<()> {
        while self.pending.len() >= WINDOW {
            let count = (self.pending.len() / WINDOW).min(MAX_BATCH);
            self.process_batch(count, probabilities)?;
        }
        Ok(())
    }

    fn process_batch(&mut self, count: usize, probabilities: &mut Vec<f32>) -> Result<()> {
        let mut input = Vec::with_capacity(count * (WINDOW + CONTEXT));
        for i in 0..count {
            input.extend_from_slice(&self.context);
            let start = i * WINDOW;
            input.extend_from_slice(&self.pending[start..start + WINDOW]);
            self.context
                .copy_from_slice(&self.pending[start + WINDOW - CONTEXT..start + WINDOW]);
        }
        let x = Tensor::from_array(([count, WINDOW + CONTEXT], input))?;
        let h = Tensor::from_array(([1, 1, STATE], self.state_h.clone()))?;
        let c = Tensor::from_array(([1, 1, STATE], self.state_c.clone()))?;
        let outputs = self
            .session
            .run(ort::inputs!["input" => x, "h" => h, "c" => c])?;
        let (_, values) = outputs[0].try_extract_tensor::<f32>()?;
        probabilities.extend_from_slice(values);
        let (_, h) = outputs[1].try_extract_tensor::<f32>()?;
        self.state_h.copy_from_slice(h);
        let (_, c) = outputs[2].try_extract_tensor::<f32>()?;
        self.state_c.copy_from_slice(c);
        self.pending.drain(..count * WINDOW);
        Ok(())
    }
}

pub fn segment_probabilities(
    probs: &[f32],
    audio_len: usize,
    options: &VadOptions,
) -> Vec<SpeechChunk> {
    Segmenter::new(options).push(probs, audio_len, true)
}

/// Incremental wrapper for probability streams. A chunk is returned only after its
/// following boundary is known, or after enough trailing silence makes its padding stable.
pub struct Segmenter {
    options: VadOptions,
    active_start: Option<usize>,
    temp_end: usize,
    prev_end: usize,
    next_start: usize,
    frames_seen: usize,
    pending: Option<SpeechChunk>,
    total_samples: usize,
    finished: bool,
}

impl Segmenter {
    pub fn new(options: &VadOptions) -> Self {
        Self {
            options: options.clone(),
            active_start: None,
            temp_end: 0,
            prev_end: 0,
            next_start: 0,
            frames_seen: 0,
            pending: None,
            total_samples: 0,
            finished: false,
        }
    }

    pub fn push(&mut self, probs: &[f32], total_samples: usize, last: bool) -> Vec<SpeechChunk> {
        if self.finished {
            return Vec::new();
        }
        self.total_samples = total_samples;
        let mut result = Vec::new();
        for prob in probs.iter().copied() {
            self.process_probability(prob, &mut result);
        }
        self.release_after_silence(&mut result);
        if last {
            if let Some(start) = self.active_start.take()
                && total_samples.saturating_sub(start)
                    > 16_000 * self.options.min_speech_duration_ms / 1000
            {
                self.finish_raw(
                    SpeechChunk {
                        start,
                        end: total_samples,
                    },
                    total_samples,
                    &mut result,
                );
            }
            if let Some(pending) = self.pending.take() {
                result.push(self.pad_end(pending, total_samples));
            }
        }
        self.finished = last;
        result
    }

    /// Earliest audio sample that could still be included in an unreturned chunk.
    pub fn retain_from(&self) -> usize {
        let pad = 16_000 * self.options.speech_pad_ms / 1000;
        let future_start = self.total_samples.saturating_sub(pad);
        self.pending
            .map(|p| p.start)
            .into_iter()
            .chain(self.active_start.map(|start| start.saturating_sub(pad)))
            .min()
            .unwrap_or(future_start)
            .min(future_start)
    }

    fn process_probability(&mut self, prob: f32, result: &mut Vec<SpeechChunk>) {
        const SR: usize = 16_000;
        let at = self.frames_seen * WINDOW;
        self.frames_seen += 1;
        let neg = self
            .options
            .neg_threshold
            .unwrap_or((self.options.threshold - 0.15).max(0.01));
        let min_speech = SR * self.options.min_speech_duration_ms / 1000;
        let pad = SR * self.options.speech_pad_ms / 1000;
        let min_silence = SR * self.options.min_silence_duration_ms / 1000;
        let max_speech = ((SR as f32 * self.options.max_speech_duration_s) as usize)
            .saturating_sub(WINDOW + 2 * pad)
            .max(WINDOW);

        if prob >= self.options.threshold && self.temp_end > 0 {
            self.temp_end = 0;
            if self.next_start < self.prev_end {
                self.next_start = at;
            }
        }
        if prob >= self.options.threshold && self.active_start.is_none() {
            self.active_start = Some(at);
            return;
        }
        if let Some(start) = self.active_start
            && at.saturating_sub(start) > max_speech
        {
            if self.prev_end > 0 {
                self.finish_raw(
                    SpeechChunk {
                        start,
                        end: self.prev_end,
                    },
                    self.total_samples,
                    result,
                );
                if self.next_start < self.prev_end {
                    self.active_start = None;
                } else {
                    self.active_start = Some(self.next_start);
                }
                self.prev_end = 0;
                self.next_start = 0;
                self.temp_end = 0;
            } else {
                self.finish_raw(SpeechChunk { start, end: at }, self.total_samples, result);
                self.active_start = None;
                self.prev_end = 0;
                self.next_start = 0;
                self.temp_end = 0;
                return;
            }
        }
        if prob < neg
            && let Some(start) = self.active_start
        {
            if self.temp_end == 0 {
                self.temp_end = at;
            }
            if at.saturating_sub(self.temp_end) > SR * 98 / 1000 {
                self.prev_end = self.temp_end;
            }
            if at.saturating_sub(self.temp_end) < min_silence {
                return;
            }
            if self.temp_end.saturating_sub(start) > min_speech {
                self.finish_raw(
                    SpeechChunk {
                        start,
                        end: self.temp_end,
                    },
                    self.total_samples,
                    result,
                );
            }
            self.active_start = None;
            self.prev_end = 0;
            self.next_start = 0;
            self.temp_end = 0;
        }
    }

    fn finish_raw(
        &mut self,
        mut next: SpeechChunk,
        audio_len: usize,
        result: &mut Vec<SpeechChunk>,
    ) {
        let mut pad = 16_000 * self.options.speech_pad_ms / 1000;
        if let Some(mut previous) = self.pending.take() {
            pad = pad.min(next.start.saturating_sub(previous.end) / 2);
            previous.end = previous.end.saturating_add(pad).min(audio_len);
            result.push(previous);
        }
        next.start = next.start.saturating_sub(pad);
        self.pending = Some(next);
    }

    fn release_after_silence(&mut self, result: &mut Vec<SpeechChunk>) {
        let pad = 16_000 * self.options.speech_pad_ms / 1000;
        let next_start = self.active_start.unwrap_or(self.total_samples);
        if self
            .pending
            .is_some_and(|p| next_start.saturating_sub(p.end) >= 2 * pad)
        {
            let pending = self.pending.take().expect("checked above");
            result.push(self.pad_end(pending, self.total_samples));
        }
    }

    fn pad_end(&self, mut chunk: SpeechChunk, audio_len: usize) -> SpeechChunk {
        let pad = 16_000 * self.options.speech_pad_ms / 1000;
        chunk.end = chunk.end.saturating_add(pad).min(audio_len);
        chunk.start = chunk.start.min(audio_len);
        chunk
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groups_voice_probabilities_and_adds_edge_padding() {
        let options = VadOptions {
            min_silence_duration_ms: 200,
            speech_pad_ms: 100,
            ..VadOptions::default()
        };
        let mut probs = vec![0.0; 60];
        probs[4..20].fill(0.9);
        probs[36..50].fill(0.9);
        let chunks = segment_probabilities(&probs, 60 * 512, &options);
        assert_eq!(chunks.len(), 2);
        assert!(chunks[0].start < 4 * 512);
        assert!(chunks[0].end > 20 * 512);
        assert!(chunks[1].start < 36 * 512);
    }

    #[test]
    fn incremental_segmenter_matches_whole_probability_slice() {
        let options = VadOptions {
            min_silence_duration_ms: 200,
            speech_pad_ms: 100,
            ..VadOptions::default()
        };
        let mut probs = vec![0.0; 180];
        probs[4..20].fill(0.9);
        probs[36..50].fill(0.9);
        probs[100..165].fill(0.9);
        let expected = segment_probabilities(&probs, 180 * WINDOW, &options);
        let mut segmenter = Segmenter::new(&options);
        let mut actual = Vec::new();
        for (index, part) in probs.chunks(17).enumerate() {
            let samples_seen = ((index + 1) * 17).min(probs.len()) * WINDOW;
            actual.extend(segmenter.push(part, samples_seen, false));
        }
        actual.extend(segmenter.push(&[], probs.len() * WINDOW, true));
        assert_eq!(actual, expected);
    }

    #[test]
    fn segmenter_keeps_a_nearby_active_chunk_until_its_gap_is_known() {
        let options = VadOptions {
            min_silence_duration_ms: 450,
            speech_pad_ms: 400,
            ..VadOptions::default()
        };
        let mut segmenter = Segmenter::new(&options);
        let mut probs = vec![0.9; 20];
        probs.extend(vec![0.0; 20]); // 640 ms gap, less than 2 * pad
        probs.extend(vec![0.9; 30]);
        let mut output = segmenter.push(&probs, probs.len() * WINDOW, false);
        assert!(output.is_empty());
        output.extend(segmenter.push(&[], probs.len() * WINDOW, true));
        assert_eq!(output.len(), 2);
        assert_eq!(output[0].end, output[1].start);
    }

    #[test]
    fn segmenter_split_candidate_uses_98_milliseconds() {
        let mut segmenter = Segmenter::new(&VadOptions::default());
        segmenter.process_probability(0.9, &mut Vec::new());
        for _ in 0..6 {
            segmenter.process_probability(0.0, &mut Vec::new());
        }
        assert_ne!(segmenter.prev_end, 0);
    }

    #[test]
    fn retain_from_moves_forward_and_eof_drains_exact_multiple() {
        let mut segmenter = Segmenter::new(&VadOptions::default());
        let before = segmenter.retain_from();
        let probs = vec![0.9; 128];
        let _ = segmenter.push(&probs, 128 * WINDOW, false);
        let during = segmenter.retain_from();
        let _ = segmenter.push(&[], 128 * WINDOW, true);
        let after = segmenter.retain_from();
        assert!(during >= before);
        assert!(after >= during);
    }

    #[test]
    #[ignore = "requires local Silero model and ONNX Runtime DLL"]
    fn streaming_probabilities_match_one_shot_model_inference() -> Result<()> {
        let runtime = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/native/runtime");
        let mut vad = SileroVad::load(
            &runtime.join("silero_vad_v6.onnx"),
            &runtime.join("onnxruntime.dll"),
        )?;
        let audio: Vec<f32> = (0..WINDOW * 1037 + 77)
            .map(|i| ((i as f32 * 0.013).sin()) * 0.1)
            .collect();
        let mut one_shot = vad.stream();
        let expected = one_shot.push(&audio, true)?;
        drop(one_shot);
        let mut streamed = vad.stream();
        let mut actual = Vec::new();
        for part in audio.chunks(WINDOW * 127 + 35) {
            actual.extend(streamed.push(part, false)?);
        }
        actual.extend(streamed.push(&[], true)?);
        assert_eq!(actual.len(), expected.len());
        for (actual, expected) in actual.iter().zip(expected) {
            assert!((actual - expected).abs() < 1e-5);
        }
        Ok(())
    }
}
