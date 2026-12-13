# Motarjem

Motarjem is a Windows x64 Rust desktop app using GPUI and gpui-component. See [Development](README.md#development) for the source map and [GLOSSARY.md](GLOSSARY.md) for domain terms. When GPUI behavior is unclear, inspect the crate sources under `~/.cargo/registry/src/*/` matching the versions in `Cargo.toml`.

## Caption engine

- Keep the project Python-free and the desktop executable lean. Ship the native worker and its DLLs in `caption.zip`. Keep model weights separate and preserve offline installation.
- After worker changes, run `pwsh -NoProfile -File package.ps1` from the repo root. It rebuilds the worker before the desktop app pins the archive’s SHA-256 and size. A desktop-only build can reuse a stale archive.
- The desktop and `native/` are separate Cargo workspaces. Run `cargo test --release --locked` for the desktop. For the worker, prepend the absolute path of `target/native/runtime` to `PATH` and run `cargo test --release --locked --manifest-path native/Cargo.toml --workspace`.
- With [test fixtures](README.md#test-fixtures) staged, run `cargo test --release --locked --test native_worker -- --ignored --test-threads=1` for presets, long Farsi audio and offline conversion.

## Desktop verification

- When available, set `MOTARJEM_SAMPLE` to the absolute path of `target/sample.mp4` for video loading, playback and seeking checks.
- Native rendering is ignored by default. Run `cargo test --release --locked --bin motarjem render_windows_studio -- --ignored`.
- After UI changes, run `cargo build --release --locked` then `pwsh -NoProfile -File tests/accessibility.ps1` with PowerShell 7.3+. Keep accessible labels and automation selectors in sync. Check both English and right-to-left Farsi.
- For caption styling changes, check that preview and exported subtitles agree. Regenerate `assets/font-samples.png` with `cargo run --release --example font_samples` when changing the offline font samples.
