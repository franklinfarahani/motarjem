#pragma once
#include "rust/cxx.h"
#include <ctranslate2/models/whisper.h>
#include <ctranslate2/translator.h>

struct Sentence;
struct Tokens;
struct Language;
struct Point;

struct Speech {
  ctranslate2::models::Whisper model;
  std::vector<float> last;
  ctranslate2::StorageView encoded;
  const ctranslate2::StorageView& encode(rust::Slice<const float>, size_t);
  Tokens generate(rust::Slice<const float>, size_t, rust::Slice<const size_t>, size_t);
  Language detect(rust::Slice<const float>, size_t);
  rust::Vec<Point> align(rust::Slice<const float>, size_t, rust::Slice<const size_t>,
                          rust::Slice<const size_t>, size_t);
};
struct Translator {
  ctranslate2::Translator model;
  rust::Vec<Sentence> translate(rust::Slice<const Sentence>, bool, bool);
};
std::unique_ptr<Speech> speech(rust::Str, size_t);
std::unique_ptr<Translator> translator(rust::Str, size_t);
