use anyhow::{Result, ensure};
use motarjem_ct2 as ct;
use motarjem_marian::Marian;
use sentencepiece_rs::SentencePieceProcessor;
use std::path::Path;

const M2M: &str = "af am ar ast az ba be bg bn br bs ca ceb cs cy da de el en es et fa ff fi fr \
    fy ga gd gl gu ha he hi hr ht hu hy id ig ilo is it ja jv ka kk km kn ko lb \
    lg ln lo lt lv mg mk ml mn mr ms my ne nl no ns oc or pa pl ps pt ro ru sd \
    si sk sl so sq sr ss su sv sw ta th tl tn tr uk ur uz vi wo xh yi yo zh zu";

fn m2m_code(lang: &str) -> &str {
    if lang == "jw" { "jv" } else { lang }
}

pub fn through_english(engine: &str, lang: &str) -> bool {
    !matches!(lang, "en" | "fa")
        && match engine {
            "madlad" => false,
            "m2m" => !M2M.split_ascii_whitespace().any(|s| s == m2m_code(lang)),
            _ => true,
        }
}

pub enum Translator {
    Marian(Box<Marian>),
    Ct2 {
        model: ct::UniquePtr<ct::Translator>,
        tokenizer: Box<SentencePieceProcessor>,
        engine: String,
    },
}
impl Translator {
    pub fn load(engine: &str, runtime: &Path, threads: usize) -> Result<Self> {
        let (file, model) = match engine {
            "marian" => {
                return Ok(Self::Marian(Box::new(Marian::load(
                    Path::new(engine),
                    &runtime.join("onnxruntime.dll"),
                    threads,
                )?)));
            }
            "m2m" => ("sentencepiece.bpe.model", "m2m"),
            "argos" => ("sentencepiece.model", "argos/model"),
            "hplt" => ("model.en-fa.spm", "hplt/model"),
            "madlad" => ("spiece.model", "madlad"),
            _ => anyhow::bail!("Unknown translation model {engine}"),
        };
        let tokenizer = Box::new(SentencePieceProcessor::open(Path::new(engine).join(file))?);
        Ok(Self::Ct2 {
            model: ct::translator(model, threads)?,
            tokenizer,
            engine: engine.into(),
        })
    }

    pub fn translate(&mut self, texts: &[String], lang: &str) -> Result<Vec<String>> {
        let Self::Ct2 {
            model,
            tokenizer,
            engine,
        } = self
        else {
            let Self::Marian(m) = self else {
                unreachable!()
            };
            return m.translate(texts);
        };
        ensure!(
            !through_english(engine, lang),
            "Unsupported source language {lang}"
        );
        let m2m = engine == "m2m";
        let mut input = Vec::new();
        let mut indices = Vec::new();
        let mut output = vec![String::new(); texts.len()];
        for (idx, s) in texts
            .iter()
            .enumerate()
            .filter(|(_, s)| !s.trim().is_empty())
        {
            let mut pieces = if engine == "madlad" {
                tokenizer.encode(&format!("<2fa> {s}"))?
            } else {
                tokenizer.encode(s)?
            };
            if m2m {
                pieces.insert(0, format!("__{}__", m2m_code(lang)));
            }
            if m2m || engine == "madlad" {
                pieces.push("</s>".into());
            }
            input.push(ct::Sentence { pieces });
            indices.push(idx);
        }
        if !input.is_empty() {
            let results = model.pin_mut().translate(&input, m2m, !m2m)?;
            ensure!(results.len() == indices.len(), "Wrong translation count");
            for (idx, line) in indices.into_iter().zip(results) {
                let pieces = if m2m {
                    line.pieces
                        .strip_prefix(&["__fa__".to_string()])
                        .unwrap_or(&line.pieces)
                } else {
                    &line.pieces
                };
                output[idx] = tokenizer.decode(pieces)?.trim().to_owned();
            }
        }
        Ok(output)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn source_languages() {
        for lang in ["en", "fr", "jw", "jv"] {
            assert!(!through_english("m2m", lang));
        }
        for lang in ["yue", "unknown"] {
            assert!(through_english("m2m", lang));
        }
        assert!(through_english("argos", "fr"));
        assert!(!through_english("madlad", "fr"));
        assert!(!through_english("marian", "fa"));
    }
    #[test]
    #[ignore = "run from the staged model library with worker DLLs on PATH"]
    fn m2m_multilingual() -> Result<()> {
        let folder = Path::new("../target/test-library/m2m");
        let mut m = Translator::Ct2 {
            model: ct::translator(folder.to_str().unwrap(), 2)?,
            tokenizer: Box::new(SentencePieceProcessor::open(
                folder.join("sentencepiece.bpe.model"),
            )?),
            engine: "m2m".into(),
        };
        for (lang, lines) in [
            (
                "en",
                [
                    "Hello, how are you?",
                    "I forgot my keys at home.",
                    "",
                    "The train leaves at seven o'clock.",
                    "Please close the door.",
                ],
            ),
            (
                "fr",
                [
                    "Bonjour, comment allez-vous ?",
                    "J'ai oublié mes clés à la maison.",
                    "",
                    "Le train part à sept heures.",
                    "Veuillez fermer la porte.",
                ],
            ),
        ] {
            let translated = m.translate(&lines.map(String::from), lang)?;
            assert_eq!(translated[2], "");
            for (i, word) in [(0, "سلام"), (1, "کلید"), (3, "قطار"), (4, "ببند")] {
                assert!(
                    translated[i].replace('ي', "ی").contains(word),
                    "{translated:?}"
                );
            }
        }
        Ok(())
    }
}
