# Motarjem 0.3

A Windows 11 x64 editor for Farsi subtitles, written in Rust with GPUI 0.2.2.

## First use

Launch `Motarjem.exe`. Use **فارسی** in the header for the right-to-left interface, or **English** to switch back. Select the sun for light mode or the moon for dark mode. Motarjem remembers your choice. A Windows contrast theme takes precedence while active. Your exported video keeps its chosen caption colors.

The title bar shows the video filename. Drag it to move the window or double-click to maximize or restore. Use **−** and **+** in the footer to zoom the UI from 80% to 150%. Click the percentage to reset to 100%. The shortcuts are Ctrl+−, Ctrl++ and Ctrl+0. Language, zoom, caption position, font and model choices persist on this PC.

1. Open or drop a video in the editor. If prompted, choose **Download FFmpeg** to enable preview and video export. Motarjem checks for an audio track before offering the model download. You can preview a video without audio. If a file cannot be read, choose **Details** for the technical error or **Choose another video** to continue.
2. Select **Farsi** for Persian speech, **English** for English, or **Auto-detect** for other languages. Choosing Farsi skips the translator download. Check the estimated total on **Download & generate**. Choose **Show download details** to see each missing package and its size. You can cancel downloads. Installed files can take more space.
   To change the defaults, open **Downloads**. The **Models** tab groups speech models and translators and marks the choices for your spoken language. You can also search **Fonts** or **Tools** and filter installed items.
3. Click **Download & generate** or **Generate captions** if everything is installed. Once captions load, the right sidebar appears. Click a nonempty caption in the transcript to see it on the video and enable the sidebar controls. Under **Frame**, choose Fit (blurred background) or Fill (center crop). Choose a **Preset** or adjust the font, size, bold, italic and color under **All captions**. Click a color swatch to use the picker, enter a six-digit hex color such as `#2ED1AC`, or select white, gold or mint. Under **Outline & Box**, choose an outline, a translucent box or neither. You can adjust the shadow independently. Once captions are ready, open **Settings** above the transcript to change the spoken language or models, or to generate captions again.
   Drag a visible caption on the video to move **all captions**. Grabbing a caption pauses playback. Under **Position**, choose top, middle or bottom, or adjust **X** and **Y** in 1% steps. The coordinates measure the caption center from the left (20–80%) and top (15–85%). Choose how text aligns within the wrap area and adjust **Max line width**. Lines narrow near the edges to keep the caption in frame. The reset arrow restores X 50% and Y 75%. Outside Edit mode, it also centers the text and resets the width to 80%. The app saves the X and Y coordinates for future videos.
4. Play, pause, mute and click the timeline to seek. Click a caption once to jump to its start. To seek with the keyboard, tab to **Playback position**. Use the arrow keys to move one second or Home and End to jump to either end. Outside Edit mode, Page Up and Page Down jump to the previous and next caption starts. Double-click a caption or use its **Edit caption** pencil to pause playback and open a right-to-left field next to the video. The pencil appears on the active row, on hover and when you tab to it. The frame updates after you pause typing. Press Enter for a new line. An empty caption hides that line.
   While editing, **Apply** (Ctrl+Enter) keeps the text for this caption and saves the position for all captions. **Cancel** (Esc) restores both. If a caption reaches the frame edge, shorten it or move it and check other long captions before exporting.
5. **Export MP4** burns the captions into a new 1080 × 1920 H.264 video with AAC audio. **Save SRT** writes UTF-8 subtitles. **Persian numerals** converts digits in the transcript, preview and both exports. Turn it off to keep the original digits. The text editor always shows the original digits. SRT cue numbers and timecodes use standard ASCII digits. SRT does not store the video styling or placement. Choose unused filenames. The app asks before closing with unsaved caption edits. A successful MP4 or SRT export clears that warning. Blank lines inside a caption are skipped in SRT because they separate cues.

## App updates

While this repository is private, each tester needs read access and [GitHub CLI](https://cli.github.com/) installed for Windows in its standard location. Run `gh auth login` for github.com once on each PC. The updater uses that session through the CLI. Once releases are public, the same app downloads them without signing in.

The Windows release checks GitHub for updates on startup. Use the circled arrow beside the zoom controls to check again. When highlighted, hover for the version and download size. Click to download, then click again to confirm installation and restart. Export any edits first. Restarting closes the current session. Cancelling the download or closing the app before installing leaves the current version in place.

Keep the portable app in a writable folder. Updates replace the executable and leave the previous version beside it as `Motarjem.exe.previous`. Models, tools and preferences stay in local app data. If a new build fails to open, close Motarjem and restore the previous executable. Local builds without a configured release feed omit the update button.

## Local models

Choose the spoken language first. Pick **Lightweight**, **Balanced**, or **High quality** to see the model names and the remaining download size. The buttons change your selection immediately. Downloads start when you choose **Download & generate**. To mix models, open **Downloads** and choose **Models**. Existing preferences carry over.

| Spoken language | Lightweight | Balanced | High quality |
| --- | --- | --- | --- |
| English | Tiny.en + Argos | Base.en + Marian | Small.en + MADLAD |
| Farsi | Vosk Persian Small | Taraneh Base | Whisper Turbo Persian |
| Auto-detect | Tiny + Argos | Base + M2M100 | Small + MADLAD |

English uses the general choices until you select a separate English model or translator. Selecting an English-only or Farsi-only model in Downloads also selects that spoken language. Auto-detect always starts with a multilingual speech model. Turn off **Persian specialist** to use that model for Farsi too.

Sizes below cover each model download. When Taraneh or HPLT needs the caption tool, Downloads includes the tool in the total. Both models convert to INT8 on this PC during installation. For an offline import, install **Caption engine** from **Tools** first and choose the folder with the original model files. Vosk needs both the [model archive](https://alphacephei.com/vosk/models/vosk-model-small-fa-0.42.zip) and the [Windows x64 wheel](https://pypi.org/project/vosk/0.3.45/#files) in one folder.

| Choice | Download | When to use it |
| --- | ---: | --- |
| [Whisper Tiny](https://huggingface.co/Systran/faster-whisper-tiny) | 78 MB | Smallest multilingual model |
| [Whisper Small](https://huggingface.co/Systran/faster-whisper-small) | 486 MB | Recommended general speech model and language detector |
| [Whisper Base](https://huggingface.co/Systran/faster-whisper-base) | 148 MB | Faster general speech model for smaller PCs |
| [Whisper Tiny.en](https://huggingface.co/Systran/faster-whisper-tiny.en) | 78 MB | Clear English speech on older PCs |
| [Whisper Base.en](https://huggingface.co/Systran/faster-whisper-base.en) | 148 MB | Everyday English narration |
| [Whisper Small.en](https://huggingface.co/Systran/faster-whisper-small.en) | 486 MB | High quality preset for English narration |
| [Vosk Persian Small 0.42](https://alphacephei.com/vosk/models) | 67 MB | Farsi speech without automatic punctuation. Includes the Vosk runtime |
| [Taraneh Base](https://huggingface.co/areffarhadi/Taraneh-WBase) | 292 MB | Smaller Whisper model for Farsi. Check the words at the ends of clips |
| [Whisper Turbo Persian](https://huggingface.co/MohammadBeigi/faster-whisper-large-v3-turbo-persian-int8) | 819 MB | Recommended for spoken Farsi. The Persian specialist switch lets you use the general model instead |
| [Marian EN → FA](https://huggingface.co/omid1989ahmadi/marian-en-fa) | 120 MB | Conversational subtitles through English |
| [HPLT + OPUS](https://huggingface.co/HPLT/translate-en-fa-v2.0-hplt_opus) | 309 MB | General text through English |
| [M2M100 418M](https://huggingface.co/mydubber-org/m2m100-418M-ct2-int8) | 496 MB | Direct translation for supported languages. Other languages go through English |
| [MADLAD-400 3B INT8](https://huggingface.co/Nextcloud-AI/madlad400-3b-mt-ct2-int8) | 2.96 GB | Recommended for translation quality. Translates the detected language directly into Farsi |
| [Argos English to Persian 1.5](https://github.com/argosopentech/argospm-index) | 124 MB | Lower memory use. Other languages go through English |

Auto-detect prepares the general speech model and translator. When it detects Farsi it skips translation and uses the specialist if enabled and installed. The English and Farsi selections force the spoken language. Review translations and names before publishing. The app translates longer phrases for context, so timings for individual lines within a translated phrase are approximate. Mixed languages, background music and unclear speech can reduce accuracy. The player uses the first audio track and a reduced-resolution 24 fps preview. It does not edit timecodes, trim clips, import SRTs or save projects.

The separate caption engine download contains the Rust worker, CTranslate2 4.9.3, ONNX Runtime 1.32.0 and Silero voice detection. It uses CPU INT8 inference and reuses the active models while memory is available. The worker exits after 90 seconds of inactivity. For offline installation, place the matching release’s `caption.zip` beside `Motarjem.exe` before installing the engine. The app reuses FFmpeg and FFprobe on PATH when available. Otherwise download the Windows [FFmpeg essentials build](https://www.gyan.dev/ffmpeg/builds/) from Tools. FFmpeg must support libass and libx264.

The app downloads only requested packages and dependencies. Downloads use Windows curl, with SHA-256 and size checks against embedded manifests. No media or transcript is sent to a service. After setup the selected workflow works offline. Files and preferences live under `%LOCALAPPDATA%\Motarjem\v2`. Remove downloaded items from their tab. **Import folder** copies and verifies matching model files from a folder. For Argos, use **Import file** and choose the `.argosmodel` or `.zip` archive. For an old full bundle, use its models folder for Whisper Small and its models/persian folder for the specialist.

After upgrading, install **Caption engine** from **Downloads → Tools**. If Motarjem recognizes its previous Python runtime, **Old Python runtime → Remove folder** lets you delete that entire runtime folder after confirmation. Your models and preferences stay in place. Keep the old runtime if you still use an older version of Motarjem.

## Fonts and credits

The English and multilingual Whisper weights come from OpenAI via SYSTRAN. Taraneh Base is Aref Farhadipour's adaptation of Whisper Base. Both use the [Whisper MIT license](https://github.com/openai/whisper/blob/main/LICENSE). Vosk Persian Small 0.42 and the Vosk runtime use Apache 2.0. The HPLT project provides the English to Persian model under [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/). Motarjem quantizes Taraneh and HPLT locally. The Marian ONNX export comes from [omid1989ahmadi](https://huggingface.co/omid1989ahmadi/marian-en-fa). MyDubber provides the INT8 conversion of [Meta's M2M100](https://huggingface.co/facebook/m2m100_418M).

[Inter](https://github.com/rsms/inter) ships with the English interface under the SIL Open Font License. Noto Sans Arabic is the default caption font. Download any of the other 55 families individually from the [Google Fonts](https://github.com/google/fonts) catalog. Every row shows «سلام، چطوری؟ — ۱۲۳۴» in that font, even offline and before installation. The app loads these small previews when you open the Fonts tab. Alkalami and Ruwudu use Noto for words containing چ. FFmpeg uses a single outline color, so color and decorative variants can look alike. The transcript and Farsi interface retain Noto for readability.

The Persian speech model uses [Givia's fine-tune](https://huggingface.co/givia/whisper-large-v3-turbo-persian) converted to INT8 by MohammadBeigi under [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/). Weights are unchanged. The MADLAD-400 conversion is by Nextcloud AI. See the linked model cards, bundled Noto license and tool license files for credits.

## Development

Use Rust MSVC (tested on 1.95.0), Visual Studio C++ Build Tools and a Windows SDK. Run the packaging script with PowerShell 7 on Windows x64. It builds a separate `dist/caption.zip` and pins its SHA-256 and size in the desktop build. No speech or translation weights are bundled. A plain Cargo build without a prepared worker supports editing only. After changing worker code, rerun the script before testing the desktop app.

Keep `vcruntime140.dll` beside the portable executable. The engine archive carries its own x64 Visual C++ runtime files for offline use. Packaging copies these files from the Visual Studio installation. Check your license and [Microsoft’s redistribution list](https://learn.microsoft.com/en-us/visualstudio/releases/2022/redistribution#visual-c-runtime-files) before distributing a build. Refresh the packaged DLLs when servicing the runtime.

```text
pwsh -NoProfile -File package.ps1
$env:PATH = "$PWD/target/native/runtime;$env:PATH"
cargo test --release --workspace --locked --manifest-path native/Cargo.toml
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test --release
```

### Source layout

`src/main.rs` starts Studio. `src/lib.rs` exposes the library used by the app, examples and integration tests. For each Rust source directory, start with the matching module file. For example, `src/media.rs` declares the modules in `src/media/`.

| Area | Where to look |
| --- | --- |
| Desktop app | `src/studio.rs` owns session state. `src/studio/` handles downloads, generation, playback, export and update prompts. |
| Caption editing | `src/studio/editor/` contains the draft, text input and placement controls. Timeline rules live in `src/studio/playback/timeline.rs`. |
| Views and Windows | `src/studio/view/` contains setup, preview, transcript and Persian text rendering. `src/studio/windows/` handles accessibility, dialogs, system colors and the title bar. |
| Local packages | `src/library/` contains the model catalog, download planning, transfers and installation. |
| Media | `src/media/` handles video probing, caption generation, playback decoding and subtitle formats. `src/media.rs` shares FFmpeg rendering between preview and export. |
| Caption engine | `native/src/` runs speech and translation. `native/ct2/` bridges CTranslate2, `native/whisper/` handles audio features and alignment, `native/marian/` runs ONNX translation and `native/convert/` converts original checkpoints offline. |
| App updates | `src/update.rs` verifies releases and replaces the executable. |

### Publishing updates

The Windows workflow uses GitHub Actions and publishes releases with the same visibility as the repository. Keep the same Ed25519 private key for every release. Restrict who can push release tags and change the workflow.

1. **Only for a new repository without an existing signing key**, from the repository root in Git Bash, generate a key with Node.js 22 and set the repository secret with the GitHub CLI. Use a private folder you control outside the checkout for the key file and keep a secure backup.

   ```text
   node .github/release.mjs keygen > ../motarjem-signing-key.txt
   gh secret set MOTARJEM_SIGNING_KEY < ../motarjem-signing-key.txt
   ```

   The key is a base64-encoded PKCS#8 Ed25519 private key. Replacing it breaks trust for existing installations.
2. Set the stable version in Cargo.toml, run `cargo check` to refresh Cargo.lock, and commit and push both files with the code. Push a matching tag, for example `git tag v0.3.1` followed by `git push origin v0.3.1`. Ordinary branch pushes do not publish an update.
3. The workflow embeds the repository and public key, tests the app, builds the portable ZIP, signs the version, target, size and SHA-256 digest, and verifies the manifest before publishing. Publish **caption.zip** as a separate asset of the same release. Distribute **Motarjem-windows-x64.zip** for the first installation. Users of older builds need this one manual upgrade.
4. For each later release, increment the version and push its tag. Leave the release assets named `update.json` and `Motarjem.exe`. The app checks the signature and downloads the versioned executable over HTTPS. This signature covers the update mechanism and is separate from Windows Authenticode.

### Test fixtures

Run `cargo test --release --test catalog expanded_catalog -- --ignored --nocapture` to exercise the added models. It uses `target/sample.mp4` for English and `target/مثال فارسی.mp4` for Farsi. It imports original files from `target/catalog-check/<model ID>` when present and downloads missing packages into the test library otherwise. After staging the model packs in `target/test-library`, run `cargo test --release --locked --workspace --manifest-path native/Cargo.toml -- --ignored --test-threads=1` for the translator, conversion and tokenizer checks. Keep `target/native/runtime` on PATH for those tests. The converter comparisons also need the original packs in `target/catalog-check`.

The JSON manifests in `assets/` pin fonts and models. `native/dependencies.json` pins the upstream archives for the C++ headers, native DLLs and voice detector. The build extracts only the required files and notices. Large assets, test downloads and builds are excluded from Git.

After building the release, run `pwsh -NoProfile -File tests/accessibility.ps1` with PowerShell 7.3 or newer to check Windows UI Automation in an isolated profile. The test opens Downloads, switches languages and, with FFmpeg and FFprobe on PATH, checks recovery from an unreadable video. Set `MOTARJEM_SAMPLE` to a local video to include slider and keyboard seeking. With the same sample set, `cargo test --release --locked --bin motarjem render_windows_studio -- --ignored` also runs the sidebar automation checks with a test caption.

Additional ignored tests cover network downloads, native GPUI rendering, playback, font coverage and translation. Run `cargo test --release downloads -- --ignored` first to stage the small test library. Set MOTARJEM_SAMPLE to a speech video with audio for the workflow and timed_preview tests. The Windows UI test cancels a close request with unsaved edits, cancels the native Open video dialog, then reopens it and loads the first frame when MOTARJEM_SAMPLE is set. The catalog integration tests require local fixtures at the paths in tests/catalog.rs. The FFmpeg archive test uses target/ffmpeg.zip.

To refresh the font samples after a catalog change, put the pinned TTFs in `target/fonts/<name>.ttf` and run `cargo run --release --example font_samples` with FFmpeg on PATH. Check the resulting sheet in `assets/font-samples.png` and update the manifest digest in the gallery test.
