# Recon GPUI punctuation patch

This directory contains the library source of crates.io `gpui-pre` 0.3.10, the version used by GPUI Kit 0.8.1. The published crate checksum is `df4b5f8d0c278308df2f11e0bfe0212dd77d7848ce1bdc4b9d513334414396f6`; the recorded upstream Zed revision is `08cbb88a152c3751a43e853425a70e9f631a5918`. The Apache-2.0 license is retained in [LICENSE-APACHE](LICENSE-APACHE).

The root Cargo manifest selects this copy through `[patch.crates-io]`, so every Kit layer shares one patched GPUI instance on every platform. Library source, build script, Windows resources and integration tests are retained; example targets and their assets are omitted. The normalized manifest adds `unicode-linebreak` 0.1.5, which was already present in Recon’s dependency graph.

[recon-cjk.patch](recon-cjk.patch) records the entire source delta from the published library. It groups CJK opening punctuation with the following item and closing punctuation with the preceding item before measuring a wrap, using Unicode line-break classes and directional curly quotes. Both the character fallback and shaped-glyph fallback respect these groups; multiline truncation uses the same rule. Opaque measured elements remain atomic, so adjacent inline-code punctuation is covered without altering its UTF-8 length. ASCII-to-ASCII code wrapping retains its existing policy. The fragment wrapper also updates its preceding-character state before yielding a boundary, including after elements.

The patch streams over fragments with bounded lookahead and no additional text allocation. Text, Markdown, shaping indices and byte offsets are unchanged. A punctuation group wider than the entire available line remains intact, like an oversized atomic element; it is never split to strand punctuation. This is a CJK punctuation tailoring of GPUI’s wrapper, not a replacement for the complete Unicode line-breaking algorithm.

The window-level regression tests for this patch were removed with the UI test suite; check CJK punctuation wrapping in the native snapshots (Findings and Resources documents at several widths) before removing the override.

When upgrading Kit, compare the new upstream wrapping implementation with this patch. To reapply the source delta to the same published version, run `patch -p1 < recon-cjk.patch` from this directory after restoring the two original source files.
