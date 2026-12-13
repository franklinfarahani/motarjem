# Motarjem 0.3

A Windows 11 x64 editor for Farsi subtitles, written in Rust with GPUI 0.2.2.

## First use

Launch `Motarjem.exe`. Use **فارسی** in the header for the right-to-left interface, or **English** to switch back. The title bar shows the video filename. Drag it to move the window or double-click to maximize or restore. Use **−** and **+** in the footer to zoom the UI from 80% to 150%. Click the percentage to reset to 100%. The shortcuts are Ctrl+−, Ctrl++ and Ctrl+0. Language, zoom, caption position, font and model choices persist on this PC. The editor follows Windows contrast themes. Your exported video keeps its chosen caption colors.

1. Open or drop a video in the editor. If prompted, choose **Download FFmpeg** to enable preview and video export. Motarjem checks for an audio track before offering the model download. You can preview a video without audio. If a file cannot be read, choose **Details** for the technical error or **Choose another video** to continue.
2. Select **Farsi** for Persian speech, **English** for English, or **Auto-detect** for other languages. Choosing Farsi skips the translator download. Check the estimated total on **Download & generate**. Choose **Show download details** to see each missing package and its size. You can cancel downloads. Installed files can take more space.
   To change the defaults, open **Downloads**. The **Models** tab groups speech models and translators and marks the choices for your spoken language. You can also search **Fonts** or **Tools** and filter installed items.
3. Click **Style** beside the playback controls to show or hide the styling tools. Use **Frame** for Fit (blurred background) or Fill (center crop). Click a color swatch for white or gold. Hover over an icon for its name. Click the font name to compare Persian samples in **Installed fonts** and **Available fonts**. Once captions are ready, open **Settings** above the transcript to change the font, spoken language or models, or to generate captions again.
   Drag a visible caption on the video to move **all captions**. Grabbing a caption pauses playback. Under **All captions**, choose top, middle or bottom, or adjust **X** and **Y** in 1% steps. The coordinates measure the caption center from the left (20–80%) and top (15–85%). The reset arrow restores X 50% and Y 75%. Outside Edit mode, the app saves the position immediately and reuses it for future videos.
4. Click **Download & generate** or **Generate captions** if everything is installed. Play, pause, mute and click the timeline to seek. Click a caption once to jump to its start. To seek with the keyboard, tab to **Playback position**. Use the arrow keys to move one second or Home and End to jump to either end. Outside Edit mode, Page Up and Page Down jump to the previous and next caption starts. Double-click a caption or use its **Edit caption** pencil to pause playback and open a right-to-left field next to the video. The pencil appears on the active row, on hover and when you tab to it. The frame updates after you pause typing. Press Enter for a new line. An empty caption hides that line.
   While editing, **Apply** (Ctrl+Enter) keeps the text for this caption and saves the position for all captions. **Cancel** (Esc) restores both. If a caption reaches the frame edge, shorten it or move it and check other long captions before exporting. Use **Expand preview** beside the playback controls for a larger view. **Back to editor** or Esc returns to the transcript or open draft. Pressing Esc again in the editor cancels that draft.
5. **Export MP4** burns the captions into a new 1080 × 1920 H.264 video with AAC audio. **Save SRT** writes UTF-8 subtitles. Captions use Persian digits (۰۱۲۳۴۵۶۷۸۹). SRT cue numbers and timecodes use standard ASCII digits. SRT does not store the video styling or placement. Choose unused filenames. The app asks before closing with unsaved caption edits. A successful MP4 or SRT export clears that warning. Blank lines inside a caption are skipped in SRT because they separate cues.

## App updates

While this repository is private, each tester needs read access and [GitHub CLI](https://cli.github.com/) installed for Windows in its standard location. Run `gh auth login` for github.com once on each PC. The updater uses that session through the CLI. Once releases are public, the same app downloads them without signing in.

The Windows release checks GitHub for updates on startup. Use the circled arrow beside the zoom controls to check again. When highlighted, hover for the version and download size. Click to download, then click again to confirm installation and restart. Export any edits first. Restarting closes the current session. Cancelling the download or closing the app before installing leaves the current version in place.

Keep the portable app in a writable folder. Updates replace the executable and leave the previous version beside it as `Motarjem.exe.previous`. Models, tools and preferences stay in local app data. If a new build fails to open, close Motarjem and restore the previous executable. Local builds without a configured release feed omit the update button.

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

The app downloads only requested packages and dependencies. Downloads use Windows curl, with SHA-256 and size checks against embedded manifests. No media or transcript is sent to a service. After setup the selected workflow works offline. Files and preferences live under `%LOCALAPPDATA%\Motarjem\v2`. Remove downloaded items from their tab. **Import folder** copies and verifies matching model files from a folder. For Argos, use **Import file** and choose the `.argosmodel` or `.zip` archive. For an old full bundle, use its models folder for Whisper Small and its models/persian folder for the specialist.

## Fonts and credits

[Inter](https://github.com/rsms/inter) ships with the English interface under the SIL Open Font License. Noto Sans Arabic is the default caption font. Download any of the other 55 families individually from the [Google Fonts](https://github.com/google/fonts) catalog. Every row shows «سلام دنیا» in that font, even offline and before installation. The app loads these small previews when you open the Fonts tab. Alkalami and Ruwudu use Noto for words containing چ. FFmpeg uses a single outline color, so color and decorative variants can look alike. The transcript and Farsi interface retain Noto for readability.

The Persian speech model uses [Givia's fine-tune](https://huggingface.co/givia/whisper-large-v3-turbo-persian) converted to INT8 by MohammadBeigi under [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/). Weights are unchanged. The MADLAD-400 conversion is by Nextcloud AI. See the linked model cards, bundled Noto license and tool license files for credits.

## Development

Use Rust MSVC (tested on 1.95.0), Visual Studio C++ Build Tools and a Windows SDK. The app itself builds without downloading model weights or installing Python. To assemble the small portable folder with the README and both font licenses, use the optional packaging script.

```text
cargo build --release --locked
uv run --no-project --python 3.12 setup.py --package
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test --release
```

### Publishing updates

The Windows workflow uses GitHub Actions and publishes releases with the same visibility as the repository. Keep the same Ed25519 private key for every release. Restrict who can push release tags and change the workflow.

1. **Only for a new repository without an existing signing key**, from the repository root in Git Bash, generate a key with Node.js 22 and set the repository secret with the GitHub CLI. Use a private folder you control outside the checkout for the key file and keep a secure backup.

   ```text
   node .github/release.mjs keygen > ../motarjem-signing-key.txt
   gh secret set MOTARJEM_SIGNING_KEY < ../motarjem-signing-key.txt
   ```

   The key is a base64-encoded PKCS#8 Ed25519 private key. Replacing it breaks trust for existing installations.
2. Set the stable version in Cargo.toml, run `cargo check` to refresh Cargo.lock, and commit and push both files with the code. Push a matching tag, for example `git tag v0.3.1` followed by `git push origin v0.3.1`. Ordinary branch pushes do not publish an update.
3. The workflow embeds the repository and public key, tests the app, builds the portable ZIP, signs the version, target, size and SHA-256 digest, and verifies the manifest before publishing. Distribute **Motarjem-windows-x64.zip** for the first installation. Users of older builds need this one manual upgrade.
4. For each later release, increment the version and push its tag. Leave the release assets named `update.json` and `Motarjem.exe`. The app checks the signature and downloads the versioned executable over HTTPS. This signature covers the update mechanism and is separate from Windows Authenticode.

### Test fixtures

The three JSON manifests in assets pin fonts, model downloads and Windows CPython wheels. requirements.txt records the locked inference dependencies behind the wheel manifest. Large assets, test downloads and builds are excluded from Git.

After building the release, run `pwsh -NoProfile -File tests/accessibility.ps1` with PowerShell 7.3 or newer to check Windows UI Automation in an isolated profile. The test opens Downloads, switches languages and, with FFmpeg and FFprobe on PATH, checks recovery from an unreadable video. Set `MOTARJEM_SAMPLE` to a local video to include slider and keyboard seeking.

Additional ignored tests cover network downloads, native GPUI rendering, playback, font coverage and translation. Run `cargo test --release downloads -- --ignored` first to stage the small test library. Set MOTARJEM_SAMPLE to a speech video with audio for the workflow and timed_preview tests. The Windows UI test cancels a close request with unsaved edits, cancels the native Open video dialog, then reopens it and loads the first frame when MOTARJEM_SAMPLE is set. The catalog integration tests require local fixtures at the paths in tests/catalog.rs. The FFmpeg archive test uses target/ffmpeg.zip.

To refresh the font samples after a catalog change, put the pinned TTFs in `target/fonts/<name>.ttf` and run `cargo run --release --example font_samples` with FFmpeg on PATH. Check the resulting sheet in `assets/font-samples.png` and update the manifest digest in the gallery test.
