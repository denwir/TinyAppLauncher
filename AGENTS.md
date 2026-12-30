# AppLauncher contributor instructions

The AppLauncher Rust crate is at the repository root. Start with `README.md` for setup and `docs/PREVIEW3-ACCEPTANCE.md` for the Preview 3 acceptance criteria. Consult `docs/SPEC.md`, `docs/ARCHITECTURE.md`, and `docs/TEST-PLAN.md` for feature behavior and verification.

## Code and assets

- `src/lib.rs` contains profile and configuration logic, launch ordering, and startup argument parsing. `src/placement.rs` handles taskbar placement. `src/native/mod.rs` connects the placement logic and application state to Win32 events. The other `native/` modules implement the taskbar surfaces, editor, About window, and Windows launch adapter.
- Preserve the approved Graphite + Mint design, icon A in `assets/`, and Segoe UI. Use `docs/DESIGN-SYSTEM.md` for component states and `docs/design/` for the source mockups. Hover highlights the badge and opens a separate profile picker; selecting a profile in that picker launches only that profile after a fresh placement proof. Left-clicking or double-clicking the badge itself does nothing. Right-click offers «Редактировать профили», «Панель запуска», «Положение виджета», «Вид панели профилей», «О программе» и «Выход».
- Keep taskbar placement event-driven. Hide the badge and discard stale input surfaces when safe placement can no longer be established. Preserve launch order, continue after a failed step, and keep application autostart opt-in. Starting AppLauncher must never start a profile automatically.

## Build and verification

### Reuse Cargo build directories

- Use the repository root's standard `target/debug` and `target/release` for routine builds; do not create a new Cargo target directory for each change, timestamp, or QA run. Preserve Cargo's build cache.
- Keep source worktrees outside `target`. When an isolated source worktree is necessary, point Cargo at the same fixed build cache in the main checkout for that invocation only, and serialize builds that use it (do not change global environment variables).
- For native manual QA, reuse `target/qa` in the main checkout for a separate portable copy and its isolated configuration. Never reuse the installed app's configuration, overwrite a running executable, or run destructive cleanup automatically. Before reusing QA, verify that no QA process is running. Put explicitly requested archival release packages outside Cargo's build cache.
- On Windows, check the exact QA executable with icacls. If it has Low integrity, do not claim taskbar acceptance or change Windows integrity policy. Deliver a verified ZIP; the user can extract it as a new file from their normal Explorer session. Reuse the standard Cargo cache and QA package path.

Run these commands from the repository root with stable Rust, Windows x64 MSVC, and the Windows SDK. Check that the release build can find `rc.exe` so it embeds the Explorer icon. The Windows workflow in `.github/workflows/windows-ci.yml` runs the same checks and verifies the embedded Windows 10 supportedOS manifest with `mt.exe`; layered child windows require this compatibility declaration.

```powershell
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo build --locked --release
```

The contract tests in `tests/` cover core behavior, placement, and startup. Windows 11 Explorer behavior requires a native desktop run. For taskbar regressions, reproduce the scenario on the unchanged baseline first. Run `AppLauncher.exe --diagnose-placement` before opening the visible instance. Verify the actual Windows tooltip over a pinned, non-running app and record the result separately from thumbnail and synthetic checks. Consult `docs/evidence/TEST-STATUS-RU.md` for prior results and outstanding checks.

Use a separate portable copy, isolated `LOCALAPPDATA`, harmless launch fixtures, and disabled autostart for manual QA. If an existing instance occupies the taskbar, ask the user to close it through «Выход». Keep the installed copy, real profiles, and system settings intact. The original Preview 3 handoff is saved locally in the Git-ignored `.local-baselines/` directory, with its portable ZIP under `artifacts/` inside the handoff archive. Keep built executables out of source control and get explicit authorization before committing or publishing to GitHub.
