# Motarjem 0.2

A Windows 11 x64 editor for Farsi subtitles, written in Rust with GPUI 0.2.2.

## First use

Launch `Motarjem.exe`. Use **فارسی** in the header for the right-to-left interface, or **English** to switch back. The custom title bar shows the video filename. Use **−** and **+** in the footer to zoom the UI from 80% to 150%. Click the percentage to reset to 100%. The shortcuts are Ctrl+−, Ctrl++ and Ctrl+0. Language, zoom, caption height, font and model choices persist on this PC.

1. Open **Downloads**. Search **Models**, **Fonts** or **Tools**, filter installed items, and download or select individual choices. Download sizes are estimates for the network transfer. The installed files can take more space.
2. Open or drop a video in the editor. Select **Farsi** for Persian speech, **English** for English, or **Auto-detect** for other languages. Choosing Farsi avoids downloading a translator. The generation button shows the combined size of missing resources. You can cancel downloads.
3. Choose **Fit** for a complete frame over a blurred background or **Fill** for a center crop. Set the font by clicking its name. Choose white or gold text. Use **Top**, **Middle** or **Bottom** under the video, then **↑** and **↓** to fine-tune the vertical position in 5% steps. The percentage measures the center of each caption from the top of the frame. This setting applies to all captions in the preview and MP4.
4. Click **Generate captions**. Play, pause, mute and click the timeline to seek. Selecting a caption jumps to its start. **Edit** pauses playback and opens a right-to-left field next to the video. The frame updates after you pause typing. Press Enter for a new line. Use **Apply** (Ctrl+Enter) to keep the change or **Cancel** (Esc) to discard it. An empty caption hides that line. On smaller screens or at high zoom, **Settings** above the transcript opens the generation options.
5. **Export MP4** burns the captions into a new 1080 × 1920 H.264 video with AAC audio. **Save SRT** writes UTF-8 subtitles. Captions use Persian digits (۰۱۲۳۴۵۶۷۸۹). SRT cue numbers and timecodes use standard ASCII digits. SRT does not store the video styling or placement. Choose unused filenames. The app asks before closing with unsaved caption edits. A successful MP4 or SRT export clears that warning. Blank lines inside a caption are skipped in SRT because they separate cues.

## Local models

| Choice | Download | When to use it |
| --- | ---: | --- |
| [Whisper Small](https://huggingface.co/Systran/faster-whisper-small) | 486 MB | Recommended general speech model and language detector |
| [Whisper Base](https://huggingface.co/Systran/faster-whisper-base) | 148 MB | Faster general speech model for smaller PCs |
| [Whisper Turbo Persian](https://huggingface.co/MohammadBeigi/faster-whisper-large-v3-turbo-persian-int8) | 819 MB | Recommended for spoken Farsi. The Persian specialist switch lets you use the general model instead |
| [MADLAD-400 3B INT8](https://huggingface.co/Nextcloud-AI/madlad400-3b-mt-ct2-int8) | 2.96 GB | Recommended for translation quality. Translates the detected language directly into Farsi |
| [Argos English to Persian 1.5](https://github.com/argosopentech/argospm-index) | 124 MB | Lower memory use. Other languages go through English |

Auto-detect prepares the general speech model and translator. When it detects Farsi it skips translation and uses the specialist if enabled and installed. The English and Farsi selections force the spoken language. Review translations and names before publishing. The app translates longer phrases for context, so timings for individual lines within a translated phrase are approximate. Mixed languages, background music and unclear speech can reduce accuracy. The player uses the first audio track and a reduced-resolution 24 fps preview. It does not edit timecodes, trim clips, import SRTs or save projects.

The inference tool downloads about 108 MB, including embedded CPython 3.12, faster-whisper 1.2.1 and CTranslate2 4.9.3. Models run locally on the CPU with INT8 computation and up to six inference threads. A separate worker exits after each generation. The app reuses FFmpeg and FFprobe on PATH when available. Otherwise download the Windows [FFmpeg essentials build](https://www.gyan.dev/ffmpeg/builds/) from Tools. FFmpeg must support libass and libx264.

The app downloads only requested packages and dependencies. Downloads use Windows curl, with SHA-256 and size checks against embedded manifests. No media or transcript is sent to a service. After setup the selected workflow works offline. Files and preferences live under `%LOCALAPPDATA%\Motarjem\v2`. Remove downloaded items from their tab. **Use existing** copies matching pinned model files from a folder, or the Argos archive, after verification. For an old full bundle, use its models folder for Whisper Small and its models/persian folder for the specialist.

## Fonts and credits

Noto Sans Arabic ships with the app and is the default. Download any of the other 55 families individually from the [Google Fonts](https://github.com/google/fonts) catalog. Every row shows «سلام دنیا» in that font, even offline and before installation. The app loads these small previews when you open the Fonts tab. Alkalami and Ruwudu use Noto for words containing چ. FFmpeg uses a single outline color, so color and decorative variants can look alike. The transcript and Farsi interface retain Noto for readability.

The Persian speech model uses [Givia's fine-tune](https://huggingface.co/givia/whisper-large-v3-turbo-persian) converted to INT8 by MohammadBeigi under [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/). Weights are unchanged. The MADLAD-400 conversion is by Nextcloud AI. See the linked model cards, bundled Noto license and tool license files for credits.

## Development

Use Rust MSVC (tested on 1.95.0), Visual Studio C++ Build Tools and a Windows SDK. The app itself builds without downloading model weights or installing Python. To assemble the small portable folder with the README and Noto license, use the optional packaging script.

```text
cargo build --release --locked
uv run --no-project --python 3.12 setup.py --package
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test --release
```

The three JSON manifests in assets pin fonts, model downloads and Windows CPython wheels. requirements.txt records the locked inference dependencies behind the wheel manifest. Large assets, test downloads and builds are excluded from Git.

Additional ignored tests cover network downloads, native GPUI rendering, playback, font coverage and translation. Run `cargo test --release downloads -- --ignored` first to stage the small test library. Set MOTARJEM_SAMPLE to a speech video with audio for the workflow and timed_preview tests. The Windows UI test cancels a close request with unsaved edits, cancels the native Open video dialog, then reopens it and loads the first frame when MOTARJEM_SAMPLE is set. The catalog integration tests require local fixtures at the paths in tests/catalog.rs. The FFmpeg archive test uses target/ffmpeg.zip.

To refresh the font samples after a catalog change, put the pinned TTFs in `target/fonts/<name>.ttf` and run `cargo run --release --example font_samples` with FFmpeg on PATH. Check the resulting sheet in `assets/font-samples.png` and update the manifest digest in the gallery test.
