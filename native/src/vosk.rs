use anyhow::{Context, Result, ensure};
use libloading::os::windows::{
    LOAD_LIBRARY_SEARCH_DEFAULT_DIRS, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR, Library,
};
use motarjem_whisper::Word;
use serde::Deserialize;
use std::{
    ffi::{CStr, c_char, c_void},
    io::Read,
    path::Path,
};

type Handle = *mut c_void;
type Free = unsafe extern "C" fn(Handle);
type ReadResult = unsafe extern "C" fn(Handle) -> *const c_char;
struct Owned(Handle, Free);
impl Drop for Owned {
    fn drop(&mut self) {
        unsafe { (self.1)(self.0) }
    }
}

pub struct Vosk {
    // Drop the model before unloading its destructor.
    model: Owned,
    dll: Library,
}

impl Vosk {
    pub fn load() -> Result<Self> {
        let file = Path::new("vosk/libvosk.dll").canonicalize()?;
        // Vosk ships a C ABI. Resolve only symbols from the verified model directory.
        unsafe {
            let dll = Library::load_with_flags(
                file,
                LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_DEFAULT_DIRS,
            )?;
            dll.get::<unsafe extern "C" fn(i32)>(b"vosk_set_log_level")?(-1);
            let free = *dll.get::<Free>(b"vosk_model_free")?;
            let model = dll
                .get::<unsafe extern "C" fn(*const c_char) -> Handle>(b"vosk_model_new")?(
                c"vosk".as_ptr(),
            );
            ensure!(!model.is_null(), "Cannot load Vosk");
            Ok(Self {
                model: Owned(model, free),
                dll,
            })
        }
    }

    pub fn words(&self, mut pcm: impl Read) -> Result<Vec<Word>> {
        let mut words = Vec::new();
        // The model outlives the recognizer. Copy each JSON result before the next API call.
        unsafe {
            let free = *self.dll.get::<Free>(b"vosk_recognizer_free")?;
            let rec = self
                .dll
                .get::<unsafe extern "C" fn(Handle, f32) -> Handle>(b"vosk_recognizer_new")?(
                self.model.0,
                16000.,
            );
            ensure!(!rec.is_null(), "Cannot create Vosk recognizer");
            let rec = Owned(rec, free);
            self.dll
                .get::<unsafe extern "C" fn(Handle, i32)>(b"vosk_recognizer_set_words")?(
                rec.0, 1
            );
            let accept = self
                .dll
                .get::<unsafe extern "C" fn(Handle, *const u8, i32) -> i32>(
                    b"vosk_recognizer_accept_waveform",
                )?;
            let partial = self.dll.get::<ReadResult>(b"vosk_recognizer_result")?;
            let last = self
                .dll
                .get::<ReadResult>(b"vosk_recognizer_final_result")?;
            let mut collect = |ptr: *const c_char| -> Result<()> {
                #[derive(Deserialize)]
                struct Item {
                    word: String,
                    start: f64,
                    end: f64,
                }
                #[derive(Deserialize)]
                struct Output {
                    #[serde(default)]
                    result: Vec<Item>,
                }
                ensure!(!ptr.is_null(), "Empty Vosk result");
                let output: Output = serde_json::from_slice(CStr::from_ptr(ptr).to_bytes())
                    .context("Invalid Vosk result")?;
                words.extend(output.result.into_iter().map(|i| Word {
                    start: i.start,
                    end: i.end,
                    text: format!(" {}", i.word),
                }));
                Ok(())
            };
            let mut chunk = Vec::with_capacity(8000);
            loop {
                chunk.clear();
                let n = pcm.by_ref().take(8000).read_to_end(&mut chunk)?;
                if n == 0 {
                    break;
                }
                ensure!(n % 2 == 0, "Incomplete PCM sample");
                let status = accept(rec.0, chunk.as_ptr(), chunk.len() as i32);
                ensure!(status >= 0, "Vosk audio decoding failed");
                if status > 0 {
                    collect(partial(rec.0))?;
                }
            }
            collect(last(rec.0))?;
        }
        Ok(words)
    }
}
