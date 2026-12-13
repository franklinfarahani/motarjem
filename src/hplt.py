"""Convert the HPLT English-to-Persian model during installation."""

import sys
from pathlib import Path
from tempfile import TemporaryDirectory

from ctranslate2.converters import MarianConverter
from sentencepiece import SentencePieceProcessor


def convert(folder: Path) -> None:
    """Read the downloaded Marian files and publish an int8 model in folder/model."""
    weights = folder / "model.npz.best-chrf.npz"
    tokenizer = SentencePieceProcessor(model_proto=(folder / "model.en-fa.spm").read_bytes())
    output = folder / "model"
    if all((output / name).is_file() for name in (
        "model.bin", "config.json", "shared_vocabulary.json",
    )):
        return

    with TemporaryDirectory(dir=folder) as temporary:
        stage = Path(temporary)
        vocab = stage / "vocab.yml"
        with vocab.open("w", encoding="utf-8") as stream:
            for token_id in range(tokenizer.get_piece_size()):
                piece = tokenizer.id_to_piece(token_id).replace("'", "''")
                stream.write(f"'{piece}': {token_id}\n")

        converted = stage / "model"
        MarianConverter(str(weights), [str(vocab)]).convert(
            str(converted), quantization="int8"
        )
        converted.rename(output)


if __name__ == "__main__":
    convert(Path(sys.argv[1]))
