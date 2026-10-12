# Repository Guidelines

## Project Structure & Module Organization

This Rust 2024 workspace requires Rust 1.99 or newer:

- `crates/core`: document parsing, tile decoding, compositing, and PNG/JPEG/PSD export; imported as `procreate`.
- `crates/cli`: the `procreate-toolbox` binary and its `convert`, `info`, and `view` commands. The default `gui` feature enables the viewer.
- `crates/viewer`: the egui/eframe interface, canvas, panels, menus, and background jobs.
- Integration tests live in `crates/core/tests` and `crates/cli/tests`; unit tests sit alongside source code.
- `assets/` contains fonts and icons; `packaging/` contains platform packaging scripts; `.github/workflows/` defines CI and releases. See `docs/releasing.md` for release procedures.

Keep format handling in core, command orchestration in CLI, and presentation in viewer.

## Build, Test, and Development Commands

Run from the repository root:

- `cargo build --workspace --locked`: build all crates.
- `cargo run -p procreate-toolbox -- view samples/drawing.procreate`: launch the viewer with a local drawing.
- `cargo build -p procreate-toolbox --no-default-features --locked`: build the CLI without GUI dependencies.
- `cargo test --workspace --locked`: run the standard test suite.
- `cargo fmt --all -- --check`: verify formatting; use `cargo fmt --all` to apply it.
- `cargo clippy --workspace --all-targets --locked -- -D warnings`: run CI-equivalent lint checks.

Linux GUI builds require the system libraries listed in `README.md`.

## Coding Style & Naming Conventions

Use four-space indentation and rustfmt; `rustfmt.toml` sets a 160-column maximum and `Max` small heuristics. Use `snake_case` for modules/functions, `UpperCamelCase` for types, and `SCREAMING_SNAKE_CASE` for constants. Workspace lints forbid unsafe code and warn on `dbg!` and `todo!`.

## Testing Guidelines

Use Rust's built-in test harness, `assert_cmd` for CLI behavior, and `egui_kittest` for viewer checks. Name tests after observable behavior, such as `convert_accepts_either_argument_order`. Add regression tests using synthetic documents from `procreate::testutil`; keep temporary outputs in `tempfile` directories. No numeric coverage threshold is configured.

Keep real drawings in ignored `samples/`; never commit `.procreate` files. Run optional real-file checks with `PROCREATE_SAMPLES=samples cargo test -p procreate-toolbox-core -- --ignored`.
