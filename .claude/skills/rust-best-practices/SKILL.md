---
name: rust-best-practices
description: Rust conventions and required checks for Minutiae. Use when writing, reviewing or refactoring Rust code, adding a crate, or before merging a feature branch.
---

# Rust best practices

## Required checks

All must pass before a merge:

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo check -p minutiae-ui --target wasm32-unknown-unknown
```

## Structure

- `minutiae-core` holds all behaviour. It never prints, prompts or depends on a UI.
- Front ends are thin and depend on the core, never the reverse: `minutiae-cli`, and `minutiae-desktop` (Tauri).
- `minutiae-ui` (Leptos) runs in the webview as WebAssembly. It cannot use the core; it calls commands of `minutiae-desktop`, and both share the types in `minutiae-api`.
- The interface is in English. Only minutes follow the language of the meeting.
- The webview never receives a secret. It may not open files or dialogs itself; the backend does.
- Prefer one cross-platform crate. If platform code is unavoidable, keep it in one module behind `cfg(target_os)`.
- Add a trait only where a second implementation exists or tests need a fake.

## Errors

- The library returns `minutiae_core::Result` with the typed `Error` (`thiserror`). Binaries may use `anyhow`.
- No `unwrap`, `expect` or `panic!` outside tests. Clippy enforces the first two.
- An error message says what failed and on which path or resource. It never contains a secret, and does not repeat its `source`.

## Types and APIs

- Make invalid states unrepresentable: newtypes and enums over strings and booleans.
- Borrow in parameters (`&str`, `&Path`, `&[T]`); return owned values.
- Everything public has a doc comment. Fallible functions have an `# Errors` section.
- Keep items private by default.

## Unsafe

- `unsafe_code` is forbidden in the workspace. Native access goes through reviewed crates.

## Audio and threads

- An audio callback never blocks, locks or touches the disk. It hands buffers to a writer thread through a bounded channel.
- Count and report dropped buffers; never lose audio silently.

## Privacy

- Recording requires a `Consent` value. Never add a way around it.
- The desktop app asks before each transcript that it sends to another computer, and names the computer.
- Secrets use the `Secret` type, whose `Debug` output is redacted.
- TLS certificates are always verified. A private CA is added through `ca_cert`.
- Never log transcript text, summaries or keys.

## Tests

- Unit tests sit next to the code; tests across modules go in `tests/`.
- Test recording in the bundled `.app`, opened from Finder or with `open`. Started from a terminal it gets the permissions of the terminal, and system audio is silent.
- Tests need no microphone, network or model. Those that do are `#[ignore]` with a reason.

## Dependencies

- Read the documentation or source of the exact version before using an API.
- Declare versions once in `[workspace.dependencies]`. Commit `Cargo.lock`.
- Justify each new crate in the commit body.
