use crate::{
    SileroVad, SpeechChunk, VadOptions, Word,
    vad::{Segmenter, VadStream},
};
use anyhow::{Result, ensure};
use std::{collections::VecDeque, io::Read};

const RATE: usize = 16_000;
const WINDOW: usize = 30 * RATE;
const BLOCK: usize = 128 * 512;

#[derive(Default)]
pub(crate) struct Window {
    pub samples: Vec<f32>,
    // Each pair maps a packed sample index to the original recording.
    offsets: Vec<(usize, usize)>,
}

impl Window {
    fn append(&mut self, samples: &[f32], start: usize) {
        if self
            .offsets
            .last()
            .is_none_or(|&(at, original)| original + self.samples.len() - at != start)
        {
            self.offsets.push((self.samples.len(), start));
        }
        self.samples.extend_from_slice(samples);
    }

    pub fn restore(&self, word: &mut Word) {
        // Anchor both ends to the same utterance. A word straddling a splice
        // must not display for the entire silent gap removed by the VAD.
        let midpoint = ((word.start + word.end) * 0.5 * RATE as f64).round() as usize;
        let i = self.offsets.partition_point(|&(at, _)| at <= midpoint) - 1;
        let (at, original) = self.offsets[i];
        let end = self.offsets.get(i + 1).map_or(self.samples.len(), |p| p.0);
        let restore = |time: f64| {
            let t = (time * RATE as f64).clamp(at as f64, end as f64);
            (original as f64 + (t - at as f64)) / RATE as f64
        };
        word.start = restore(word.start);
        word.end = restore(word.end);
    }
}

/// Read mono 16 kHz signed little-endian PCM with backpressure from the decoder.
/// Retain only audio the segmenter can still reference and one encoder window.
pub(crate) struct SpeechWindows<'a, R> {
    pcm: R,
    vad: Option<(VadStream<'a>, Segmenter)>,
    bytes: Vec<u8>,
    audio: Vec<f32>,
    base: usize,
    pending: VecDeque<SpeechChunk>,
    eof: bool,
}

impl<'a, R: Read> SpeechWindows<'a, R> {
    pub fn new(pcm: R, vad: Option<&'a mut SileroVad>, options: &VadOptions) -> Self {
        Self {
            pcm,
            vad: vad.map(|v| (v.stream(), Segmenter::new(options))),
            bytes: Vec::with_capacity(BLOCK * 2),
            audio: Vec::new(),
            base: 0,
            pending: VecDeque::new(),
            eof: false,
        }
    }

    fn read_block(&mut self) -> Result<()> {
        let total = self.base + self.audio.len();
        let keep = self.vad.as_ref().map_or(total, |(_, s)| s.retain_from());
        self.audio.drain(..keep - self.base);
        self.base = keep;
        self.bytes.clear();
        let n = self
            .pcm
            .by_ref()
            .take((BLOCK * 2) as u64)
            .read_to_end(&mut self.bytes)?;
        ensure!(n % 2 == 0, "Incomplete PCM sample");
        self.eof = n < BLOCK * 2;
        let from = self.audio.len();
        self.audio.extend(
            self.bytes
                .chunks_exact(2)
                .map(|b| i16::from_le_bytes([b[0], b[1]]) as f32 / 32768.),
        );
        let end = self.base + self.audio.len();
        ensure!(end > 0, "audio is empty");
        if let Some((vad, segmenter)) = &mut self.vad {
            let probs = vad.push(&self.audio[from..], self.eof)?;
            self.pending.extend(segmenter.push(&probs, end, self.eof));
        } else if end > total {
            self.pending.push_back(SpeechChunk { start: total, end });
        }
        Ok(())
    }

    pub fn next_window(&mut self) -> Result<Option<Window>> {
        let mut window = Window::default();
        while window.samples.len() < WINDOW {
            let Some(chunk) = self.pending.front_mut() else {
                if self.eof {
                    break;
                }
                self.read_block()?;
                continue;
            };
            let remaining = WINDOW - window.samples.len();
            // Prefer a natural pause to cutting through an utterance.
            if self.vad.is_some()
                && !window.samples.is_empty()
                && chunk.end - chunk.start > remaining
            {
                break;
            }
            let end = chunk.end.min(chunk.start + remaining);
            window.append(
                &self.audio[chunk.start - self.base..end - self.base],
                chunk.start,
            );
            chunk.start = end;
            if end == chunk.end {
                self.pending.pop_front();
            }
        }
        Ok((!window.samples.is_empty()).then_some(window))
    }

    /// A short introduction may be followed by an utterance too long to fit
    /// alongside it. Include that speech for detection without cutting it for ASR.
    pub fn detection_tail(&self, first: &Window) -> &[f32] {
        let Some(chunk) = self.pending.front() else {
            return &[];
        };
        let end = chunk.end.min(chunk.start + WINDOW - first.samples.len());
        &self.audio[chunk.start - self.base..end - self.base]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detection_uses_a_long_second_utterance_without_consuming_it() {
        let mut stream = SpeechWindows::new(std::io::empty(), None, &VadOptions::default());
        let mut first = Window::default();
        first.append(&vec![0.; RATE], 0);
        stream.base = RATE;
        stream.audio = vec![0.5; WINDOW];
        stream.pending.push_back(SpeechChunk {
            start: RATE,
            end: RATE + WINDOW,
        });
        assert_eq!(stream.detection_tail(&first).len(), WINDOW - RATE);
        assert_eq!(stream.next_window().unwrap().unwrap().samples.len(), WINDOW);
    }

    #[test]
    fn packed_windows_restore_gaps_and_splice_edges() -> Result<()> {
        let mut reader = SpeechWindows::new(std::io::empty(), None, &VadOptions::default());
        reader.audio = vec![0.; 35 * RATE];
        reader.eof = true;
        for i in 0..10 {
            reader.pending.push_back(SpeechChunk {
                start: (i * 3 + 1) * RATE,
                end: (i * 3 + 3) * RATE,
            });
        }
        let window = reader.next_window()?.unwrap();
        assert_eq!(window.samples.len(), 20 * RATE);
        assert!(reader.next_window()?.is_none());
        for (start, end, expected) in [
            (0., 2., (1., 3.)),
            (2., 2.5, (4., 4.5)),
            (1.75, 2.125, (2.75, 3.)),
            (19., 20., (29., 30.)),
        ] {
            let mut word = Word {
                start,
                end,
                text: String::new(),
            };
            window.restore(&mut word);
            assert_eq!((word.start, word.end), expected);
        }
        Ok(())
    }

    #[test]
    fn pcm_uses_bounded_reads_and_preserves_final_samples() -> Result<()> {
        let length = 2 * WINDOW + 133;
        let mut stream = SpeechWindows::new(
            std::io::repeat(0).take((length * 2) as u64),
            None,
            &VadOptions::default(),
        );
        for expected in [WINDOW, WINDOW, 133] {
            assert_eq!(stream.next_window()?.unwrap().samples.len(), expected);
            assert!(stream.audio.len() <= BLOCK);
        }
        assert!(stream.next_window()?.is_none());
        Ok(())
    }
}
