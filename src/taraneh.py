"""Convert Motarjem's pinned Taraneh-WBase checkpoint to CTranslate2 INT8."""

import json
import math
import struct
import sys
from pathlib import Path
from tempfile import TemporaryDirectory

import numpy as np
from ctranslate2.converters.utils import fuse_linear
from ctranslate2.specs import WhisperSpec
from ctranslate2.specs.common_spec import LinearSpec
from tokenizers import AddedToken, Tokenizer, decoders, models, pre_tokenizers


def _read_json(path: Path):
    return json.loads(path.read_text(encoding="utf-8"))


def _weights(path: Path) -> dict[str, np.ndarray]:
    with path.open("rb") as source:
        prefix = source.read(8)
        if len(prefix) != 8:
            raise ValueError("Truncated Taraneh safetensors header")
        header_size, = struct.unpack("<Q", prefix)
        if not 0 < header_size <= 100_000_000:
            raise ValueError("Invalid Taraneh safetensors header size")
        header = json.loads(source.read(header_size))

    header.pop("__metadata__", None)
    # CT2 updates float weights in place during quantization. Copy-on-write
    # keeps the validated download intact and avoids loading a second checkpoint.
    data = np.memmap(path, dtype=np.uint8, mode="c", offset=8 + header_size)
    weights = {}
    for name, tensor in header.items():
        shape = tensor["shape"]
        start, end = tensor["data_offsets"]
        count = math.prod(shape)
        if (
            tensor["dtype"] != "F32"
            or not 0 <= start <= end <= data.nbytes
            or end - start != count * 4
        ):
            raise ValueError(f"Invalid Taraneh tensor: {name}")
        weights[name] = np.frombuffer(data, dtype="<f4", count=count, offset=start).reshape(shape)
    return weights


def _weight_and_bias(spec, weights, name):
    spec.weight = weights[name + ".weight"]
    spec.bias = weights[name + ".bias"]


def _layer_norm(spec, weights, name):
    spec.gamma = weights[name + ".weight"]
    spec.beta = weights[name + ".bias"]


def _attention(spec, weights, name, *, cross=False):
    query, key, value = LinearSpec(), LinearSpec(), LinearSpec()
    _weight_and_bias(query, weights, name + ".q_proj")
    key.weight = weights[name + ".k_proj.weight"]
    _weight_and_bias(value, weights, name + ".v_proj")
    # CT2 fuses QKV for self-attention and KV for cross-attention.
    if cross:
        fuse_linear(spec.linear[0], [query])
        fuse_linear(spec.linear[1], [key, value])
    else:
        fuse_linear(spec.linear[0], [query, key, value])
    _weight_and_bias(spec.linear[-1], weights, name + ".out_proj")
    _layer_norm(spec.layer_norm, weights, name + "_layer_norm")


def _stack(spec, weights, name, *, decoder=False):
    spec.position_encodings.encodings = weights[name + ".embed_positions.weight"]
    _layer_norm(spec.layer_norm, weights, name + ".layer_norm")
    for index, layer in enumerate(spec.layer):
        base = f"{name}.layers.{index}"
        _attention(layer.self_attention, weights, base + ".self_attn")
        if decoder:
            _attention(layer.attention, weights, base + ".encoder_attn", cross=True)
        _weight_and_bias(layer.ffn.linear_0, weights, base + ".fc1")
        _weight_and_bias(layer.ffn.linear_1, weights, base + ".fc2")
        _layer_norm(layer.ffn.layer_norm, weights, base + ".final_layer_norm")


def _tokenizer(folder: Path) -> Tokenizer:
    config = _read_json(folder / "tokenizer_config.json")
    bpe = models.BPE.from_file(
        str(folder / "vocab.json"), str(folder / "merges.txt"), unk_token=config["unk_token"]
    )
    tokenizer = Tokenizer(bpe)
    tokenizer.pre_tokenizer = pre_tokenizers.ByteLevel(add_prefix_space=config["add_prefix_space"])
    tokenizer.decoder = decoders.ByteLevel()
    tokens = config["added_tokens_decoder"]
    for index in sorted(tokens, key=int):
        properties = tokens[index]
        token = AddedToken(**properties)
        if properties["special"]:
            tokenizer.add_special_tokens([token])
        else:
            tokenizer.add_tokens([token])
        if tokenizer.token_to_id(token.content) != int(index):
            raise ValueError(f"Unexpected Taraneh token ID for {token.content}")
    return tokenizer


def convert(folder: Path) -> None:
    """Build model.bin, config.json, vocabulary.json and tokenizer.json in the install stage."""
    weights = _weights(folder / "model.safetensors")
    tokenizer = _tokenizer(folder)
    generation = _read_json(folder / "generation_config.json")
    # The pinned checkpoint uses the multilingual Whisper Base architecture.
    spec = WhisperSpec(6, 8, 6, 8)
    _weight_and_bias(spec.encoder.conv1, weights, "model.encoder.conv1")
    _weight_and_bias(spec.encoder.conv2, weights, "model.encoder.conv2")
    _stack(spec.encoder, weights, "model.encoder")
    _stack(spec.decoder, weights, "model.decoder", decoder=True)
    spec.decoder.embeddings.weight = weights["model.decoder.embed_tokens.weight"]
    spec.decoder.projection.weight = spec.decoder.embeddings.weight

    size = tokenizer.get_vocab_size()
    spec.register_vocabulary(tokenizer.id_to_token(index) for index in range(size))
    spec.config.alignment_heads = generation["alignment_heads"]
    spec.config.suppress_ids = generation["suppress_tokens"]
    spec.config.suppress_ids_begin = generation["begin_suppress_tokens"]
    spec.config.lang_ids = sorted(generation["lang_to_id"].values())
    spec.validate()
    spec.optimize(quantization="int8")

    with TemporaryDirectory(prefix=".ct2-", dir=folder) as temporary:
        output = Path(temporary)
        spec.save(temporary)
        tokenizer.save(str(output / "tokenizer.json"))
        for name in ("config.json", "vocabulary.json", "tokenizer.json", "model.bin"):
            (output / name).replace(folder / name)


if __name__ == "__main__":
    if len(sys.argv) != 2:
        raise SystemExit("Usage: taraneh.py INSTALL_FOLDER")
    convert(Path(sys.argv[1]))
