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

sys.path.insert(0, str(Path(__file__).parent))
from translators import m2m_supported, m2m_translate, marian_translate


def vosk_words(folder, audio):
    import ctypes as c
    from itertools import chain
    from types import SimpleNamespace

    import av

    dll = c.CDLL(str(folder / "libvosk.dll"))
    ptr = c.c_void_p

    def bind(name, result, *args):
        return c.CFUNCTYPE(result, *args)(("vosk_" + name, dll))

    bind("set_log_level", None, c.c_int)(-1)
    model = bind("model_new", ptr, c.c_char_p)(os.fsencode(folder))
    if not model:
        raise ValueError("Vosk could not load the Persian model")
    recognizer = bind("recognizer_new", ptr, ptr, c.c_float)(model, 16000)
    bind("model_free", None, ptr)(model)
    if not recognizer:
        raise ValueError("Vosk could not create a recognizer")
    try:
        bind("recognizer_set_words", None, ptr, c.c_int)(recognizer, 1)
        accept = bind("recognizer_accept_waveform", c.c_int, ptr, c.c_char_p, c.c_int)
        result = bind("recognizer_result", c.c_char_p, ptr)
        final = bind("recognizer_final_result", c.c_char_p, ptr)

        def words(payload):
            for item in json.loads(payload).get("result", []):
                yield SimpleNamespace(start=item["start"], end=item["end"], word=" " + item["word"])

        resampler = av.AudioResampler(format="s16", layout="mono", rate=16000)
        with av.open(audio, metadata_errors="ignore") as source:
            for frame in chain(source.decode(audio=0), [None]):
                for pcm in resampler.resample(frame):
                    data = pcm.to_ndarray().tobytes()
                    status = accept(recognizer, data, len(data))
                    if status < 0:
                        raise ValueError("Vosk could not decode audio")
                    if status:
                        yield from words(result(recognizer))
        yield from words(final(recognizer))
    finally:
        bind("recognizer_free", None, ptr)(recognizer)


def phrases(timed_words, translating):
    """Give the translator complete sentences before splitting for the small screen."""
    words = []
    for word in timed_words:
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
    if speech == "vosk":
        return "fa", make_cues(vosk_words(root / speech, audio), False)
    model = WhisperModel(str(root / speech), device="cpu", compute_type="int8",
                         cpu_threads=THREADS, local_files_only=True)
    options = dict(word_timestamps=True, beam_size=5, condition_on_previous_text=False,
                   vad_filter=True, vad_parameters=dict(min_silence_duration_ms=450))
    if speech == "taraneh":
        options.update(without_timestamps=True, temperature=0.0)
    segments, info = model.transcribe(audio, language=language, **options)
    if language is None and info.language == "fa" and specialist:
        del segments, model
        gc.collect()
        return transcribe(root, audio, "fa", specialist, translator, None)
    source = info.language
    if source not in ("en", "fa") and (translator in ("argos", "marian", "hplt")
                                       or translator == "m2m" and not m2m_supported(source)):
        segments, _ = model.transcribe(audio, task="translate", language=source, **options)
        source = "en"
    words = (word for segment in segments for word in segment.words or [])
    return source, make_cues(words, source != "fa")


def make_cues(words, translating):
    cues = []
    for group in phrases(words, translating):
        text = "".join(w.word for w in group).strip()
        if not text:
            continue
        start = max(round(group[0].start * 1000), cues[-1]["end"] if cues else 0)
        end = max(round(group[-1].end * 1000), start + 10)
        cues.append(dict(start=start, end=end, text=text))
    return cues


def translate_ct2(folder, engine, texts):
    madlad = engine == "madlad"
    filename = {"madlad": "spiece.model", "argos": "sentencepiece.model",
                "hplt": "model.en-fa.spm"}[engine]
    tokenizer = sentencepiece.SentencePieceProcessor(model_file=str(folder / filename))
    translator = ctranslate2.Translator(str(folder if madlad else folder / "model"),
                                        device="cpu", compute_type="int8", intra_threads=THREADS)
    tokens = []
    for text in texts:
        if madlad:
            tokens.append(tokenizer.encode("<2fa> " + text, out_type=str) + ["</s>"])
        else:
            tokens.append(tokenizer.encode(text, out_type=str))
    results = translator.translate_batch(tokens, beam_size=4, max_batch_size=4,
                                         max_decoding_length=180, replace_unknowns=True)
    return [tokenizer.decode(result.hypotheses[0]) for result in results]


def translate(root, engine, cues, language):
    folder = root / engine
    texts = [cue["text"] for cue in cues]
    if engine == "marian":
        output = marian_translate(folder, texts, THREADS)
    elif engine == "m2m":
        output = m2m_translate(folder, texts, THREADS, language)
    else:
        output = translate_ct2(folder, engine, texts)
    for cue, text in zip(cues, output, strict=True):
        text = text.strip()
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
                                speech, translator, specialist)
    if language != "fa" and cues:
        gc.collect()
        translate(root, translator, cues, language)
        cues = [part for cue in cues for part in split_caption(cue)]
    sys.stdout.buffer.write(json.dumps(cues, ensure_ascii=False).encode("utf-8"))


if __name__ == "__main__":
    # Vosk and SentencePiece on Windows cannot open UTF-8 profile paths.
    audio = os.path.abspath(sys.argv[2])
    os.chdir(sys.argv[1])
    main(Path("."), audio, *sys.argv[3:])
