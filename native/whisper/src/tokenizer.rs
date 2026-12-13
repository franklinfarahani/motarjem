use anyhow::{Context, Result, bail};
use std::path::Path;
use tokenizers::Tokenizer;

const LANGUAGES: &[&str] = &[
    "af", "am", "ar", "as", "az", "ba", "be", "bg", "bn", "bo", "br", "bs", "ca", "cs", "cy", "da",
    "de", "el", "en", "es", "et", "eu", "fa", "fi", "fo", "fr", "gl", "gu", "ha", "haw", "he",
    "hi", "hr", "ht", "hu", "hy", "id", "is", "it", "ja", "jw", "ka", "kk", "km", "kn", "ko", "la",
    "lb", "ln", "lo", "lt", "lv", "mg", "mi", "mk", "ml", "mn", "mr", "ms", "mt", "my", "ne", "nl",
    "nn", "no", "oc", "pa", "pl", "ps", "pt", "ro", "ru", "sa", "sd", "si", "sk", "sl", "sn", "so",
    "sq", "sr", "su", "sv", "sw", "ta", "te", "tg", "th", "tk", "tl", "tr", "tt", "uk", "ur", "uz",
    "vi", "yi", "yo", "zh", "yue",
];

/// Whisper languages whose orthographies generally do not separate words with spaces.
pub fn is_unspaced_language(language: &str) -> bool {
    matches!(language, "zh" | "ja" | "th" | "lo" | "my" | "yue")
}

#[derive(Debug, Clone)]
pub struct WhisperTokenizer {
    tokenizer: Tokenizer,
    pub multilingual: bool,
    pub language: String,
    pub task: String,
    pub sot: u32,
    pub eot: u32,
    pub no_timestamps: u32,
    pub timestamp_begin: u32,
    pub no_speech: u32,
    pub sot_sequence: Vec<u32>,
}

impl WhisperTokenizer {
    pub fn load(model_dir: &Path, language: &str, task: &str) -> Result<Self> {
        if task != "transcribe" && task != "translate" {
            bail!("invalid Whisper task: {task}");
        }
        if !LANGUAGES.contains(&language) {
            bail!("unsupported Whisper language code: {language}");
        }
        let path = model_dir.join("tokenizer.json");
        let tokenizer = Tokenizer::from_file(&path)
            .map_err(anyhow::Error::msg)
            .with_context(|| format!("loading {}", path.display()))?;
        let sot = id(&tokenizer, "<|startoftranscript|>")?;
        let eot = id(&tokenizer, "<|endoftext|>")?;
        let nt = id(&tokenizer, "<|notimestamps|>")?;
        let language_id = tokenizer.token_to_id(&format!("<|{language}|>"));
        let task_id = tokenizer.token_to_id(&format!("<|{task}|>"));
        // English-only Whisper vocabularies keep the multilingual special tokens, so token
        // presence alone is not enough to decide whether the model prompt needs language/task.
        // The canonical English-only tokenizer uses eot=50256; multilingual uses eot=50257.
        let multilingual = eot != 50256 && language_id.is_some() && task_id.is_some();
        let mut sot_sequence = vec![sot];
        if multilingual {
            sot_sequence.push(language_id.unwrap());
            sot_sequence.push(task_id.unwrap());
        }
        let no_speech = tokenizer
            .token_to_id("<|nospeech|>")
            .or_else(|| tokenizer.token_to_id("<|nocaptions|>"))
            .unwrap_or(4);
        Ok(Self {
            tokenizer,
            multilingual,
            language: if multilingual {
                language.to_owned()
            } else {
                "en".into()
            },
            task: task.into(),
            sot,
            eot,
            no_timestamps: nt,
            timestamp_begin: nt + 1,
            no_speech,
            sot_sequence,
        })
    }

    pub fn encode(&self, text: &str) -> Vec<u32> {
        self.tokenizer
            .encode(text, false)
            .map(|e| e.get_ids().to_vec())
            .unwrap_or_default()
    }

    pub fn decode(&self, tokens: &[u32]) -> String {
        let filtered: Vec<u32> = tokens.iter().copied().filter(|t| *t < self.eot).collect();
        self.tokenizer.decode(&filtered, true).unwrap_or_default()
    }

    pub fn decode_with_timestamps(&self, tokens: &[u32]) -> String {
        let mut out = String::new();
        let mut plain = Vec::new();
        for token in tokens {
            if *token >= self.timestamp_begin {
                out.push_str(&self.decode(&plain));
                plain.clear();
                out.push_str(&format!(
                    "<|{:.2}|>",
                    (*token - self.timestamp_begin) as f32 * 0.02
                ));
            } else {
                plain.push(*token);
            }
        }
        out.push_str(&self.decode(&plain));
        out
    }

    /// Groups Whisper byte-level BPE tokens into display words with the tokens that formed them.
    pub fn split_to_word_tokens(&self, tokens: &[u32]) -> (Vec<String>, Vec<Vec<u32>>) {
        let full = self.decode_with_timestamps(tokens);
        let mut subwords = Vec::<(String, Vec<u32>)>::new();
        let mut current = Vec::new();
        let mut unicode_offset = 0usize;
        for token in tokens {
            current.push(*token);
            let decoded = self.decode_with_timestamps(&current);
            let replacement_index = decoded
                .find('\u{fffd}')
                .map(|i| decoded[..i].chars().count() + unicode_offset);
            let completed =
                replacement_index.is_none_or(|i| full.chars().nth(i) == Some('\u{fffd}'));
            if completed {
                unicode_offset += decoded.chars().count();
                subwords.push((decoded, std::mem::take(&mut current)));
            }
        }
        let mut words: Vec<String> = Vec::new();
        let mut word_tokens: Vec<Vec<u32>> = Vec::new();
        for (subword, ids) in subwords {
            if ids.is_empty() {
                continue;
            }
            let special = ids[0] >= self.eot;
            let punctuation = !subword.trim().is_empty()
                && subword.trim().chars().all(|c| c.is_ascii_punctuation());
            let starts_word = is_unspaced_language(&self.language)
                || special
                || subword.starts_with(' ')
                || punctuation
                || words.is_empty();
            if starts_word {
                words.push(subword);
                word_tokens.push(ids);
            } else if let (Some(last), Some(word_ids)) = (words.last_mut(), word_tokens.last_mut())
            {
                last.push_str(&subword);
                word_ids.extend(ids);
            }
        }
        (words, word_tokens)
    }
}

fn id(tokenizer: &Tokenizer, token: &str) -> Result<u32> {
    tokenizer
        .token_to_id(token)
        .with_context(|| format!("tokenizer is missing {token}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identifies_unspaced_whisper_languages() {
        for language in ["zh", "ja", "th", "lo", "my", "yue"] {
            assert!(is_unspaced_language(language), "{language}");
        }
        for language in ["en", "fa", "vi"] {
            assert!(!is_unspaced_language(language), "{language}");
        }
    }

    #[test]
    #[ignore = "requires local Whisper tokenizer model fixtures"]
    fn loads_english_multilingual_persian_and_taraneh_tokenizers() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/test-library");
        for (model, language) in [
            ("tiny.en", "en"),
            ("base", "en"),
            ("persian", "fa"),
            ("taraneh", "fa"),
        ] {
            let path = root.join(model);
            if !path.exists() {
                continue;
            }
            let tokenizer = WhisperTokenizer::load(&path, language, "transcribe").unwrap();
            assert_eq!(
                tokenizer.eot,
                if model.ends_with(".en") { 50256 } else { 50257 },
                "{model} end-of-text id"
            );
            let ids = tokenizer.encode("hello world");
            assert!(!ids.is_empty(), "{model} should encode ordinary text");
            assert_eq!(
                tokenizer.decode(&ids).to_lowercase(),
                "hello world",
                "{model}"
            );
            let (words, _) = tokenizer.split_to_word_tokens(&ids);
            assert!(words.len() >= 2, "{model} should preserve word boundaries");
            assert_eq!(words[1], " world", "{model} should keep the leading space");
            assert_eq!(
                tokenizer.sot_sequence.len(),
                if model.ends_with(".en") { 1 } else { 3 },
                "{model} prompt"
            );
        }
    }

    #[test]
    #[ignore = "requires local Whisper tokenizer model fixtures"]
    fn unspaced_language_word_tokens_preserve_unicode_bytes() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/test-library/base");
        let tokenizer = WhisperTokenizer::load(&root, "ja", "transcribe").unwrap();
        let text = "こんにちは世界";
        let ids = tokenizer.encode(text);
        let (words, groups) = tokenizer.split_to_word_tokens(&ids);
        assert_eq!(words.concat(), text);
        assert_eq!(
            groups.concat(),
            ids,
            "byte-level BPE IDs must remain intact"
        );
        assert!(
            words.len() > 1,
            "Japanese text should be split into display units"
        );
    }
}
