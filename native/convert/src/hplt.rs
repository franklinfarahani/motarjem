//! Convert only the pinned Marian HPLT checkpoint. The installer verifies its SHA-256 first.
use crate::ct2::{DType, Tensor, write_model};
use anyhow::{Context, Result, ensure};
use sentencepiece_rs::SentencePieceProcessor;
use std::{
    fs::{self, File},
    io::Read,
    path::Path,
};
use zip::ZipArchive;

const DIM: usize = 512;
const VOCAB: usize = 64000;

struct Model {
    zip: ZipArchive<File>,
    tensors: Vec<Tensor>,
}

impl Model {
    fn read(&mut self, key: &str, rows: usize, cols: usize) -> Result<Vec<f32>> {
        let mut member = self
            .zip
            .by_name(&format!("{key}.npy"))
            .with_context(|| key.to_owned())?;
        let mut prefix = [0; 10];
        member.read_exact(&mut prefix)?;
        ensure!(
            &prefix[..8] == b"\x93NUMPY\x01\x00",
            "Invalid NumPy header for {key}"
        );
        let mut header = vec![0; u16::from_le_bytes([prefix[8], prefix[9]]) as usize];
        member.read_exact(&mut header)?;
        let header = std::str::from_utf8(&header)?;
        ensure!(
            header.contains("'<f4'")
                && header.contains("'fortran_order': False")
                && header.contains(&format!("({rows}, {cols})")),
            "Unexpected HPLT tensor {key}: {header}"
        );
        let mut bytes = vec![0; rows * cols * 4];
        member.read_exact(&mut bytes)?;
        Ok(bytes
            .chunks_exact(4)
            .map(|v| f32::from_le_bytes(v.try_into().unwrap()))
            .collect())
    }

    fn floats(&mut self, name: String, shape: Vec<u32>, values: &[f32]) {
        self.tensors.push(Tensor {
            name,
            shape,
            dtype: DType::F32,
            bytes: values.iter().flat_map(|x| x.to_le_bytes()).collect(),
        });
    }

    fn weight(&mut self, name: &str, values: &[f32], width: usize) {
        let mut scales = Vec::new();
        let mut bytes = Vec::with_capacity(values.len());
        for row in values.chunks_exact(width) {
            let peak = row.iter().fold(0f32, |max, v| max.max(v.abs()));
            let scale = if peak == 0. {
                1.
            } else {
                127. / peak.max(127. / f32::MAX)
            };
            scales.push(scale);
            bytes.extend(
                row.iter()
                    .map(|v| (v * scale).round_ties_even() as i8 as u8),
            );
        }
        let rows = scales.len() as u32;
        self.tensors.push(Tensor {
            name: format!("{name}/weight"),
            shape: vec![rows, width as u32],
            dtype: DType::I8,
            bytes,
        });
        self.floats(format!("{name}/weight_scale"), vec![rows], &scales);
    }

    fn layer(&mut self, source: &str, dest: &str, norm: &str, groups: &[&str]) -> Result<()> {
        for (key, field) in [("scale", "gamma"), ("bias", "beta")] {
            let values = self.read(&format!("{source}_{norm}_ln_{key}"), 1, DIM)?;
            self.floats(
                format!("{dest}/layer_norm/{field}"),
                vec![DIM as u32],
                &values,
            );
        }
        // Marian projects with [in, out] weights. CT2 expects [out, in] and fuses QKV or KV.
        for (index, group) in groups.iter().enumerate() {
            let inputs = if *group == "2" { 4 * DIM } else { DIM };
            let outputs = if *group == "1" { 4 * DIM } else { DIM };
            let mut weights = Vec::with_capacity(group.len() * inputs * outputs);
            let mut bias = Vec::new();
            for suffix in group.chars() {
                let matrix = self.read(&format!("{source}_W{suffix}"), inputs, outputs)?;
                for i in 0..outputs {
                    weights.extend(matrix.iter().skip(i).step_by(outputs).copied());
                }
                bias.extend(self.read(&format!("{source}_b{suffix}"), 1, outputs)?);
            }
            let layer = format!("{dest}/linear_{index}");
            self.weight(&layer, &weights, inputs);
            self.floats(format!("{layer}/bias"), vec![bias.len() as u32], &bias);
        }
        Ok(())
    }
}

pub fn convert(dir: &Path) -> Result<()> {
    let dest = dir.join("model");
    if ["model.bin", "config.json", "shared_vocabulary.json"]
        .iter()
        .all(|file| dest.join(file).is_file())
    {
        return Ok(());
    }
    let stage = tempfile::tempdir_in(dir)?;
    let out = stage.path();
    let mut m = Model {
        zip: ZipArchive::new(File::open(dir.join("model.npz.best-chrf.npz"))?)?,
        tensors: vec![],
    };
    let embedding = m.read("Wemb", VOCAB, DIM)?;
    m.weight("decoder/embeddings", &embedding, DIM);
    drop(embedding);
    let bias = m.read("decoder_ff_logit_out_b", 1, VOCAB)?;
    m.floats("decoder/projection/bias".into(), vec![VOCAB as u32], &bias);
    let mut pos = vec![0f32; 2048 * DIM];
    for i in 0..DIM / 2 {
        let scale = 10000f64.powf((2 * i) as f64 / DIM as f64);
        for (p, row) in pos.chunks_exact_mut(DIM).enumerate() {
            let (s, c) = (p as f64 / scale).sin_cos();
            row[i] = s as f32;
            row[i + DIM / 2] = c as f32;
        }
    }
    m.floats(
        "decoder/position_encodings/encodings".into(),
        vec![2048, DIM as u32],
        &pos,
    );
    for side in ["encoder", "decoder"] {
        for n in 0..6 {
            let src = format!("{side}_l{}", n + 1);
            let dst = format!("{side}/layer_{n}");
            m.layer(
                &format!("{src}_ffn"),
                &format!("{dst}/ffn"),
                "ffn",
                &["1", "2"],
            )?;
            m.layer(
                &format!("{src}_self"),
                &format!("{dst}/self_attention"),
                "Wo",
                &["qkv", "o"],
            )?;
            if side == "decoder" {
                m.layer(
                    &format!("{src}_context"),
                    &format!("{dst}/attention"),
                    "Wo",
                    &["q", "kv", "o"],
                )?;
            }
        }
    }
    for (name, value) in [
        ("decoder/activation", 0),
        ("decoder/alibi", 0),
        ("decoder/alibi_use_positive_positions", 0),
        ("decoder/pre_norm", 0),
        ("decoder/scale_alibi", 0),
        ("decoder/scale_embeddings", 1),
        ("decoder/start_from_zero_embedding", 1),
        ("encoder/activation", 0),
        ("encoder/embeddings_merge", 0),
        ("encoder/multi_query_attention", 0),
        ("encoder/pre_norm", 0),
        ("encoder/scale_embeddings", 1),
    ] {
        m.tensors.push(Tensor {
            name: name.into(),
            shape: vec![],
            dtype: DType::I8,
            bytes: vec![value],
        });
    }
    for (name, value) in [
        ("decoder/alignment_heads", 1i16),
        ("decoder/alignment_layer", -1),
        ("decoder/num_heads", 8),
        ("encoder/num_heads", 8),
    ] {
        m.tensors.push(Tensor {
            name: name.into(),
            shape: vec![],
            dtype: DType::I16,
            bytes: value.to_le_bytes().to_vec(),
        });
    }
    m.tensors.sort_by(|a, b| a.name.cmp(&b.name));
    let aliases = [
        ("decoder/projection/weight", "decoder/embeddings/weight"),
        ("encoder/embeddings_0/weight", "decoder/embeddings/weight"),
        (
            "encoder/position_encodings/encodings",
            "decoder/position_encodings/encodings",
        ),
    ]
    .map(|(a, b)| (a.into(), b.into()));
    write_model(
        &out.join("model.bin"),
        "TransformerSpec",
        7,
        &m.tensors,
        &aliases,
    )?;
    let sp = SentencePieceProcessor::open(dir.join("model.en-fa.spm"))?;
    ensure!(
        sp.model().vocab_size() == VOCAB,
        "Unexpected HPLT vocabulary size"
    );
    let vocab = (0..VOCAB)
        .map(|id| sp.id_to_piece(id))
        .collect::<Result<Vec<_>, _>>()?;
    fs::write(
        out.join("shared_vocabulary.json"),
        serde_json::to_vec(&vocab)?,
    )?;
    fs::write(
        out.join("config.json"),
        serde_json::to_vec(&serde_json::json!({
            "add_source_bos":false,"add_source_eos":true,"bos_token":"<s>","decoder_start_token":"<s>",
            "eos_token":"</s>","layer_norm_epsilon":null,"multi_query_attention":false,"unk_token":"<unk>"
        }))?,
    )?;
    fs::rename(out, dest)?;
    Ok(())
}

#[test]
#[ignore = "requires the original HPLT pack and a known-good converted fixture"]
fn hplt_matches_reference() -> Result<()> {
    let target = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target");
    let tmp = tempfile::tempdir_in(&target)?;
    for file in ["model.npz.best-chrf.npz", "model.en-fa.spm"] {
        fs::hard_link(
            target.join("catalog-check/hplt").join(file),
            tmp.path().join(file),
        )?;
    }
    convert(tmp.path())?;
    let reference = target.join("test-library/hplt/model");
    let actual = tmp.path().join("model");
    for file in ["config.json", "shared_vocabulary.json"] {
        let json = |dir: &Path| -> Result<serde_json::Value> {
            Ok(serde_json::from_slice(&fs::read(dir.join(file))?)?)
        };
        ensure!(json(&reference)? == json(&actual)?, "Different {file}");
    }
    let a = fs::read(actual.join("model.bin"))?;
    let b = fs::read(reference.join("model.bin"))?;
    ensure!(
        a.len() == b.len(),
        "Different sizes {} {}",
        a.len(),
        b.len()
    );
    let mismatches = a.iter().zip(&b).filter(|(a, b)| a != b).count();
    ensure!(mismatches == 0, "{mismatches} bytes differ");
    Ok(())
}
