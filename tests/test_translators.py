import sys
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT))

from src.worker.translators import m2m_supported, m2m_translate, marian_translate


PACKS = ROOT / "target" / "catalog-check"
ENGLISH = [
    "Hello, how are you?",
    "I forgot my keys at home.",
    "",
    "The train leaves at seven o'clock.",
    "Please close the door.",
]
FRENCH = [
    "Bonjour, comment allez-vous ?",
    "J'ai oublié mes clés à la maison.",
    "",
    "Le train part à sept heures.",
    "Veuillez fermer la porte.",
]


class TranslatorsTest(unittest.TestCase):
    def assert_persian_captions(self, translations):
        self.assertEqual(len(translations), 5)
        self.assertEqual(translations[2], "")
        for index, keyword in ((0, "سلام"), (1, "کلید"), (3, "قطار"), (4, "ببند")):
            self.assertIn(keyword, translations[index].replace("ي", "ی"))

    def test_m2m_language_support(self):
        for language in ("en", "fr", "jv", "jw"):
            self.assertTrue(m2m_supported(language))
        for language in ("yue", "unknown", None):
            self.assertFalse(m2m_supported(language))
        with self.assertRaises(ValueError):
            m2m_translate(PACKS / "m2m", ["你好"], 2, "yue")

    def test_empty_batches_need_no_pack(self):
        missing = PACKS / "unused"
        self.assertEqual(marian_translate(missing, [], 2), [])
        self.assertEqual(m2m_translate(missing, [], 2, "en"), [])
        self.assertEqual(marian_translate(missing, ["  "], 2), [""])
        self.assertEqual(m2m_translate(missing, ["  "], 2, "en"), [""])

    @unittest.skipUnless(
        (PACKS / "marian" / "decoder_with_past_model_quantized.onnx").is_file(),
        "Marian model pack is not installed under target/catalog-check/marian",
    )
    def test_marian_english(self):
        translated = marian_translate(PACKS / "marian", ENGLISH + ["Thank you."], 2)
        self.assert_persian_captions(translated[:-1])
        self.assertNotRegex(translated[-1], r"[\u202a-\u202e\u2066-\u2069]")

    @unittest.skipUnless((PACKS / "marian" / "source.spm").is_file(), "requires Marian")
    def test_marian_translates_beyond_the_first_context_window(self):
        text = "Hello, how are you? " * 30 + "The train leaves at seven o'clock."
        translated, = marian_translate(PACKS / "marian", [text], 2)
        self.assertIn("قطار", translated)

    @unittest.skipUnless(
        (PACKS / "m2m" / "model.bin").is_file(),
        "M2M100 model pack is not installed under target/catalog-check/m2m",
    )
    def test_m2m_direct_translation(self):
        for language, sentences in (("en", ENGLISH), ("fr", FRENCH)):
            with self.subTest(language=language):
                self.assert_persian_captions(
                    m2m_translate(PACKS / "m2m", sentences, 2, language)
                )


if __name__ == "__main__":
    unittest.main()
