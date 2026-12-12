"""Local CTranslate2 worker. Only the chosen model is resident at each stage."""
import gc
import json
import os
import sys
from pathlib import Path

os.environ["HF_HUB_OFFLINE"] = "1"
THREADS = min(6, os.cpu_count() or 2)
os.environ["OMP_NUM_THREADS"] = str(THREADS)

import ctranslate2
import sentencepiece
from faster_whisper import WhisperModel


def phrases(segments, translating):
    """Give the translator complete sentences before splitting for the small screen."""
    words = []
    for segment in segments:
        for word in segment.words or []:
            if words and (word.start - words[-1].end > 0.65
                          or word.end - words[0].start > (12 if translating else 5)
                          or sum(len(w.word) for w in words) + len(word.word) > (170 if translating else 48)):
                yield words
                words = []
            words.append(word)
            if word.word.rstrip().endswith((".", "!", "?", "؟", "؛")):
                yield words
                words = []
    if words:
        yield words


def transcribe(root, audio, language, speech, translator, specialist):
    folder = "persian" if language == "fa" and specialist else speech
    model = WhisperModel(str(root / folder), device="cpu", compute_type="int8",
                         cpu_threads=THREADS, local_files_only=True)
    options = dict(word_timestamps=True, beam_size=5, condition_on_previous_text=False,
                   vad_filter=True, vad_parameters=dict(min_silence_duration_ms=450))
    segments, info = model.transcribe(audio, language=language, **options)
    if language is None and info.language == "fa" and specialist:
        del segments, model
        gc.collect()
        return transcribe(root, audio, "fa", speech, translator, True)
    if info.language not in ("en", "fa") and translator == "argos":
        # Only the English-specific translator needs a pivot language.
        segments, _ = model.transcribe(audio, task="translate", language=info.language, **options)

    cues = []
    for group in phrases(segments, info.language != "fa"):
        text = "".join(w.word for w in group).strip()
        if not text:
            continue
        start = max(round(group[0].start * 1000), cues[-1]["end"] if cues else 0)
        end = max(round(group[-1].end * 1000), start + 10)
        cues.append(dict(start=start, end=end, text=text))
    return info.language, cues


def translate(root, engine, cues):
    folder = root / engine
    madlad = engine == "madlad"
    tokenizer = sentencepiece.SentencePieceProcessor(
        model_file=str(folder / ("spiece.model" if madlad else "sentencepiece.model")))
    translator = ctranslate2.Translator(str(folder if madlad else folder / "model"),
                                        device="cpu", compute_type="int8", intra_threads=THREADS)
    tokens = []
    for cue in cues:
        if madlad:
            tokens.append(tokenizer.encode("<2fa> " + cue["text"], out_type=str) + ["</s>"])
        else:
            tokens.append(tokenizer.encode(cue["text"], out_type=str))
    results = translator.translate_batch(tokens, beam_size=4, max_batch_size=4,
                                         max_decoding_length=180, replace_unknowns=True)
    for cue, result in zip(cues, results):
        text = tokenizer.decode(result.hypotheses[0]).strip()
        if not text:
            raise ValueError("Translation produced an empty caption")
        cue["text"] = text


def split_caption(cue):
    """Fit translated text to cue time, keeping punctuation with its clause."""
    text = cue["text"]
    duration = cue["end"] - cue["start"]
    if len(text) <= 48 or duration < 1200:
        yield cue
        return
    groups = []
    current = ""
    for word in text.split():
        if current and (len(current) + len(word) >= 48 or
                        (len(current) >= 22 and current.endswith(("،", "؛", ".", "؟")))):
            groups.append(current)
            current = ""
        current = (current + " " + word).strip()
    if groups and len(current) < 9:
        groups[-1] += " " + current
    else:
        groups.append(current)
    total = sum(map(len, groups))
    start, count = cue["start"], 0
    for line in groups:
        count += len(line)
        end = cue["start"] + round(duration * count / total)
        yield dict(start=start, end=end, text=line)
        start = end


def main(root, audio, mode, speech, translator, specialist):
    language, cues = transcribe(root, audio, None if mode == "auto" else mode,
                                speech, translator, specialist == "yes")
    if language != "fa" and cues:
        gc.collect()
        translate(root, translator, cues)
        cues = [part for cue in cues for part in split_caption(cue)]
    sys.stdout.buffer.write(json.dumps(cues, ensure_ascii=False).encode("utf-8"))


if __name__ == "__main__":
    main(Path(sys.argv[1]), *sys.argv[2:])
