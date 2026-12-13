use anyhow::{Context, Result, ensure};
use rustfft::{FftPlanner, num_complex::Complex32};
use serde::Deserialize;
use std::{f32::consts::PI, fs, path::Path};

#[derive(Debug, Clone, Deserialize)]
pub struct ModelConfig {
    #[serde(default = "default_n_mels", alias = "feature_size")]
    pub n_mels: usize,
    #[serde(default)]
    pub alignment_heads: Vec<[usize; 2]>,
    #[serde(default)]
    pub lang_ids: Vec<u32>,
    #[serde(default)]
    pub suppress_ids: Vec<u32>,
    #[serde(default)]
    pub suppress_ids_begin: Vec<u32>,
}

fn default_n_mels() -> usize {
    80
}

impl ModelConfig {
    pub fn load(model_dir: &Path) -> Result<Self> {
        let preprocessor = model_dir.join("preprocessor_config.json");
        let path = if preprocessor.exists() {
            preprocessor
        } else {
            model_dir.join("config.json")
        };
        let data = fs::read(&path).with_context(|| format!("reading {}", path.display()))?;
        let json: serde_json::Value = serde_json::from_slice(&data)?;
        let n_mels = json
            .get("feature_size")
            .or_else(|| json.get("n_mels"))
            .and_then(|v| v.as_u64())
            .unwrap_or(80) as usize;
        let config: Self = serde_json::from_slice(&data).unwrap_or_else(|_| Self {
            n_mels,
            alignment_heads: vec![],
            lang_ids: vec![],
            suppress_ids: vec![],
            suppress_ids_begin: vec![],
        });
        Ok(Self { n_mels, ..config })
    }
}

/// Computes faster-whisper's normalized log-Mel representation in `[mel, frame]` order.
pub struct FeatureExtractor {
    n_mels: usize,
    sample_rate: usize,
    fft_size: usize,
    hop: usize,
    filters: Vec<f32>,
}

impl FeatureExtractor {
    pub fn new(n_mels: usize) -> Self {
        let mut filters = vec![0.0; n_mels * 201];
        let hz: Vec<f64> = (0..n_mels + 2)
            .map(|i| {
                let mel = 45.245640471924965 * i as f64 / (n_mels + 1) as f64;
                if mel >= 15.0 {
                    1000.0 * ((mel - 15.0) * (6.4_f64.ln() / 27.0)).exp()
                } else {
                    mel * (200.0 / 3.0)
                }
            })
            .collect();
        for m in 0..n_mels {
            let scale = 2.0 / (hz[m + 2] - hz[m]);
            for k in 0..201 {
                let f = k as f64 * 40.0;
                let lo = (f - hz[m]) / (hz[m + 1] - hz[m]);
                let hi = (hz[m + 2] - f) / (hz[m + 2] - hz[m + 1]);
                filters[m * 201 + k] = (lo.min(hi).max(0.0) * scale) as f32;
            }
        }
        Self {
            n_mels,
            sample_rate: 16_000,
            fft_size: 400,
            hop: 160,
            filters,
        }
    }

    pub fn n_mels(&self) -> usize {
        self.n_mels
    }

    /// Input is 16 kHz mono float audio. The final 160-sample pad and final STFT frame
    /// removal match faster-whisper's FeatureExtractor.__call__ behavior.
    pub fn extract(&self, audio: &[f32]) -> Result<Vec<f32>> {
        ensure!(!audio.is_empty(), "audio is empty");
        let mut padded = audio.to_vec();
        padded.resize(padded.len() + self.hop, 0.0);
        let mut centered = Vec::with_capacity(padded.len() + self.fft_size);
        for i in (1..=self.fft_size / 2).rev() {
            centered.push(reflect(&padded, i));
        }
        centered.extend_from_slice(&padded);
        for i in 0..self.fft_size / 2 {
            centered.push(reflect(&padded, padded.len().saturating_sub(2 + i)));
        }
        let n_frames = 1 + (centered.len() - self.fft_size) / self.hop;
        let kept_frames = n_frames.saturating_sub(1);
        let mut output = vec![0.0f32; self.n_mels * kept_frames];
        let mut planner = FftPlanner::<f32>::new();
        let fft = planner.plan_fft_forward(self.fft_size);
        let mut buffer = vec![Complex32::default(); self.fft_size];
        let hann: Vec<f32> = (0..self.fft_size)
            .map(|n| 0.5 - 0.5 * (2.0 * PI * n as f32 / self.fft_size as f32).cos())
            .collect();
        let mut power = vec![0.0; 201];
        let mut mel = vec![0.0; self.n_mels];
        let mut max_log = f32::NEG_INFINITY;
        let mut logs = vec![0.0; self.n_mels * kept_frames];
        for frame in 0..kept_frames {
            let offset = frame * self.hop;
            for i in 0..self.fft_size {
                buffer[i] = Complex32::new(centered[offset + i] * hann[i], 0.0);
            }
            fft.process(&mut buffer);
            for k in 0..201 {
                power[k] = buffer[k].norm_sqr();
            }
            for m in 0..self.n_mels {
                let row = &self.filters[m * 201..(m + 1) * 201];
                mel[m] = row.iter().zip(&power).map(|(a, b)| a * b).sum();
                let value = mel[m].max(1e-10).log10();
                logs[m * kept_frames + frame] = value;
                max_log = max_log.max(value);
            }
        }
        for m in 0..self.n_mels {
            for t in 0..kept_frames {
                let v = logs[m * kept_frames + t].max(max_log - 8.0);
                output[m * kept_frames + t] = (v + 4.0) / 4.0;
            }
        }
        let _ = self.sample_rate;
        Ok(output)
    }

    /// Pads a chunk's feature matrix to Whisper's 30-second encoder window.
    pub fn extract_padded(&self, audio: &[f32]) -> Result<Vec<f32>> {
        let mut mel = self.extract(audio)?;
        let frames = mel.len() / self.n_mels;
        let target = 3000;
        if frames < target {
            let mut padded = vec![0.0; self.n_mels * target];
            for m in 0..self.n_mels {
                padded[m * target..m * target + frames]
                    .copy_from_slice(&mel[m * frames..(m + 1) * frames]);
            }
            mel = padded;
        } else if frames > target {
            let mut cropped = vec![0.0; self.n_mels * target];
            for row in 0..self.n_mels {
                cropped[row * target..(row + 1) * target]
                    .copy_from_slice(&mel[row * frames..row * frames + target]);
            }
            mel = cropped;
        }
        Ok(mel)
    }
}

fn reflect(x: &[f32], index: usize) -> f32 {
    if x.len() < 2 {
        return x.first().copied().unwrap_or(0.0);
    }
    x[index.min(x.len() - 1)]
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn extracts_short_clip_and_pads_to_encoder_window() {
        let extractor = FeatureExtractor::new(80);
        let audio = vec![0.0; 16_000];
        let features = extractor.extract(&audio).unwrap();
        assert_eq!(features.len(), 80 * 101);
        assert!(features.iter().all(|v| v.is_finite()));
        assert_eq!(extractor.extract_padded(&audio).unwrap().len(), 80 * 3000);
    }

    #[test]
    #[ignore = "requires local Persian model fixture"]
    fn reads_persian_model_mel_count() {
        let model_dir =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/test-library/persian");
        if model_dir.exists() {
            assert_eq!(ModelConfig::load(&model_dir).unwrap().n_mels, 128);
        }
    }
}
