# Repository Guidelines

## Project Structure & Module Organization

Recon is a Rust 2024 macOS/Windows desktop app built with GPUI Kit. `src/app/` groups feature views/commands, shared surfaces and runtime orchestration in named directories. Its `mod.rs` owns Workspace state/actions and explicit `#[path]` registrations; directory grouping does not add Rust wrapper modules. `src/mcp/tools/` separates schemas, protocol dispatch, adapters, resources, results and pure transformations. Keep protocol parsing and pure transformations in domain modules, and shared UI/theme primitives in `ui.rs`, `theme.rs` and `assets.rs`.

App packaging assets are under `icon/`; `icon/bundle.sh` produces `target/Recon.app`. The `recon.vozen.io` download landing page lives under `site/` (single-file `index.html` plus real screenshots and the Cloudflare `cloudflare.config.ts` and `wrangler.config.ts`; see `site/README.md` for the deploy).

UI design is implemented and reviewed directly in GPUI with native snapshots; do not create HTML prototypes or galleries.

For UI changes, state the object, current state, primary action, preserved states and keyboard path, then verify the affected scenarios with representative content. Report checks actually performed and their limits; keep demo data and observed evidence distinct.

For every `.md` file, keep each ordinary paragraph and each list item on one source line. Do not insert hard line breaks merely to target a text width; let the editor wrap visually. Keep source line breaks only for headings, paragraph boundaries, list items, and code blocks.

## Build, Test, and Development Commands

- `cargo run` starts the development app.
- `cargo check` performs the fastest compile validation; after directory/module changes, use `cargo check --all-targets --features snapshot`.
- `cargo test` runs the logic unit tests (about 340, a few seconds once built).
- `python3 scripts/check_repository.py` verifies local documentation/design links and documented source paths.
- `python3 scripts/check_design.py` enforces the design-token rules: `src/app/` feature views must take colours, cursors, radii and font sizes from theme/typography tokens, never raw values. A documented exception annotates its own line with `// design-lint: allow <reason>`.
- `cargo test -- --ignored` runs the opt-in network/real-clock checks.
- `git config core.hooksPath .githooks` enables the pre-commit hook, which runs `check_design.py` and `check_repository.py` only when the staged files need them; tests and clippy stay manual.
- `./icon/bundle.sh` builds the distributable macOS application bundle.

For visual review, use the built-in snapshot harness instead of the OS `screencapture` (which needs Screen Recording permission and often fails): `RECON_SNAPSHOT_DIR=<dir> RECON_SNAPSHOT="all" cargo run --features snapshot` renders each tool page to a PNG via GPUI `render_to_image()`, no permission needed. Pass a comma-separated subset instead of `all`; the step names live in `src/app/dev/snapshot.rs::ALL`.


Run `cargo fmt` on files you touch. Use `cargo fmt --check` or `cargo clippy` only when their output is actionable for the changed code; do not reformat unrelated files.

## Coding Style & Naming Conventions

Use Rust's standard four-space indentation and let rustfmt format changed code. Follow existing names: `snake_case` for functions/modules, `PascalCase` for types/actions, and descriptive test names such as `restoring_proxy_defaults_does_not_discard_a_held_request`. Prefer small additions to existing domain modules over new abstraction layers. Preserve raw HTTP bytes unless a feature explicitly transforms them. Retain comments that explain protocol, persistence or cancellation invariants; remove stale migration narratives and comments that only repeat code. Saved-data migrations are active compatibility behavior, not disposable history.

Avoid unnecessary secondary labels and descriptions. Let the layout do the explaining.

Agent-authored Findings must follow [src/mcp/tools/finding-template.md](src/mcp/tools/finding-template.md): a title, Severity / Affected Component / CWE metadata, then the six numbered Summary, Root Cause, Reproduction, Evidence, Impact and Remediation sections. Use the template when submitting a new report or replacing its description through MCP. Keep title and severity consistent with the record fields, distinguish verified evidence from unverified risks, and explicitly mark unavailable facts. Metadata-only updates and existing saved reports do not need a rewrite. The MCP tool schemas, `write_finding` prompt and `recon://guides/findings` resource share this template.

Set application-owned action controls with `.cursor(ui::action_cursor(enabled))`; `ui::ACTION_CURSOR` is the single policy setting and is the arrow for action controls (buttons, switches, menu items, segments, navigation, rows that open something). Disabled controls use the arrow. Do not hardcode action cursors in feature views; preserve text, resize and grab cursors. Follow the full interaction rules in `DESIGN.md`.

## Testing Guidelines

Automated tests cover protocol, proxy, wire, format, inspect, project/session, finding and MCP logic; keep them in the owning module behind `#[cfg(test)]` and use `#[test]`. UI behavior is reviewed with the native snapshot harness, not window tests. Add a focused regression test for behavior changes in that logic, especially parsing, session state, proxy interception, and request/response handling. Avoid depending on external network services unless the test is explicitly `#[ignore]`.

## Commit & Pull Request Guidelines

Use imperative, sentence-case commit subjects that describe the user-visible outcome, for example: `Keep proxy traffic from evicting Repeater work`. Keep commits scoped. PRs should explain behavior changes, list validation run, link the relevant issue when one exists, and include screenshots for visual changes. Call out security-sensitive changes to proxy certificates, loopback listeners, tokens, or request routing.
