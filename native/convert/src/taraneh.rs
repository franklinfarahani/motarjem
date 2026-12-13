use crate::ct2::{self, DType, Tensor};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{collections::HashMap, fs, path::Path};

const ENCODER_LAYERS: usize = 6;
const DECODER_LAYERS: usize = 6;

struct Safetensors {
    bytes: Vec<u8>,
    data_offset: usize,
    entries: HashMap<String, Entry>,
}
struct Entry {
    shape: Vec<u32>,
    start: usize,
    end: usize,
}
impl Safetensors {
    fn open(path: &Path) -> Result<Self> {
        let bytes = fs::read(path).with_context(|| format!("read {}", path.display()))?;
        ensure!(bytes.len() >= 8, "truncated safetensors file");
        let len = u64::from_le_bytes(bytes[..8].try_into().unwrap()) as usize;
        ensure!(
            len > 0 && len <= 100_000_000 && len <= bytes.len() - 8,
            "invalid safetensors header size"
        );
        let header: Value = serde_json::from_slice(&bytes[8..8 + len])?;
        let mut entries = HashMap::new();
        for (name, value) in header
            .as_object()
            .context("safetensors header is not an object")?
        {
            if name == "__metadata__" {
                continue;
            }
            ensure!(
                value["dtype"] == "F32",
                "unexpected checkpoint dtype for {name}"
            );
            let shape = value["shape"]
                .as_array()
                .context("tensor shape missing")?
                .iter()
                .map(|v| {
                    v.as_u64()
                        .map(|n| n as u32)
                        .context("invalid tensor dimension")
                })
                .collect::<Result<Vec<_>>>()?;
            let offsets = value["data_offsets"]
                .as_array()
                .context("tensor offsets missing")?;
            let start = offsets[0].as_u64().context("invalid tensor start")? as usize;
            let end = offsets[1].as_u64().context("invalid tensor end")? as usize;
            ensure!(
                start <= end && 8 + len + end <= bytes.len(),
                "tensor range out of bounds: {name}"
            );
            let count = shape.iter().map(|d| *d as usize).product::<usize>();
            ensure!(
                end - start == count * 4,
                "invalid tensor byte count: {name}"
            );
            entries.insert(name.clone(), Entry { shape, start, end });
        }
        Ok(Self {
            bytes,
            data_offset: 8 + len,
            entries,
        })
    }
    fn raw(&self, name: &str) -> Result<(&[u32], &[u8])> {
        let e = self
            .entries
            .get(name)
            .with_context(|| format!("missing checkpoint tensor {name}"))?;
        Ok((
            &e.shape,
            &self.bytes[self.data_offset + e.start..self.data_offset + e.end],
        ))
    }
    fn f32(&self, name: &str) -> Result<Vec<f32>> {
        let (shape, b) = self.raw(name)?;
        let _ = shape;
        Ok(b.chunks_exact(4)
            .map(|c| f32::from_le_bytes(c.try_into().unwrap()))
            .collect())
    }
    fn shape(&self, name: &str) -> Result<&[u32]> {
        self.entries
            .get(name)
            .map(|e| e.shape.as_slice())
            .with_context(|| format!("missing checkpoint tensor {name}"))
    }
}

fn push_f32(tensors: &mut Vec<Tensor>, name: impl Into<String>, shape: Vec<u32>, values: &[f32]) {
    let bytes = values.iter().flat_map(|v| v.to_le_bytes()).collect();
    tensors.push(Tensor {
        name: name.into(),
        shape,
        dtype: DType::F32,
        bytes,
    });
}
fn push_quantized(
    tensors: &mut Vec<Tensor>,
    name: &str,
    shape: Vec<u32>,
    values: &[f32],
) -> Result<()> {
    let rows = *shape
        .first()
        .context("quantized tensor needs a row dimension")? as usize;
    let width = values.len() / rows;
    ensure!(
        rows * width == values.len(),
        "invalid quantized tensor size: {name}"
    );
    let mut scales = Vec::with_capacity(rows);
    let mut bytes = Vec::with_capacity(values.len());
    for row in values.chunks_exact(width) {
        let mut peak = 0f32;
        for v in row {
            peak = peak.max(v.abs());
        }
        if peak == 0. {
            peak = 127.
        };
        peak = peak.max(127f32 / f32::MAX);
        let scale = 127f32 / peak;
        scales.push(scale);
        bytes.extend(
            row.iter()
                .map(|v| (v * scale).round_ties_even().clamp(-128., 127.) as i8 as u8),
        );
    }
    tensors.push(Tensor {
        name: format!("{name}/weight"),
        shape,
        dtype: DType::I8,
        bytes,
    });
    push_f32(
        tensors,
        format!("{name}/weight_scale"),
        vec![rows as u32],
        &scales,
    );
    Ok(())
}
fn copy_linear(t: &mut Vec<Tensor>, src: &Safetensors, source: &str, dest: &str) -> Result<()> {
    let shape = src.shape(&format!("{source}.weight"))?.to_vec();
    let w = src.f32(&format!("{source}.weight"))?;
    push_quantized(t, dest, shape, &w)?;
    let b = src.f32(&format!("{source}.bias"))?;
    push_f32(t, format!("{dest}/bias"), vec![b.len() as u32], &b);
    Ok(())
}
fn copy_norm(t: &mut Vec<Tensor>, src: &Safetensors, source: &str, dest: &str) -> Result<()> {
    for (field, out) in [("weight", "gamma"), ("bias", "beta")] {
        let v = src.f32(&format!("{source}.{field}"))?;
        push_f32(t, format!("{dest}/{out}"), vec![v.len() as u32], &v);
    }
    Ok(())
}
fn cat(t: &mut Vec<Tensor>, src: &Safetensors, sources: &[String], dest: &str) -> Result<()> {
    let mut values = Vec::new();
    let mut rows = 0;
    for source in sources {
        let shape = src.shape(source)?;
        ensure!(shape.len() == 2, "expected matrix {source}");
        rows += shape[0];
        values.extend(src.f32(source)?);
    }
    let cols = src.shape(&sources[0])?[1];
    push_quantized(t, dest, vec![rows, cols], &values)?;
    Ok(())
}
fn cat_bias(t: &mut Vec<Tensor>, src: &Safetensors, sources: &[String], dest: &str) -> Result<()> {
    let mut values = Vec::new();
    for source in sources {
        if let Ok(bias) = src.f32(source) {
            values.extend(bias);
        } else {
            let weight = source
                .strip_suffix(".bias")
                .context("invalid fused bias key")?
                .to_owned()
                + ".weight";
            let rows = src.shape(&weight)?[0] as usize;
            values.resize(values.len() + rows, 0.);
        }
    }
    let n = values.len() as u32;
    push_f32(t, dest, vec![n], &values);
    Ok(())
}
fn attention(
    t: &mut Vec<Tensor>,
    src: &Safetensors,
    source: &str,
    dest: &str,
    cross: bool,
) -> Result<()> {
    copy_norm(
        t,
        src,
        &format!("{source}_layer_norm"),
        &format!("{dest}/layer_norm"),
    )?;
    if cross {
        copy_linear(
            t,
            src,
            &format!("{source}.q_proj"),
            &format!("{dest}/linear_0"),
        )?;
        let parts = ["k_proj", "v_proj"];
        let names = parts
            .iter()
            .map(|p| format!("{source}.{p}.weight"))
            .collect::<Vec<_>>();
        cat(t, src, &names, &format!("{dest}/linear_1"))?;
        let biases = parts
            .iter()
            .map(|p| format!("{source}.{p}.bias"))
            .collect::<Vec<_>>();
        cat_bias(t, src, &biases, &format!("{dest}/linear_1/bias"))?;
        copy_linear(
            t,
            src,
            &format!("{source}.out_proj"),
            &format!("{dest}/linear_2"),
        )?;
    } else {
        let parts = ["q_proj", "k_proj", "v_proj"];
        let names = parts
            .iter()
            .map(|p| format!("{source}.{p}.weight"))
            .collect::<Vec<_>>();
        cat(t, src, &names, &format!("{dest}/linear_0"))?;
        let biases = parts
            .iter()
            .map(|p| format!("{source}.{p}.bias"))
            .collect::<Vec<_>>();
        cat_bias(t, src, &biases, &format!("{dest}/linear_0/bias"))?;
        copy_linear(
            t,
            src,
            &format!("{source}.out_proj"),
            &format!("{dest}/linear_1"),
        )?;
    }
    Ok(())
}
fn stack(
    t: &mut Vec<Tensor>,
    src: &Safetensors,
    name: &str,
    dest: &str,
    layers: usize,
    decoder: bool,
) -> Result<()> {
    let pos = src.f32(&format!("{name}.embed_positions.weight"))?;
    let shape = src
        .shape(&format!("{name}.embed_positions.weight"))?
        .to_vec();
    push_f32(
        t,
        format!("{dest}/position_encodings/encodings"),
        shape,
        &pos,
    );
    copy_norm(
        t,
        src,
        &format!("{name}.layer_norm"),
        &format!("{dest}/layer_norm"),
    )?;
    for i in 0..layers {
        let base = format!("{name}.layers.{i}");
        let out = format!("{dest}/layer_{i}");
        attention(
            t,
            src,
            &format!("{base}.self_attn"),
            &format!("{out}/self_attention"),
            false,
        )?;
        if decoder {
            attention(
                t,
                src,
                &format!("{base}.encoder_attn"),
                &format!("{out}/attention"),
                true,
            )?;
        }
        for (input, output) in [("fc1", "linear_0"), ("fc2", "linear_1")] {
            copy_linear(
                t,
                src,
                &format!("{base}.{input}"),
                &format!("{out}/ffn/{output}"),
            )?;
        }
        copy_norm(
            t,
            src,
            &format!("{base}.final_layer_norm"),
            &format!("{out}/ffn/layer_norm"),
        )?;
    }
    Ok(())
}

fn config_tokenizer(dir: &Path, stage: &Path) -> Result<()> {
    let generation: Value = serde_json::from_slice(&fs::read(dir.join("generation_config.json"))?)?;
    let mut langs = generation["lang_to_id"]
        .as_object()
        .context("lang_to_id missing")?
        .values()
        .map(|v| v.as_i64().context("invalid language token id"))
        .collect::<Result<Vec<_>>>()?;
    langs.sort_unstable();
    let config = json!({"alignment_heads":generation["alignment_heads"],"lang_ids":langs,"suppress_ids":generation["suppress_tokens"],"suppress_ids_begin":generation["begin_suppress_tokens"]});
    write_json(stage.join("config.json"), &config)?;
    let source_vocab: HashMap<String, u64> =
        serde_json::from_slice(&fs::read(dir.join("vocab.json"))?)?;
    let token_config: Value =
        serde_json::from_slice(&fs::read(dir.join("tokenizer_config.json"))?)?;
    let mut vocab = vec![String::new(); source_vocab.len()];
    for (token, id) in source_vocab {
        let id = id as usize;
        if id >= vocab.len() {
            vocab.resize(id + 1, String::new());
        }
        vocab[id] = token;
    }
    let mut added = Vec::new();
    let mut ids = token_config["added_tokens_decoder"]
        .as_object()
        .context("added_tokens_decoder missing")?
        .iter()
        .map(|(id, v)| (id.parse::<usize>().unwrap_or(usize::MAX), v.clone()))
        .collect::<Vec<_>>();
    ids.sort_by_key(|(id, _)| *id);
    for (id, props) in ids {
        if id >= vocab.len() {
            vocab.resize(id + 1, String::new());
        }
        let content = props["content"]
            .as_str()
            .context("added token content missing")?;
        if !vocab[id].is_empty() {
            ensure!(vocab[id] == content, "token id mismatch for {content}");
        }
        vocab[id] = content.to_owned();
        let mut token = props;
        token["id"] = json!(id);
        added.push(token);
    }
    write_json(stage.join("vocabulary.json"), &json!(vocab))?;
    let mut merges = Vec::<[String; 2]>::new();
    for line in fs::read_to_string(dir.join("merges.txt"))?.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut split = line.splitn(2, ' ');
        let a = split.next().unwrap();
        let b = split.next().context("invalid BPE merge line")?;
        merges.push([a.to_owned(), b.to_owned()]);
    }
    let model = json!({"type":"BPE","dropout":null,"unk_token":token_config["unk_token"],"continuing_subword_prefix":null,"end_of_word_suffix":null,"fuse_unk":false,"byte_fallback":false,"ignore_merges":false,"vocab":source_vocab_value(dir)?,"merges":merges});
    let add_prefix = token_config["add_prefix_space"].as_bool().unwrap_or(false);
    let tokenizer = json!({"version":"1.0","truncation":null,"padding":null,"added_tokens":added,"normalizer":null,
        "pre_tokenizer":{"type":"ByteLevel","add_prefix_space":add_prefix,"trim_offsets":true,"use_regex":true},"post_processor":null,
        "decoder":{"type":"ByteLevel","add_prefix_space":true,"trim_offsets":true,"use_regex":true},"model":model});
    write_json(stage.join("tokenizer.json"), &tokenizer)?;
    Ok(())
}
fn source_vocab_value(dir: &Path) -> Result<Value> {
    Ok(serde_json::from_slice(&fs::read(dir.join("vocab.json"))?)?)
}
fn write_json(path: impl AsRef<Path>, v: &Value) -> Result<()> {
    let mut b = serde_json::to_vec_pretty(v)?;
    b.push(b'\n');
    fs::write(path, b)?;
    Ok(())
}

pub fn convert(dir: &Path) -> Result<()> {
    ensure!(
        dir.is_dir(),
        "model directory does not exist: {}",
        dir.display()
    );
    let outputs = [
        "model.bin",
        "config.json",
        "vocabulary.json",
        "tokenizer.json",
    ];
    if outputs.iter().all(|n| dir.join(n).is_file()) {
        return Ok(());
    }
    let src = Safetensors::open(&dir.join("model.safetensors"))?;
    let mut tensors = Vec::new();
    for (source, dest) in [
        ("model.encoder.conv1", "encoder/conv1"),
        ("model.encoder.conv2", "encoder/conv2"),
    ] {
        copy_linear(&mut tensors, &src, source, dest)?;
    }
    stack(
        &mut tensors,
        &src,
        "model.encoder",
        "encoder",
        ENCODER_LAYERS,
        false,
    )?;
    stack(
        &mut tensors,
        &src,
        "model.decoder",
        "decoder",
        DECODER_LAYERS,
        true,
    )?;
    let emb = src.f32("model.decoder.embed_tokens.weight")?;
    let emb_shape = src.shape("model.decoder.embed_tokens.weight")?.to_vec();
    push_quantized(&mut tensors, "decoder/embeddings", emb_shape, &emb)?;
    let pos = src.f32("model.decoder.embed_positions.weight")?;
    let pos_shape = src.shape("model.decoder.embed_positions.weight")?.to_vec();
    // Replace any duplicate positional registration that was carried by the decoder stack.
    tensors.retain(|t| t.name != "decoder/position_encodings/encodings");
    push_f32(
        &mut tensors,
        "decoder/position_encodings/encodings",
        pos_shape,
        &pos,
    );
    for (name, value, dtype) in [
        ("decoder/activation", 3u8, DType::I8),
        ("decoder/alibi", 0, DType::I8),
        ("decoder/alibi_use_positive_positions", 0, DType::I8),
        ("decoder/pre_norm", 1, DType::I8),
        ("decoder/scale_alibi", 0, DType::I8),
        ("decoder/scale_embeddings", 0, DType::I8),
        ("decoder/start_from_zero_embedding", 0, DType::I8),
    ] {
        tensors.push(Tensor {
            name: name.into(),
            shape: vec![],
            dtype,
            bytes: vec![value],
        });
    }
    for (name, value) in [
        ("decoder/alignment_heads", 1i16),
        ("decoder/alignment_layer", -1i16),
        ("decoder/num_heads", 8i16),
        ("encoder/num_heads", 8i16),
    ] {
        tensors.push(Tensor {
            name: name.into(),
            shape: vec![],
            dtype: DType::I16,
            bytes: value.to_le_bytes().to_vec(),
        });
    }
    tensors.sort_by(|a, b| a.name.cmp(&b.name));
    let aliases = vec![(
        "decoder/projection/weight".into(),
        "decoder/embeddings/weight".into(),
    )];
    let stage = tempfile::tempdir_in(dir)?;
    ct2::write_model(
        &stage.path().join("model.bin"),
        "WhisperSpec",
        3,
        &tensors,
        &aliases,
    )?;
    config_tokenizer(dir, stage.path())?;
    for name in outputs {
        fs::rename(stage.path().join(name), dir.join(name))
            .with_context(|| format!("publish {name}"))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[ignore = "requires checked-in model fixtures"]
    #[test]
    fn raw_checkpoint_converts_to_reference_without_touching_source() -> Result<()> {
        let target = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target");
        let input = target.join("catalog-check/taraneh");
        let reference = target.join("test-library/taraneh");
        let temp = tempfile::tempdir_in(&target)?;
        for name in [
            "model.safetensors",
            "generation_config.json",
            "tokenizer_config.json",
            "vocab.json",
            "merges.txt",
        ] {
            fs::copy(input.join(name), temp.path().join(name))?;
        }
        convert(temp.path())?;
        for name in ["model.bin", "config.json", "vocabulary.json"] {
            if name == "model.bin" {
                let actual = fs::read(temp.path().join(name))?;
                let expected = fs::read(reference.join(name))?;
                ensure!(
                    actual == expected,
                    "model.bin differs from the converted fixture ({} vs {} bytes)",
                    actual.len(),
                    expected.len()
                );
            } else if name == "config.json" {
                let actual: Value = serde_json::from_slice(&fs::read(temp.path().join(name))?)?;
                let expected: Value = serde_json::from_slice(&fs::read(reference.join(name))?)?;
                ensure!(
                    actual == expected,
                    "config differs: actual={actual:?} expected={expected:?}"
                );
            } else {
                let actual: Value = serde_json::from_slice(&fs::read(temp.path().join(name))?)?;
                let expected: Value = serde_json::from_slice(&fs::read(reference.join(name))?)?;
                if name == "vocabulary.json" {
                    let a = actual.as_array().unwrap();
                    let b = expected.as_array().unwrap();
                    let i = (0..a.len().min(b.len())).find(|i| a[*i] != b[*i]);
                    ensure!(
                        a == b,
                        "vocabulary differs at {i:?}: actual {:?}, expected {:?}",
                        i.map(|i| &a[i]),
                        i.map(|i| &b[i])
                    );
                } else {
                    ensure!(
                        actual == expected,
                        "{name} differs from the converted fixture"
                    );
                }
            }
        }
        let actual: Value = serde_json::from_slice(&fs::read(temp.path().join("tokenizer.json"))?)?;
        let expected: Value = serde_json::from_slice(&fs::read(reference.join("tokenizer.json"))?)?;
        ensure!(
            actual == expected,
            "tokenizer.json differs from the converted fixture"
        );
        Ok(())
    }

    #[ignore = "requires checked-in converted model fixture"]
    #[test]
    fn converted_fixture_is_accepted_without_changing_inputs() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/test-library/taraneh");
        if root.join("model.bin").exists() {
            convert(&root).unwrap();
        }
    }
}
