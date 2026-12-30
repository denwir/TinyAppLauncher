# TinyAppLauncher

[Русский](README.md) · **English**

TinyAppLauncher starts groups of apps from the Windows 11 taskbar. Create profiles for the tools you use together, such as a work setup, a development workspace, or a gaming setup. Hover over the taskbar icon, move into the picker, and click a profile to run it. Left-clicking the icon itself does nothing.

[Download for Windows 11 x64](https://github.com/denwir/TinyAppLauncher/releases/latest) · [All releases](https://github.com/denwir/TinyAppLauncher/releases)

![TinyAppLauncher profile editor in light mode](docs/screenshots/profiles-light.png)

**Taskbar widget with the profile picker open**

![TinyAppLauncher taskbar widget with the profile list above it](docs/screenshots/widget-profiles.png)

<details>
<summary>Dark mode and General settings</summary>

![Profile editor in dark mode](docs/screenshots/profiles-dark.png)

![General settings with theme and interface language options](docs/screenshots/settings-en.png)

</details>

## Getting started

1. Extract the ZIP and run `AppLauncher.exe --settings`.
2. Create a profile, add `.exe` files or `.lnk` shortcuts, and arrange them in launch order. Select **Save**.
3. Hover over the icon, wait for the picker, and click the desired profile. Left-clicking the icon itself does nothing. Right-click it for widget placement, **About**, and **Exit**.

The portable build runs without installation or a Start menu shortcut. Running `AppLauncher.exe` with no arguments starts it in the background. Choose **Exit** before replacing the EXE.

## Features

- **Profiles.** Give profiles custom names and choose from 24 icons. AppLauncher submits launch requests in order without waiting for windows to appear. If an app fails to start, the queue continues.
- **Taskbar widget.** Hover to open the separate profile picker (list or icon grid); selecting a profile runs it only after confirming the anchor remains safe. Choose from four positions on the primary bottom taskbar. If AppLauncher cannot confirm a free spot, the widget stays hidden and the editor remains available through `AppLauncher.exe --settings`. For stability alongside other widgets, an independently verified external native sibling-order change may retain the picture: a virtual element without a new HWND could remain covered until the next complete proof. Every real profile selection independently rechecks the hidden slot before launching; a changed slot or new unverified event cancels the intent.
- **Appearance.** Windows default, light, and dark themes. Switch between Russian and English in **General settings → Interface language**, then select **Save**.
- **Start at sign-in.** Off by default. When enabled, it starts AppLauncher at sign-in. Profiles run when you select them. The switch records your request; the status below it reports the Windows entry. If the entry is missing or points to an old path, choose “Sync startup” in General settings. Replacing another copy requires confirmation; the app does not undo a Windows Startup Apps disable.
- **Editor window.** Remembers its position, size, and maximized state. If the previous monitor is disconnected, the editor opens on an available monitor.

**Diagnosis and recovery (0.3.0 and later).** General settings shows the last taskbar placement result. If the button is hidden, run `AppLauncher.exe --settings`. If the layout picker says “Recover layout…”, you can confirm moving the damaged `profile-layout.json` to a separate backup folder. Your profiles in `config.json` are unchanged. Then choose List or Grid again.

[0.4.0 changes and verification results](docs/releases/v0.4.0.md#english) · [0.3.0 (Russian)](docs/releases/v0.3.0.md)

## Build from source

Run these commands from the repository root in a Visual Studio Developer PowerShell with Rust 1.100.1, MSVC x64, and the Windows SDK. The build uses `rc.exe` to embed the Explorer icon.

```powershell
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo build --locked --release
```

Cargo outputs `target/release/AppLauncher.exe`. To produce and verify a Medium-integrity copy in `%LOCALAPPDATA%\TinyAppLauncher-Builds`, run `./scripts/Build-MediumRelease.ps1` from a regular Visual Studio Developer PowerShell. The script reuses the Cargo cache and checks the SHA-256 digest and integrity level.

<details>
<summary>Diagnostics, configuration, and rollback</summary>

- `AppLauncher.exe --diagnose-placement` checks taskbar placement without opening the editor or launching a profile. If it reports `automation-tree`, check the file's integrity label with `icacls AppLauncher.exe`. If it reports Low, use a verified Medium-integrity copy.
- Choose **Exit** before editing the configuration JSON or restoring it from a backup.
- Before going back from 0.2.0 to 0.1.0, select Russian in General settings and save. This removes the language field that 0.1.0 cannot read. The older version uses its default icon for profile icons introduced in 0.2.0.

</details>

[Specification](docs/SPEC.md) · [Architecture](docs/ARCHITECTURE.md) · [Design system](docs/DESIGN-SYSTEM.md) · [Test plan](docs/TEST-PLAN.md)
