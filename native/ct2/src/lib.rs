#[cxx::bridge]
mod ffi {
    struct Sentence {
        pieces: Vec<String>,
    }
    struct Tokens {
        ids: Vec<usize>,
        silence: f32,
        avg_logprob: f32,
    }
    struct Language {
        code: String,
        probability: f32,
    }
    struct Point {
        token: usize,
        frame: usize,
    }

    unsafe extern "C++" {
        include!("bridge.h");
        type Speech;
        type Translator;
        fn speech(path: &str, threads: usize) -> Result<UniquePtr<Speech>>;
        fn translator(path: &str, threads: usize) -> Result<UniquePtr<Translator>>;
        fn generate(
            self: Pin<&mut Speech>,
            mel: &[f32],
            bins: usize,
            prompt: &[usize],
            beam: usize,
        ) -> Result<Tokens>;
        fn detect(self: Pin<&mut Speech>, mel: &[f32], bins: usize) -> Result<Language>;
        fn align(
            self: Pin<&mut Speech>,
            mel: &[f32],
            bins: usize,
            start: &[usize],
            tokens: &[usize],
            frames: usize,
        ) -> Result<Vec<Point>>;
        fn translate(
            self: Pin<&mut Translator>,
            source: &[Sentence],
            m2m: bool,
            replace: bool,
        ) -> Result<Vec<Sentence>>;
    }
}
pub use cxx::UniquePtr;
pub use ffi::*;
