//! Native, offline conversion of Motarjem checkpoints to CTranslate2.

pub mod ct2;
pub mod hplt;
mod taraneh;

use anyhow::{Result, bail};
use std::path::Path;

/// Convert an installed HPLT or Taraneh checkpoint in place, preserving downloaded inputs.
pub fn convert(id: &str, dir: &Path) -> Result<()> {
    match id {
        "hplt" => hplt::convert(dir),
        "taraneh" => taraneh::convert(dir),
        _ => bail!("unsupported model conversion: {id}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, path::Path};
    use tempfile::tempdir;

    #[test]
    fn rejects_unknown_model() {
        let error = convert("unknown", Path::new(".")).unwrap_err();
        assert!(error.to_string().contains("unsupported model conversion"));
    }

    #[test]
    fn complete_taraneh_outputs_make_retries_idempotent() {
        let dir = tempdir().unwrap();
        for name in [
            "model.bin",
            "config.json",
            "vocabulary.json",
            "tokenizer.json",
        ] {
            fs::write(dir.path().join(name), b"fixture").unwrap();
        }
        convert("taraneh", dir.path()).unwrap();
    }
}
