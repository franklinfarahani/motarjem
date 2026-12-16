# Contributing to Motarjem

You can report a caption error, suggest a workflow improvement or submit a change in English or Farsi. For security concerns, follow the [private reporting instructions](SECURITY.md).

## Report a problem

Check [existing issues](https://github.com/franklinfarahani/motarjem/issues) first. If you can reproduce the problem, [open an issue](https://github.com/franklinfarahani/motarjem/issues/new/choose) with your app and Windows versions, the steps you took and what happened.

For a transcription or translation error, include the spoken language, selected models and a short example of the expected text. Use invented examples when the original is private. Remove personal paths, tokens and private media from anything you share.

## Make a change

1. Fork the repository and create a branch from `main`. For a new model or a change to the caption workflow, describe the proposed behavior in an issue first.
2. Follow the [Windows build instructions](README.md#development). The [source map](README.md#source-layout) and [glossary](GLOSSARY.md) explain where to start.
3. Keep each pull request focused on one change. Include a regression test for a bug fix where practical.

The desktop and native worker have separate Cargo workspaces. Keep inference in the native worker and model weights outside the application. Preserve offline installation and keep the runtime Python-free.

## Check your work

For code changes, run the [formatting, Clippy and test commands](README.md#tests) from the repository root. These checks depend on what you changed.

| Change | Additional check |
| --- | --- |
| Worker or its dependencies | Run `pwsh -NoProfile -File package.ps1` before testing. The desktop build records the worker archive's size and hash. |
| Models or caption generation | Run the [native worker tests with staged fixtures](README.md#test-fixtures). Check both download and offline installation for new packages. |
| Interface or keyboard navigation | Check English and right-to-left Farsi. Run the [rendering and accessibility checks](README.md#test-fixtures). |
| Caption appearance | Compare the preview and exported MP4 at the same timestamp. |
| Documentation | Check links and command examples against the current source. |

In the pull request, explain what changed for users, which checks you ran and anything you could not verify. For visual changes, include screenshots with sample text you can share.

Motarjem is source-available under the [Apache License 2.0 with Commons Clause 1.0](LICENSE). Keep third-party notices with any assets you add and link to their source and license.
