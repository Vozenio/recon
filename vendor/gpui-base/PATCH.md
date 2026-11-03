# Recon text caret and active-line patch

This directory contains the library source of crates.io `gpui-base` 0.8.1, the version used by GPUI Kit 0.8.1. The Apache-2.0 license is retained in [LICENSE-APACHE](LICENSE-APACHE). Tests and benchmarks are omitted, and their manifest sections are removed.

The root Cargo manifest selects this copy through `[patch.crates-io]`. [recon-caret.patch](recon-caret.patch) records the whole source delta: `CURSOR_WIDTH` in `src/input/base/blink_cursor.rs` is 2 logical pixels instead of 1, and the caret in `src/input/base/element.rs` spans the full line height instead of 85% of it, so it stays visible on Retina displays. Every input in Kit shares the constant. The patch also adds `InputBaseState::set_active_line` (a `show_active_line` flag, true by default) and `element.rs` skips the theme's active-line fill when it is off; Recon turns it off for editors whose text is not an HTTP message.

When upgrading Kit, check whether the published crate makes the width configurable before carrying this override forward. To reapply the delta to the same published version, run `patch -p1 < recon-caret.patch` from this directory after restoring the original file.
