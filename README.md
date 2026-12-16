<p align="center">
  <img src="assets/motarjem.svg" width="80" height="80" alt="">
</p>

<h1 align="center">Motarjem</h1>

<p align="center">
  <strong>Farsi subtitles for Windows 11 x64</strong><br>
  Transcribe Persian speech or translate a video into Farsi on your PC.<br>
  Edit captions in sync with the video. Save an SRT or export a vertical MP4.
</p>

<p align="center">
  <a href="https://github.com/franklinfarahani/motarjem/releases/latest/download/Motarjem-windows-x64.zip"><strong>Download for Windows x64</strong></a> ·
  <a href="https://github.com/franklinfarahani/motarjem/releases">Releases</a> ·
  <a href="#first-use">Quick start</a> ·
  <a href="#local-models">Models</a> ·
  <a href="#development">Build</a> ·
  <a href="https://github.com/franklinfarahani/motarjem/blob/main/CONTRIBUTING.md">Contribute</a> ·
  <a href="#فارسی" lang="fa">فارسی</a>
</p>

<p align="center">
  <a href="https://github.com/franklinfarahani/motarjem/actions/workflows/checks.yml"><img src="https://github.com/franklinfarahani/motarjem/actions/workflows/checks.yml/badge.svg?branch=main" alt="Windows checks on main"></a>
  <a href="https://github.com/franklinfarahani/motarjem/releases/latest"><img src="https://img.shields.io/github/v/release/franklinfarahani/motarjem" alt="Latest release"></a>
</p>

<img src="assets/editor.png" width="100%" alt="Motarjem in light and dark mode, showing a gold Farsi caption over the Pillars of Creation, the timed transcript and the Gold Pop preset">

## First use

Your video, audio and transcript stay on your PC. Once you have the tools and models for your language, you can generate captions and export offline.

**Install the portable app.** Extract [Motarjem-windows-x64.zip](https://github.com/franklinfarahani/motarjem/releases/latest/download/Motarjem-windows-x64.zip) to a writable folder. Keep `vcruntime140.dll` beside `Motarjem.exe` and launch the app.

> Caption presets, outline and box controls, and the Persian numerals switch require version 0.5.0 or later. Check the [latest release](https://github.com/franklinfarahani/motarjem/releases/latest) for the current download.

> **Upgrading from v0.3.1?** Update the app, then install **Caption engine** under **Downloads → Tools**. Version 0.4.0 is the first release with the native engine. The updater replaces only the app.

1. **Open a video.** Drop a video into the editor. Choose **Download FFmpeg** if prompted. Motarjem listens to the first audio track.
2. **Choose the spoken language.** Select **Farsi** for Persian speech to skip the translator download. Choose **English** for English narration or **Auto-detect** for other languages. Pick a [quality preset](#local-models).
3. **Generate captions.** Check the total download size. Select **Show download details** for a breakdown. Choose **Download & generate**, or **Generate captions** if everything is installed.
4. **Review the transcript.** Click a line to jump to its start. Double-click to pause and edit right to left. Press **Ctrl+Enter** to apply the change. Drag a caption in the preview to move **all captions**.
5. **Style the captions.** The right sidebar appears when captions load. Click a nonempty line in the transcript to enable the controls. Choose a style under **Presets** or customize it under **All captions**, **Outline & Box** and **Position**.

| Choose | What you get |
| --- | --- |
| **Export MP4** | A 1080 × 1920 H.264 video with burned-in captions and AAC audio. |
| **Save SRT** | A UTF-8 subtitle file with text and timings. The player controls styling and placement. |

The **Persian numerals (۱۲۳)** setting converts digits in the transcript, preview and both exports. Turn it off to keep the original digits. The text editor always shows the original digits.

**Export before closing.** Motarjem doesn’t save projects or reopen SRT files. Choose a new filename for each export. A successful export clears the unsaved edits warning.

<details>
<summary><strong>Keyboard shortcuts and playback</strong></summary>

| Action | Shortcut |
| --- | --- |
| Previous or next caption, outside Edit mode | Page Up / Page Down |
| Seek one second with **Playback position** focused | ← / → |
| Jump to the start or end with **Playback position** focused | Home / End |
| Insert a line break while editing | Enter |
| Apply text and position | Ctrl+Enter |
| Cancel an open caption edit | Esc |
| Zoom out, zoom in or reset the interface | Ctrl+− / Ctrl++ / Ctrl+0 |

The preview plays at reduced resolution and 24 fps. You can edit the text and placement, but you can’t change timecodes or trim clips. Click the timeline to seek or press Tab to focus **Playback position**.

The pencil on a caption opens the same editor as a double-click. Clear the text to hide that caption. **Apply** saves the text for one caption and the position for all of them. **Cancel** restores both. SRT files omit blank lines inside a caption and use ASCII digits for cue numbers and timecodes.

</details>

<details>
<summary><strong>Framing, caption styling and placement</strong></summary>

- **Frame** controls how the video fits the 9:16 canvas. **Fit** keeps the whole picture over a blurred background. **Fill** crops the edges around the center.
- Under **Presets**, choose Classic, Gold Pop, Cinema Box or Minimal.
- **All captions** lets you compare 56 font families using «سلام، چطوری؟ — ۱۲۳۴» even offline. Noto Sans Arabic ships with the app. Download other fonts individually. Adjust the size, bold and italic settings. Pick white, gold or mint, or open the color swatch to choose a color or enter a six-digit hex value such as `#2ED1AC`.
- **Outline & Box** lets you adjust the outline width or the opacity of a background box. Choose **None** to disable both. Adjust **Drop shadow** independently.
- **Position** sets the center of every caption. Dragging pauses playback. Pick top, middle or bottom, or adjust X (20–80% from the left) and Y (15–85% from the top) in 1% steps. Use **Text alignment** and **Max line width** to control wrapping. Lines narrow near the edges to stay in frame. Reset returns to X 50%, Y 75%. Outside Edit mode, reset also centers the text and restores the width to 80%. Motarjem saves the X and Y coordinates for future videos.

If a line reaches the edge, shorten it or move the captions and check other long lines. Alkalami and Ruwudu use Noto for words containing چ. FFmpeg renders a single outline color, so decorative font variants can look similar.

</details>

<details>
<summary><strong>Language, appearance and troubleshooting</strong></summary>

Use **فارسی** or **English** in the header to switch the interface language. The sun and moon switch themes. A Windows contrast theme takes precedence while active. Exported captions keep their chosen colors.

Double-click the title bar to maximize or restore the window. The footer controls scale the interface from 80% to 150%. Click the percentage to reset. Motarjem remembers the theme, language, zoom, caption position, font and models on this PC.

You can preview a silent video, but caption generation needs speech. If the video won't open, check **Details** or select **Choose another video**. To change the spoken language or regenerate captions, open **Settings** above the transcript. Export edits you want to keep before replacing the transcript.

</details>

<div dir="rtl" lang="fa">

## فارسی

[نسخهٔ ویندوز ۶۴ بیتی](https://github.com/franklinfarahani/motarjem/releases/latest/download/Motarjem-windows-x64.zip) را دانلود کنید، همهٔ فایل‌ها را از حالت فشرده خارج کنید و `Motarjem.exe` را اجرا کنید. برای تغییر زبان برنامه، در نوار بالا «فارسی» را انتخاب کنید.

برای استفاده از سبک‌های آماده، تنظیم دورخط و کادر زیرنویس و انتخاب نمایش ارقام فارسی، به نسخهٔ ۰٫۵٫۰ یا جدیدتر نیاز دارید.

ویدیو و متن زیرنویس روی رایانهٔ شما می‌مانند. پس از نصب ابزارها و مدل‌ها می‌توانید بدون اینترنت هم زیرنویس بسازید.

۱. ویدیو را داخل برنامه بکشید. اگر زبان گفتار فارسی است، «فارسی» را انتخاب کنید تا نیازی به دانلود مدل ترجمه نباشد.

۲. کیفیت را انتخاب کنید و روی «دانلود و ساخت زیرنویس» بزنید. اگر مدل‌ها از قبل نصب شده‌اند، «ساخت زیرنویس» را بزنید.

۳. برای ویرایش، روی متن زیرنویس دوبار کلیک کنید و پس از اصلاح متن، «اعمال» را بزنید. با جابه‌جا کردن یک زیرنویس در پیش‌نمایش، جای همهٔ زیرنویس‌ها تغییر می‌کند.

۴. پیش از بستن برنامه، برای ذخیرهٔ ویدیو با زیرنویس چسبیده «خروجی MP4» و برای دریافت فایل جداگانهٔ زیرنویس «ذخیرهٔ SRT» را انتخاب کنید.

طبق [مجوز مترجم](#license) می‌توانید از ویدیوهایی که با این برنامه می‌سازید درآمد کسب کنید، آن‌ها را در دوره‌های پولی به کار ببرید یا به مشتری بفروشید. برای استفاده از محتوای اصلی، مدل‌ها و سایر منابع باید مجوزهای مربوط به آن‌ها را هم رعایت کنید.

</div>

<img src="assets/editor-fa.png" width="100%" alt="نمای فارسی مترجم در حالت روشن و تیره با زیرنویس طلایی روی تصویر ستون‌های آفرینش، متن زمان‌بندی‌شده و تنظیمات زیرنویس">

## Local models

For a first pass at Persian speech, try **Farsi → Balanced**. The Taraneh Base download is 292 MB. **Lightweight** cuts that to 67 MB and leaves out punctuation.

| Spoken language | Lightweight | Balanced | High quality |
| --- | --- | --- | --- |
| Farsi | Vosk Persian Small | Taraneh Base | Whisper Turbo Persian |
| English | Tiny.en + Argos | Base.en + Marian | Small.en + MADLAD |
| Auto-detect | Tiny + Argos | Base + M2M100 | Small + MADLAD |

**Auto-detect** downloads a multilingual speech model and a translator if needed. If it detects Farsi, it skips translation and uses the Persian specialist when installed and enabled.

Motarjem translates whole phrases for context, so the timing of individual lines can be approximate. Check names and line breaks, especially when speakers switch languages or music covers their voices.

<details>
<summary><strong>Speech models, translators and download sizes</strong></summary>

Use **Downloads → Models** to mix models. English uses the general settings until you choose a separate English model or translator. An English-only or Farsi-only speech model also selects that language. Turn off **Persian specialist** to use the general model for Farsi.

These sizes cover the model packages. The app adds any missing tools to the total and counts each dependency once. You can cancel a download. Installed files may take more space.

| Speech model | Download | Best fit |
| --- | ---: | --- |
| [Vosk Persian Small 0.42](https://alphacephei.com/vosk/models) | 67 MB | Farsi without automatic punctuation. Includes the Vosk runtime |
| [Taraneh Base](https://huggingface.co/areffarhadi/Taraneh-WBase) | 292 MB | Farsi on smaller PCs. Check the last words of each clip |
| [Whisper Turbo Persian](https://huggingface.co/MohammadBeigi/faster-whisper-large-v3-turbo-persian-int8) | 819 MB | High quality Farsi transcription |
| [Whisper Tiny.en](https://huggingface.co/Systran/faster-whisper-tiny.en) | 78 MB | Clear English speech on older PCs |
| [Whisper Base.en](https://huggingface.co/Systran/faster-whisper-base.en) | 148 MB | Everyday English narration |
| [Whisper Small.en](https://huggingface.co/Systran/faster-whisper-small.en) | 486 MB | High quality English transcription |
| [Whisper Tiny](https://huggingface.co/Systran/faster-whisper-tiny) | 78 MB | Smallest multilingual download |
| [Whisper Base](https://huggingface.co/Systran/faster-whisper-base) | 148 MB | Multilingual speech on smaller PCs |
| [Whisper Small](https://huggingface.co/Systran/faster-whisper-small) | 486 MB | General speech and language detection |

| Translator | Download | How it translates |
| --- | ---: | --- |
| [Argos English to Persian 1.5](https://github.com/argosopentech/argospm-index) | 124 MB | Through English, with lower memory use |
| [Marian EN → FA](https://huggingface.co/omid1989ahmadi/marian-en-fa) | 120 MB | Conversational subtitles through English |
| [HPLT + OPUS](https://huggingface.co/HPLT/translate-en-fa-v2.0-hplt_opus) | 309 MB | General text through English |
| [M2M100 418M](https://huggingface.co/mydubber-org/m2m100-418M-ct2-int8) | 496 MB | Directly for supported languages, otherwise through English |
| [MADLAD-400 3B INT8](https://huggingface.co/Nextcloud-AI/madlad400-3b-mt-ct2-int8) | 2.96 GB | Directly from the detected language into Farsi |

</details>

### Offline installation

1. **Video tools.** Put FFmpeg and FFprobe on `PATH`. FFmpeg needs libass and libx264. The [Windows essentials build](https://www.gyan.dev/ffmpeg/builds/) is also available under **Downloads → Tools** when online.
2. **Caption engine.** Place the matching `caption.zip` beside `Motarjem.exe` and install **Caption engine** from **Downloads → Tools**. Use both files from the same release or local build. Leave the ZIP intact.
3. **Models.** In **Downloads → Models**, choose **Import folder** for each model, or **Import file** for Argos. Motarjem verifies the files and copies them into its local library.

<details>
<summary><strong>Import formats, storage and upgrades</strong></summary>

| Package | What to select |
| --- | --- |
| Argos | Select the `.argosmodel` or `.zip` archive. |
| Vosk | One folder containing the [model ZIP](https://alphacephei.com/vosk/models/vosk-model-small-fa-0.42.zip) and [Windows x64 wheel](https://pypi.org/project/vosk/0.3.45/#files). |
| Taraneh or HPLT | The original model folder. Install the caption engine first so it can convert the weights to INT8 locally. |
| Previous full bundle | Select `models` for Whisper Small and `models/persian` for the Persian specialist. |

The app stores packages and preferences in `%LOCALAPPDATA%\Motarjem\v2`. Search **Models**, **Fonts** or **Tools** in **Downloads**, filter installed items and remove packages from their tab. Downloads use Windows curl and check file sizes and SHA-256 hashes against the bundled manifests.

When upgrading from a Python-based build, install **Caption engine** first. If Motarjem finds its old runtime, **Old Python runtime → Remove folder** deletes that whole folder after confirmation. Models and preferences stay in place. Keep the runtime if you still use the older app.

</details>

## App updates

Release builds check GitHub at startup. Public releases and caption engine downloads require no sign-in.

<details>
<summary>Using a private release?</summary>

You need repository access. Install [GitHub CLI](https://cli.github.com/) in its default Windows location and run `gh auth login` for github.com on each PC. Motarjem uses that session to download the caption engine and app updates.

</details>

Use the arrow beside the zoom controls to check again. Hover over a highlighted arrow for the version and size. Click to download. **Export your edits** before clicking again to install and restart.

Cancelling the download leaves your current version in place. If an update won't start, close Motarjem and restore `Motarjem.exe.previous` as `Motarjem.exe`. Local builds without a release feed omit the update button.

## Development

Read the [contributor guide](https://github.com/franklinfarahani/motarjem/blob/main/CONTRIBUTING.md) to report a bug, suggest a feature or choose the checks for your change.

Motarjem uses Rust, GPUI 0.2.2 and gpui-component 0.5.1. A separate Rust worker runs speech recognition and translation on the CPU. It keeps active models in memory and exits after 90 seconds of inactivity.

Install Rust MSVC (tested with 1.95.0), Visual Studio C++ Build Tools, a Windows SDK and PowerShell 7. Run these commands from the repository root on Windows x64.

```powershell
pwsh -NoProfile -File package.ps1
.\dist\Motarjem\Motarjem.exe
```

The script downloads pinned native dependencies and cargo-about 0.9.3, generates license notices for each Rust workspace and runs the worker self-test. The desktop build records the engine archive’s size and SHA-256. It produces the portable folder in `dist/Motarjem` and the engine in `dist/caption.zip`. Model weights stay separate. Local builds can install the engine from `target/native/caption.zip`.

**Rerun the packaging script after worker changes.** A desktop-only Cargo build can reuse a stale archive. Without a prepared archive, caption generation is unavailable.

### Source layout

Start at `src/main.rs` for the app or `src/lib.rs` for the library shared with examples and integration tests. The [glossary](https://github.com/franklinfarahani/motarjem/blob/main/GLOSSARY.md) defines cues, drafts and download plans.

| Area | Entry points |
| --- | --- |
| Studio | `src/studio.rs` owns session state. Workflows in `src/studio/` handle generation, playback, downloads and export. |
| Editing | `src/studio/editor/` manages text, drafts and placement. `src/studio/playback/timeline.rs` selects the active cue. |
| Interface | `src/studio/view/` renders the preview, Persian text and transcript. `src/studio/windows/` handles accessibility, dialogs, colors and the title bar. |
| Packages | `src/library/` plans downloads, verifies files and installs models, fonts and tools. |
| Media | `src/media.rs` shares FFmpeg rendering between preview and export. `src/media/` handles probing, decoding, caption generation and subtitle formats. |
| Native worker | `native/src/` runs inference. `native/ct2/` bridges CTranslate2, `native/whisper/` handles audio and alignment, `native/marian/` runs ONNX translation and `native/convert/` converts checkpoints. |
| Updates | `src/update.rs` verifies releases and replaces the executable. |

### Tests

Run both Cargo workspaces after packaging. The worker tests need the native DLLs on `PATH`.

```powershell
cargo fmt --check
cargo fmt --manifest-path native/Cargo.toml --all --check
cargo clippy --release --locked --all-targets -- -D warnings
cargo clippy --release --locked --manifest-path native/Cargo.toml --workspace --all-targets -- -D warnings
cargo test --release --locked

$env:PATH = "$PWD/target/native/runtime;$env:PATH"
cargo test --release --locked --manifest-path native/Cargo.toml --workspace
```

### Test fixtures

<details>
<summary><strong>Playback, native rendering and Windows accessibility</strong></summary>

Set `MOTARJEM_SAMPLE` to the absolute path of a video with speech to exercise loading, playback and seeking. Use PowerShell 7.3 or newer for UI Automation. Put FFmpeg and FFprobe on `PATH` to include unreadable-video recovery.

```powershell
$env:MOTARJEM_SAMPLE = (Resolve-Path .\target\sample.mp4).Path
cargo test --release --locked --bin motarjem render_windows_studio -- --ignored
cargo build --release --locked
pwsh -NoProfile -File tests/accessibility.ps1
```

The rendering test checks unsaved edits and native file dialogs. With the sample set, it also runs sidebar automation with a test caption. The accessibility script uses an isolated profile. Check English and right-to-left Farsi, and compare the preview with the exported video after styling changes.

</details>

<details>
<summary><strong>Model downloads, offline conversion and long Farsi audio</strong></summary>

- **Playback and translation.** Run `cargo test --release --locked downloads -- --ignored` to populate a small library in `target/test-library`. Set `MOTARJEM_SAMPLE` for the `workflow` and `timed_preview` tests. The FFmpeg archive test reads `target/ffmpeg.zip`.
- **Catalog.** Supply English speech in `target/sample.mp4` and Farsi in `target/مثال فارسی.mp4`. The expanded catalog test uses original packs from `target/catalog-check/<model ID>` when available and downloads missing packages into a separate library.
- **Worker.** Stage all preset models and converted references in `target/test-library`, original Taraneh and HPLT packs in `target/catalog-check`, and a 41-second repeated Farsi clip in `target/catalog-check/long-fa.wav`. The preset assertions expect «سلام» for the English clip and «رنگین» for Farsi. Keep the native runtime on `PATH`.

```powershell
cargo test --release --locked --test catalog expanded_catalog -- --ignored --nocapture
cargo test --release --locked --test native_worker -- --ignored --test-threads=1
cargo test --release --locked --manifest-path native/Cargo.toml --workspace -- --ignored --test-threads=1
```

See `tests/catalog.rs` and `tests/native_worker.rs` for the full fixture list.

</details>

<details>
<summary><strong>Offline font samples</strong></summary>

The manifests in `assets/` pin the fonts and model files. To refresh the font gallery, place the pinned files in `target/fonts/<name>.ttf` and run `cargo run --release --example font_samples` with FFmpeg on `PATH`. Inspect `assets/font-samples.png` and update the manifest digest in the gallery test.

</details>

### Publishing updates

<details>
<summary><strong>Release tags, signing and distribution</strong></summary>

The [Windows release workflow](https://github.com/franklinfarahani/motarjem/blob/main/.github/workflows/release.yml) publishes releases with the repository's visibility. Keep the same Ed25519 key across releases. Replacing it breaks trust for existing installations.

The [main branch ruleset](https://github.com/franklinfarahani/motarjem/blob/main/.github/rulesets/main.json) requires a pull request, resolved conversations and a passing `windows` check against the latest `main`. It blocks force pushes and deletion. A solo maintainer can merge without a second reviewer.

GitHub does not activate rulesets from committed files. If your repository supports rulesets and has no equivalent rule, run this once from the repository root with GitHub CLI as a repository administrator.

```bash
gh api --method POST 'repos/{owner}/{repo}/rulesets' --input .github/rulesets/main.json
```

Restrict who can create or change `v*` tags and edit release workflows. Enable private vulnerability reporting and verify the link in [SECURITY.md](https://github.com/franklinfarahani/motarjem/blob/main/SECURITY.md).

**Only for a new repository without a signing key**, use Node.js 22 and GitHub CLI in Git Bash from the repository root. Store the base64-encoded PKCS#8 key in a private folder outside the checkout and keep a secure backup.

```bash
node .github/release.mjs keygen > ../motarjem-signing-key.txt
gh secret set MOTARJEM_SIGNING_KEY < ../motarjem-signing-key.txt
```

1. Set a new stable version in `Cargo.toml`. Run `cargo check` to refresh `Cargo.lock`. Update `.github/release-notes.md` and include all three files in the release change.
2. Wait for **Windows checks** on `main` to pass. Push a matching tag at the tip of `main`, for example `git tag v0.5.0` followed by `git push origin v0.5.0`. Ordinary branch pushes do not publish releases.
3. The workflow embeds the repository and public key, tests both workspaces, signs the version, target, size and SHA-256 digest, then verifies the manifest with the client. This signature is separate from Windows Authenticode.
4. Verify all four assets. First installations use `Motarjem-windows-x64.zip`. The engine ships separately as `caption.zip`. The updater needs `update.json` and `Motarjem.exe`. Builds that predate the updater need a manual upgrade.

Packaging copies the Visual C++ runtime from Visual Studio into the portable folder and engine archive. Refresh the DLLs when servicing the runtime. Check your license and [Microsoft’s redistribution list](https://learn.microsoft.com/en-us/visualstudio/releases/2022/redistribution#visual-c-runtime-files) before distributing a build.

</details>

## License

**You can use videos you make with Motarjem commercially.** You can monetize them on YouTube, include them in paid courses or sell finished videos to clients. Make sure you have the rights to your source material and follow the terms of any third-party models and assets you use.

Motarjem's own code is source-available under the [Apache License 2.0 with Commons Clause 1.0](https://github.com/franklinfarahani/motarjem/blob/main/LICENSE). You can use it at work, modify it and share free forks. Keep the license, including the Commons Clause, and mark files you change.

The Commons Clause prohibits selling Motarjem or charging for a product or service whose value comes entirely or substantially from Motarjem's functionality. Paid access to a hosted copy is one example. See the [Commons Clause FAQ](https://commonsclause.com/).

Third-party code, fonts, models and artwork retain their own terms. Each package includes its own notices. To read the licenses in a standalone or updated executable, run `.\Motarjem.exe --licenses | Out-Host` in PowerShell. To report a security issue, see [SECURITY.md](https://github.com/franklinfarahani/motarjem/blob/main/SECURITY.md).

## Fonts and credits

<details>
<summary><strong>Typefaces, models and native dependencies</strong></summary>

**Icons.** GPUI Component Assets embeds [Lucide icons](https://lucide.dev/license), including icons derived from Feather. The portable folder includes both notices in `Lucide-LICENSE.txt`.

**Typefaces.** [Inter](https://github.com/rsms/inter) ships with the English interface under the SIL Open Font License. Noto Sans Arabic is the default caption font and stays in use for the transcript and Farsi interface. The other 55 families come from [Google Fonts](https://github.com/google/fonts). The portable folder includes both bundled font licenses.

**Speech.** OpenAI's English and multilingual Whisper weights come through SYSTRAN. Aref Farhadipour adapted Whisper Base for Taraneh. Both use the [Whisper MIT license](https://github.com/openai/whisper/blob/main/LICENSE). MohammadBeigi converted [Givia's Persian fine-tune](https://huggingface.co/givia/whisper-large-v3-turbo-persian) to INT8 under [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/). Motarjem uses those weights unchanged. Vosk Persian Small 0.42 and its runtime use Apache 2.0.

**Translation.** HPLT provides its English to Persian model under [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/). Motarjem quantizes HPLT and Taraneh locally. The Marian ONNX export comes from omid1989ahmadi. MyDubber converted [Meta's M2M100](https://huggingface.co/facebook/m2m100_418M) to INT8. Nextcloud AI converted MADLAD-400. See the model cards under [Local models](#local-models) for details.

**Caption engine.** The worker uses CTranslate2 4.9.3, ONNX Runtime 1.32.0 and [Silero voice detection](https://github.com/snakers4/silero-vad). The unmodified OpenMP runtime comes from [Intel's Windows redistribution package](https://www.nuget.org/packages/intelopenmp.redist.win/2025.3.0.640), copyright Intel Corporation. See `Intel-license.txt` and `Intel-third-party-programs.txt` in the engine archive. `native/dependencies.json` pins the upstream archives.

</details>

[Pillars of Creation](https://science.nasa.gov/asset/webb/pillars-of-creation-nircam-image/) by NASA, ESA, CSA and STScI. Image processing by Joseph DePasquale, Anton Koekemoer and Alyssa Pagan.
