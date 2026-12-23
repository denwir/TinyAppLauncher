# Windows x64 portable release

Releases are manual. A pull request affecting packaging builds and tests a ZIP, with a read-only token; it does not create a release. Neither merging a PR nor pushing a tag publishes anything.

1. Review the intended version in Cargo.toml, merge it into main and wait for successful **Windows CI** and **Security** push runs at that exact commit.
2. Select a **new, existing** tag pointing to that commit, named exactly vMAJOR.MINOR.PATCH with the package version. Do not reuse, move or delete an old tag. The official build runs on Windows 2025, Rust 1.100.1 for x64 MSVC, with the locked dependency graph and MSVC/Windows SDK.
3. Dispatch the workflow on that tag (substitute the actual tag): `gh workflow run release.yml --ref vMAJOR.MINOR.PATCH`. Running on a branch will not create a release. The packaging job is read-only. Only the draft job uses the protected release environment and contents:write.
4. The resulting **draft**, not a public release, contains exactly the portable ZIP and its SHA-256 sidecar. The workflow re-downloads both and checks the ZIP against the earlier build job digest, CRCs, inventory and per-file hashes. If a transfer/check fails, inspect the run and any existing draft before taking further action. Re-running refuses to edit an existing draft/public release or replace its assets.
5. Before manually publishing, inspect the notices, perform native smoke testing of the extracted EXE and review release notes. The workflow never publishes, signs, or changes old releases. A checksum detects changes in the bytes; it is not an Authenticode signature.

## Local packaging

Use a fresh checkout of the exact source SHA and an **empty** output folder outside the repo. Use Python 3.11+, Git, Rust 1.100.1 (Windows x64 MSVC), its rust-docs component, and a Visual Studio x64 developer prompt where rc.exe is available. The pack step does not rebuild or authenticate an arbitrary prebuilt EXE. Build and package in the same clean checkout and use the fresh binary, as CI does:

```powershell
cargo build --locked --release
python -B -m unittest discover -s scripts -p test_package_release.py
python -B scripts/package_release.py pack --exe target/release/AppLauncher.exe --tag vMAJOR.MINOR.PATCH --out ..\release-output
```

See the workflow for public-build path remapping. The ZIP records source Git SHA, target, rustc identity, Cargo.lock digest and per-file hashes in BUILD-MANIFEST.json. For verification, supply the independently obtained expected ZIP digest, tag and Git commit to the script's verify subcommand (see --help). The ZIP structure is deterministic for the same input bytes, Python/compressor and compiler metadata; independent binary builds across different SDKs or toolchain images are not promised to be bit-identical.

Original license/notice bytes come from the target-filtered normal Cargo dependency graph, including transitive dependencies and proc macros. Crate names/versions and source checksums are from Cargo.lock. Source: packages downloaded by Cargo from crates.io. The Rust distribution's own COPYRIGHT-library.html and supplied license texts come from the matching toolchain. New license expressions/layouts, custom registry sources and missing required notices fail the build pending review. Third-party terms do not assign a license to TinyAppLauncher.

Repository settings recommendation (not applied by this workflow): restrict deletion as well as updates in the existing v* tag ruleset.
