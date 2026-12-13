#include "motarjem_ct2/src/lib.rs.h"
namespace ct = ctranslate2;

std::unique_ptr<Speech> speech(rust::Str path, size_t threads) {
  return std::unique_ptr<Speech>(new Speech{
    {std::string(path), ct::Device::CPU, ct::ComputeType::INT8, {0}, false, {threads}}, {}, {}});
}
std::unique_ptr<Translator> translator(rust::Str path, size_t threads) {
  return std::unique_ptr<Translator>(new Translator{
    {std::string(path), ct::Device::CPU, ct::ComputeType::INT8, {0}, false, {threads}}});
}

// Reuse encoder output for language detection, decoding and alignment of the same window.
const ct::StorageView& Speech::encode(rust::Slice<const float> mel, size_t bins) {
  if (bins != model.n_mels() || !bins || !mel.size() || mel.size() % bins)
    throw std::invalid_argument("Invalid Whisper feature shape");
  if (last.size() != mel.size() || !std::equal(last.begin(), last.end(), mel.begin())) {
    std::vector<float> data(mel.begin(), mel.end());
    ct::StorageView features({1, ct::dim_t(bins), ct::dim_t(data.size()/bins)}, data.data());
    encoded = model.encode(features, false).get();
    last.swap(data);
  }
  return encoded;
}

Language Speech::detect(rust::Slice<const float> mel, size_t bins) {
  auto best = model.detect_language(encode(mel, bins)).at(0).get().at(0);
  // CTranslate2 reports a special token such as <|fa|>.
  auto code = best.first;
  if (code.size() > 4 && code.substr(0, 2) == "<|") code = code.substr(2, code.size()-4);
  return {rust::String(code), best.second};
}

Tokens Speech::generate(rust::Slice<const float> mel, size_t bins,
                        rust::Slice<const size_t> prompt, size_t beam) {
  ct::models::WhisperOptions opts;
  opts.beam_size = beam;
  opts.return_scores = true;
  opts.return_no_speech_prob = true;
  std::vector<std::vector<size_t>> batch = {std::vector<size_t>(prompt.begin(), prompt.end())};
  auto out = model.generate(encode(mel, bins), std::move(batch), opts).at(0).get();
  Tokens result;
  result.silence = out.no_speech_prob;
  const auto& sequence = out.sequences_ids.at(0);
  const auto sequence_length = sequence.size();
  // Match faster-whisper: CTranslate2 scores include the length penalty. Its
  // default length_penalty is 1, so undo it before dividing by (seq_len + 1).
  result.avg_logprob = out.scores.at(0) * static_cast<float>(sequence_length)
      / static_cast<float>(sequence_length + 1);
  for (auto id : sequence) result.ids.push_back(id);
  return result;
}

rust::Vec<Point> Speech::align(rust::Slice<const float> mel, size_t bins,
                              rust::Slice<const size_t> start, rust::Slice<const size_t> tokens,
                              size_t frames) {
  auto result = model.align(encode(mel, bins), {start.begin(), start.end()},
      {std::vector<size_t>(tokens.begin(), tokens.end())}, {frames}, 7).at(0).get();
  rust::Vec<Point> path;
  for (auto [i, j] : result.alignments) path.push_back(Point{size_t(i), size_t(j)});
  return path;
}

rust::Vec<Sentence> Translator::translate(rust::Slice<const Sentence> source, bool m2m, bool replace) {
  std::vector<std::vector<std::string>> batch, prefix;
  for (const auto& line : source) {
    auto& pieces = batch.emplace_back();
    for (const auto& token : line.pieces) pieces.emplace_back(std::string(token));
    if (m2m) prefix.push_back({"__fa__"});
  }
  ct::TranslationOptions opts;
  opts.beam_size = 4;
  opts.max_decoding_length = 180;
  opts.replace_unknowns = replace;
  auto results = m2m ? model.translate_batch(batch, prefix, opts, 4)
                     : model.translate_batch(batch, opts, 4);
  rust::Vec<Sentence> translated;
  for (const auto& result : results) {
    Sentence line;
    for (const auto& piece : result.output()) line.pieces.push_back(rust::String(piece));
    translated.push_back(std::move(line));
  }
  return translated;
}
