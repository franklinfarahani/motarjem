"""Offline subtitle translation into Persian."""

import json
from pathlib import Path


_M2M_LANGUAGES = frozenset(
    """
    af am ar ast az ba be bg bn br bs ca ceb cs cy da de el en es et fa ff fi fr
    fy ga gd gl gu ha he hi hr ht hu hy id ig ilo is it ja jv ka kk km kn ko lb
    lg ln lo lt lv mg mk ml mn mr ms my ne nl no ns oc or pa pl ps pt ro ru sd
    si sk sl so sq sr ss su sv sw ta th tl tn tr uk ur uz vi wo xh yi yo zh zu
    """.split()
)
_M2M_LANGUAGE_ALIASES = {"jw": "jv"}
_BIDI_FORMATTING = dict.fromkeys([*range(0x202A, 0x202F), *range(0x2066, 0x206A)])


def m2m_supported(language: str | None) -> bool:
    return _M2M_LANGUAGE_ALIASES.get(language, language) in _M2M_LANGUAGES


def m2m_translate(
    folder: str | Path, texts: list[str], threads: int, language: str
) -> list[str]:
    if not m2m_supported(language):
        raise ValueError(f"M2M100 does not support source language {language!r}")

    translations = [""] * len(texts)
    nonempty = [(index, text) for index, text in enumerate(texts) if text.strip()]
    if not nonempty:
        return translations

    import ctranslate2
    import sentencepiece

    folder = Path(folder)
    tokenizer = sentencepiece.SentencePieceProcessor(
        model_file=str(folder / "sentencepiece.bpe.model")
    )
    translator = ctranslate2.Translator(
        str(folder), device="cpu", compute_type="int8", intra_threads=threads
    )
    code = _M2M_LANGUAGE_ALIASES.get(language, language)
    tokens = [
        [f"__{code}__", *tokenizer.encode(text, out_type=str), "</s>"]
        for _, text in nonempty
    ]
    results = translator.translate_batch(
        tokens,
        target_prefix=[["__fa__"] for _ in tokens],
        beam_size=4,
        max_batch_size=4,
        max_decoding_length=180,
    )
    for (index, _), result in zip(nonempty, results):
        translations[index] = tokenizer.decode(result.hypotheses[0][1:]).strip()
    return translations


def marian_translate(folder: str | Path, texts: list[str], threads: int) -> list[str]:
    if not any(text.strip() for text in texts):
        return [""] * len(texts)

    import numpy as np
    import onnxruntime
    import sentencepiece

    folder = Path(folder)
    config = json.loads((folder / "config.json").read_text(encoding="utf-8"))
    vocab = json.loads((folder / "vocab.json").read_text(encoding="utf-8"))
    pieces = {token_id: piece for piece, token_id in vocab.items()}
    unknown_id = vocab["<unk>"]
    eos = config["eos_token_id"]
    max_length = config["max_position_embeddings"]
    source = sentencepiece.SentencePieceProcessor(model_file=str(folder / "source.spm"))
    target = sentencepiece.SentencePieceProcessor(model_file=str(folder / "target.spm"))

    options = onnxruntime.SessionOptions()
    options.intra_op_num_threads = threads
    encoder, decoder, cached_decoder = (
        onnxruntime.InferenceSession(
            str(folder / f"{graph}_model_quantized.onnx"),
            sess_options=options,
            providers=["CPUExecutionProvider"],
        )
        for graph in ("encoder", "decoder", "decoder_with_past")
    )

    translations = []
    for text in texts:
        if not text.strip():
            translations.append("")
            continue
        chunks = []
        for tokens in _marian_chunks(source.encode(text, out_type=str), max_length - 1):
            source_ids = [vocab.get(piece, unknown_id) for piece in tokens]
            input_ids = np.array([[*source_ids, eos]], dtype=np.int64)
            mask = np.ones_like(input_ids)
            (hidden,) = encoder.run(None, {"input_ids": input_ids, "attention_mask": mask})
            output_ids = _marian_decode(decoder, cached_decoder, hidden, mask, config)
            decoded = target.decode([pieces[token_id] for token_id in output_ids])
            chunks.append(decoded.translate(_BIDI_FORMATTING).strip())
        translations.append(" ".join(chunks))
    return translations


def _marian_chunks(tokens, limit):
    if len(tokens) <= limit:
        yield tokens
        return
    start = 0
    while start < len(tokens):
        end = min(start + limit, len(tokens))
        for i in range(start + 1, end):
            if tokens[i - 1].endswith((".", "!", "?")) and tokens[i].startswith("▁"):
                end = i
                break
        if end < len(tokens) and not tokens[end].startswith("▁"):
            end = next((i for i in range(end, start, -1) if tokens[i].startswith("▁")), end)
        yield tokens[start:end]
        start = end


def _marian_decode(decoder, cached_decoder, hidden, mask, config):
    import numpy as np

    beam_size = 4
    eos = config["eos_token_id"]
    pad = config["pad_token_id"]
    start = config["decoder_start_token_id"]
    max_length = config["max_position_embeddings"]
    initial_names = [output.name for output in decoder.get_outputs()]
    cached_names = [output.name for output in cached_decoder.get_outputs()]
    logits, *values = decoder.run(
        initial_names,
        {
            "input_ids": np.array([[start]], dtype=np.int64),
            "encoder_attention_mask": mask,
            "encoder_hidden_states": hidden,
        },
    )
    # Cached steps return updated self-attention tensors only.
    cache = dict(zip(initial_names[1:], values))
    beams = [[]]
    scores = np.zeros(1, dtype=np.float32)
    finished = []

    for length in range(1, max_length):
        log_probs = logits[:, -1, :]
        log_probs = log_probs - log_probs.max(axis=1, keepdims=True)
        log_probs -= np.log(np.exp(log_probs).sum(axis=1, keepdims=True))
        log_probs[:, pad] = -np.inf
        candidates = scores[:, None] + log_probs
        flat = candidates.ravel()
        count = 2 * beam_size
        top = np.argpartition(flat, -count)[-count:]
        top = top[np.argsort(flat[top])[::-1]]
        parents, tokens, next_beams, next_scores = [], [], [], []

        for rank, index in enumerate(top):
            parent, token = divmod(int(index), candidates.shape[1])
            score = float(flat[index])
            if token == eos:
                if rank < beam_size:
                    finished.append((score / length, beams[parent]))
                continue
            parents.append(parent)
            tokens.append(token)
            next_beams.append([*beams[parent], token])
            next_scores.append(score)
            if len(next_beams) == beam_size:
                break

        finished = sorted(finished, key=lambda item: item[0], reverse=True)[:beam_size]
        # Compare live beams at this length against the completed beams' length-normalized scores.
        if len(finished) == beam_size and next_scores[0] / length <= finished[-1][0]:
            return finished[0][1]
        if length == max_length - 1:
            finished.extend((score / length, beam) for score, beam in zip(next_scores, next_beams))
            return max(finished, key=lambda item: item[0])[1]

        beams = next_beams
        scores = np.asarray(next_scores, dtype=np.float32)
        cache = {name: value[parents] for name, value in cache.items()}
        logits, *values = cached_decoder.run(
            cached_names,
            {
                "input_ids": np.asarray(tokens, dtype=np.int64)[:, None],
                "encoder_attention_mask": mask.repeat(len(beams), axis=0),
                **{
                    name.replace("present.", "past_key_values.", 1): value
                    for name, value in cache.items()
                },
            },
        )
        cache.update(zip(cached_names[1:], values))
