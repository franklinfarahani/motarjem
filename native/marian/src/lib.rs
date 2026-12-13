use std::{collections::HashMap, path::Path, sync::OnceLock};

use anyhow::{anyhow, Context, Result};
use ndarray::{Array2, ArrayD, Axis, Ix3};
use ort::{
    session::{builder::SessionBuilder, Session},
    value::{DynValue, Tensor},
};
use sentencepiece_rs::SentencePieceProcessor;
use serde::Deserialize;

#[derive(Deserialize)]
struct Config {
    eos_token_id: usize,
    pad_token_id: usize,
    decoder_start_token_id: usize,
    max_position_embeddings: usize,
}

pub struct Marian {
    encoder: Session,
    decoder: Session,
    cached_decoder: Session,
    decoder_output_names: Vec<String>,
    cached_output_names: Vec<String>,
    source: SentencePieceProcessor,
    target: SentencePieceProcessor,
    vocab: HashMap<String, usize>,
    pieces: Vec<String>,
    unknown_id: usize,
    config: Config,
}

impl Marian {
    pub fn load(folder: &Path, ort_dll: &Path, threads: usize) -> Result<Self> {
        // ORT's dynamic library and environment are process-global. Reusing the same loaded
        // environment permits multiple Marian instances while honoring the first DLL path.
        static ENVIRONMENT: OnceLock<std::result::Result<(), String>> = OnceLock::new();
        ENVIRONMENT
            .get_or_init(|| {
                let builder = ort::init_from(ort_dll).map_err(|error| error.to_string())?;
                builder.commit();
                Ok(())
            })
            .as_ref()
            .map_err(|message| anyhow!("failed to initialize ONNX Runtime: {message}"))?;

        let config: Config = serde_json::from_slice(
            &std::fs::read(folder.join("config.json")).context("reading Marian config.json")?,
        )
        .context("parsing Marian config.json")?;
        let vocab: HashMap<String, usize> = serde_json::from_slice(
            &std::fs::read(folder.join("vocab.json")).context("reading Marian vocab.json")?,
        )
        .context("parsing Marian vocab.json")?;
        let unknown_id = *vocab
            .get("<unk>")
            .context("Marian vocabulary has no <unk>")?;
        let mut pieces = vec![String::new(); vocab.len()];
        for (piece, &id) in &vocab {
            if id >= pieces.len() {
                pieces.resize(id + 1, String::new());
            }
            pieces[id] = piece.clone();
        }

        let source = SentencePieceProcessor::open(folder.join("source.spm"))
            .context("loading Marian source SentencePiece model")?;
        let target = SentencePieceProcessor::open(folder.join("target.spm"))
            .context("loading Marian target SentencePiece model")?;

        let make_session = |filename: &str| -> Result<Session> {
            let builder = SessionBuilder::new().map_err(|error| anyhow!(error.to_string()))?;
            let mut builder = builder
                .with_intra_threads(threads.max(1))
                .map_err(|error| anyhow!(error.to_string()))?;
            builder
                .commit_from_file(folder.join(filename))
                .with_context(|| format!("loading {filename}"))
        };
        let encoder = make_session("encoder_model_quantized.onnx")?;
        let decoder = make_session("decoder_model_quantized.onnx")?;
        let cached_decoder = make_session("decoder_with_past_model_quantized.onnx")?;
        let decoder_output_names = decoder
            .outputs()
            .iter()
            .map(|output| output.name().to_owned())
            .collect();
        let cached_output_names = cached_decoder
            .outputs()
            .iter()
            .map(|output| output.name().to_owned())
            .collect();

        Ok(Self {
            encoder,
            decoder,
            cached_decoder,
            decoder_output_names,
            cached_output_names,
            source,
            target,
            vocab,
            pieces,
            unknown_id,
            config,
        })
    }

    pub fn translate(&mut self, texts: &[String]) -> Result<Vec<String>> {
        if !texts.iter().any(|text| !text.trim().is_empty()) {
            return Ok(vec![String::new(); texts.len()]);
        }
        let mut translations = Vec::with_capacity(texts.len());
        for text in texts {
            if text.trim().is_empty() {
                translations.push(String::new());
                continue;
            }
            let pieces = self.source.encode(text).context("encoding source text")?;
            let chunks = marian_chunks(
                &pieces,
                self.config.max_position_embeddings.saturating_sub(1),
            );
            let mut translated_chunks = Vec::with_capacity(chunks.len());
            for chunk in chunks {
                let mut input_ids: Vec<i64> = chunk
                    .iter()
                    .map(|piece| *self.vocab.get(piece).unwrap_or(&self.unknown_id) as i64)
                    .collect();
                input_ids.push(self.config.eos_token_id as i64);
                let length = input_ids.len();
                let ids = Array2::from_shape_vec((1, length), input_ids)?;
                let mask = Array2::from_elem((1, length), 1_i64);
                let inputs = HashMap::from([
                    ("input_ids".to_owned(), Tensor::from_array(ids)?.into_dyn()),
                    (
                        "attention_mask".to_owned(),
                        Tensor::from_array(mask.clone())?.into_dyn(),
                    ),
                ]);
                let hidden = {
                    let output = self.encoder.run(inputs)?;
                    output[0].try_extract_array::<f32>()?.to_owned()
                };
                let output_ids = self.decode(&hidden, &mask)?;
                let out_pieces = output_ids
                    .iter()
                    .map(|&id| {
                        self.pieces
                            .get(id)
                            .filter(|piece| !piece.is_empty())
                            .ok_or_else(|| anyhow!("decoder produced out-of-range token id {id}"))
                    })
                    .collect::<Result<Vec<_>>>()?;
                let mut decoded = self
                    .target
                    .decode(&out_pieces)
                    .context("decoding target text")?;
                decoded.retain(|character| !is_bidi_formatting(character));
                translated_chunks.push(decoded.trim().to_owned());
            }
            translations.push(translated_chunks.join(" "));
        }
        Ok(translations)
    }

    fn decode(&mut self, hidden: &ArrayD<f32>, mask: &Array2<i64>) -> Result<Vec<usize>> {
        let beam_size = 4;
        let eos = self.config.eos_token_id;
        let pad = self.config.pad_token_id;
        let start = self.config.decoder_start_token_id;
        let max_length = self.config.max_position_embeddings;

        let initial_inputs = HashMap::from([
            (
                "input_ids".to_owned(),
                Tensor::from_array((vec![1_usize, 1], vec![start as i64]))?.into_dyn(),
            ),
            (
                "encoder_attention_mask".to_owned(),
                Tensor::from_array(mask.clone())?.into_dyn(),
            ),
            (
                "encoder_hidden_states".to_owned(),
                Tensor::from_array(hidden.clone())?.into_dyn(),
            ),
        ]);
        let (mut logits, mut cache) = {
            let names = self.decoder_output_names.clone();
            let outputs = self.decoder.run(initial_inputs)?;
            let logits = outputs[0].try_extract_array::<f32>()?.to_owned();
            let mut cache = HashMap::new();
            for (index, name) in names.iter().enumerate().skip(1) {
                cache.insert(
                    name.clone(),
                    outputs[index].try_extract_array::<f32>()?.to_owned(),
                );
            }
            (logits, cache)
        };

        let mut beams: Vec<Vec<usize>> = vec![Vec::new()];
        let mut scores = vec![0.0_f32];
        let mut finished: Vec<(f32, Vec<usize>)> = Vec::new();

        for length in 1..max_length {
            let logits_3d = logits.view().into_dimensionality::<Ix3>()?;
            let vocab_size = logits_3d.shape()[2];
            let mut candidates = Vec::with_capacity(beams.len() * vocab_size);
            for (beam_index, beam_logits) in logits_3d.axis_iter(Axis(0)).enumerate() {
                let row = beam_logits.index_axis(Axis(0), beam_logits.shape()[0] - 1);
                let maximum = row.iter().copied().fold(f32::NEG_INFINITY, f32::max);
                let sum_exp: f32 = row.iter().map(|value| (value - maximum).exp()).sum();
                let log_sum_exp = maximum + sum_exp.ln();
                for (token_id, &value) in row.iter().enumerate() {
                    let score = if token_id == pad {
                        f32::NEG_INFINITY
                    } else {
                        value - log_sum_exp
                    };
                    candidates.push((scores[beam_index] + score, beam_index, token_id));
                }
            }
            let candidate_count = (2 * beam_size).min(candidates.len());
            if candidates.len() > candidate_count {
                candidates.select_nth_unstable_by(candidate_count, |left, right| {
                    right.0.total_cmp(&left.0)
                });
                candidates.truncate(candidate_count);
            }
            candidates.sort_unstable_by(|left, right| right.0.total_cmp(&left.0));

            let mut parents = Vec::with_capacity(beam_size);
            let mut tokens = Vec::with_capacity(beam_size);
            let mut next_beams = Vec::with_capacity(beam_size);
            let mut next_scores = Vec::with_capacity(beam_size);
            for (rank, (score, parent, token)) in candidates.into_iter().enumerate() {
                if token == eos {
                    if rank < beam_size {
                        finished.push((score / length as f32, beams[parent].clone()));
                    }
                    continue;
                }
                parents.push(parent);
                tokens.push(token);
                let mut beam = beams[parent].clone();
                beam.push(token);
                next_beams.push(beam);
                next_scores.push(score);
                if next_beams.len() == beam_size {
                    break;
                }
            }
            finished.sort_unstable_by(|left, right| right.0.total_cmp(&left.0));
            finished.truncate(beam_size);
            if next_scores.is_empty() {
                return finished
                    .first()
                    .map(|entry| entry.1.clone())
                    .ok_or_else(|| anyhow!("beam search produced no candidate"));
            }
            if finished.len() == beam_size
                && next_scores[0] / length as f32 <= finished.last().unwrap().0
            {
                return Ok(finished[0].1.clone());
            }
            if length == max_length - 1 {
                finished.extend(
                    next_scores
                        .iter()
                        .zip(&next_beams)
                        .map(|(&score, beam)| (score / length as f32, beam.clone())),
                );
                finished.sort_unstable_by(|left, right| right.0.total_cmp(&left.0));
                return finished
                    .first()
                    .map(|entry| entry.1.clone())
                    .ok_or_else(|| anyhow!("beam search produced no final sequence"));
            }

            let mut next_cache = HashMap::with_capacity(cache.len());
            for (name, value) in &cache {
                next_cache.insert(name.clone(), select_batch(value, &parents)?);
            }
            cache = next_cache;
            beams = next_beams;
            scores = next_scores;

            let repeated_mask = repeat_mask(mask, beams.len());
            let mut decoder_inputs: HashMap<String, DynValue> = HashMap::new();
            decoder_inputs.insert(
                "input_ids".to_owned(),
                Tensor::from_array((
                    vec![tokens.len(), 1],
                    tokens.iter().map(|&token| token as i64).collect::<Vec<_>>(),
                ))?
                .into_dyn(),
            );
            decoder_inputs.insert(
                "encoder_attention_mask".to_owned(),
                Tensor::from_array(repeated_mask)?.into_dyn(),
            );
            for (name, value) in &cache {
                let past_name = name.replacen("present.", "past_key_values.", 1);
                decoder_inputs.insert(past_name, Tensor::from_array(value.clone())?.into_dyn());
            }
            let names = self.cached_output_names.clone();
            let outputs = self.cached_decoder.run(decoder_inputs)?;
            logits = outputs[0].try_extract_array::<f32>()?.to_owned();
            for (index, name) in names.iter().enumerate().skip(1) {
                cache.insert(
                    name.clone(),
                    outputs[index].try_extract_array::<f32>()?.to_owned(),
                );
            }
        }
        Err(anyhow!("beam search ended without a result"))
    }
}

fn select_batch(value: &ArrayD<f32>, indices: &[usize]) -> Result<ArrayD<f32>> {
    Ok(value.select(Axis(0), indices))
}

fn repeat_mask(mask: &Array2<i64>, count: usize) -> Array2<i64> {
    let mut repeated = Array2::zeros((count, mask.shape()[1]));
    for mut row in repeated.axis_iter_mut(Axis(0)) {
        row.assign(&mask.index_axis(Axis(0), 0));
    }
    repeated
}

fn marian_chunks(tokens: &[String], limit: usize) -> Vec<Vec<String>> {
    if tokens.len() <= limit || limit == 0 {
        return vec![tokens.to_vec()];
    }
    let mut chunks = Vec::new();
    let mut start = 0;
    while start < tokens.len() {
        let mut end = (start + limit).min(tokens.len());
        for index in start + 1..end {
            if ends_sentence(&tokens[index - 1]) && tokens[index].starts_with('▁') {
                end = index;
                break;
            }
        }
        if end < tokens.len() && !tokens[end].starts_with('▁') {
            if let Some(index) = (start + 1..=end)
                .rev()
                .find(|&index| tokens[index].starts_with('▁'))
            {
                end = index;
            }
        }
        // A malformed or unusually long token should never stall chunking.
        end = end.max(start + 1);
        chunks.push(tokens[start..end].to_vec());
        start = end;
    }
    chunks
}

fn ends_sentence(token: &str) -> bool {
    token.ends_with('.') || token.ends_with('!') || token.ends_with('?')
}

fn is_bidi_formatting(character: char) -> bool {
    matches!(character as u32, 0x202A..=0x202E | 0x2066..=0x2069)
}

#[cfg(test)]
mod tests {
    use super::{is_bidi_formatting, marian_chunks};

    #[test]
    fn chunking_prefers_sentence_boundaries() {
        let tokens = ["▁Hello", ".", "▁World", "!", "▁Again"].map(str::to_owned);
        let chunks = marian_chunks(&tokens, 4);
        assert_eq!(
            chunks,
            vec![vec!["▁Hello", "."], vec!["▁World", "!"], vec!["▁Again"]]
        );
    }

    #[test]
    fn chunking_moves_cut_back_to_a_word_boundary() {
        let tokens = ["▁one", "▁two", "▁three", "piece", "▁four"].map(str::to_owned);
        let chunks = marian_chunks(&tokens, 3);
        assert_eq!(
            chunks,
            vec![vec!["▁one", "▁two"], vec!["▁three", "piece", "▁four"]]
        );
    }

    #[test]
    fn bidi_filter_covers_embedding_and_isolate_controls() {
        for codepoint in (0x202a..=0x202e).chain(0x2066..=0x2069) {
            assert!(is_bidi_formatting(char::from_u32(codepoint).unwrap()));
        }
        assert!(!is_bidi_formatting('א'));
    }
}
