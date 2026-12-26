# FingerPlay

Control an Android phone from a Windows PC with a keyboard and mouse. FingerPlay offers touch mode for everyday apps, game key mapping, multi-touch controls, an on-screen HUD editor (`F3`), in-game chat, and optional phone audio forwarding (Android 11+).

> **A project by gakai, developed with AI assistance (Claude).** Licensed under Apache-2.0. This project is experimental. The Windows GitHub Actions build has succeeded, but real Android device and game compatibility still need validation.

![FingerPlay game-mode overlay](docs/images/moba-game.png)

The screenshot uses a mock phone display for testing. The control overlay is rendered by FingerPlay; it is not a screenshot of live gameplay.

## Download the Windows build (for users)

You do **not** need to clone the source code, install Rust, or compile the program yourself.

1. Sign in to GitHub. GitHub requires users to be signed in and have read access to download workflow artifacts.
2. Open [FingerPlay Windows Build runs](https://github.com/gakaisieuchay-glitch/FingerPlay/actions/workflows/windows.yml).
3. Select the latest `windows-build` run with a green **Success** check. The [first successful build](https://github.com/gakaisieuchay-glitch/FingerPlay/actions/runs/51990951353) is also available.
4. Scroll to **Artifacts** and click **fingerplay-windows**.
5. Extract the downloaded ZIP.
6. Copy **all extracted files** next to `adb.exe` (for example, into your scrcpy folder). Do not copy only `fingerplay.exe`; the launch scripts and license files are included in the package.

Do not download an artifact from a **Failed** or **Cancelled** run. Actions artifacts are temporary and are deleted after their retention period (90 days by default). For a long-term download, use the repository's [Releases](https://github.com/gakaisieuchay-glitch/FingerPlay/releases) page when a release is published. See [GitHub's artifact download guide](https://docs.github.com/en/actions/how-tos/manage-workflow-runs/download-workflow-artifacts).

## Quick start

1. Enable **Developer options → USB debugging** on your Android phone.
2. Connect the phone by USB, unlock it, and accept the USB debugging prompt.
3. Obtain `fingerplay.exe` using the download steps above, or build from source using `build-windows.bat`.
4. Put the extracted package next to `adb.exe` (for example, in your scrcpy folder).
5. Run `chay-youtube.bat`, `chay-lien-quan.bat`, `chay-minecraft.bat`, or `chay-ban-sung.bat`.

For the complete Vietnamese setup and usage guide, see [README.md](README.md).

## Build from source

Install Rust via [rustup.rs](https://rustup.rs) and the Visual Studio C++ Build Tools when prompted, then run:

```bat
build-windows.bat
```

The Windows GitHub Actions workflow runs `cargo test --release` and `cargo build --release`, then uploads a `fingerplay-windows` artifact. Pushing a `v*` tag also creates a GitHub Release.

## License

FingerPlay is Apache-2.0. The bundled scrcpy server is also Apache-2.0; see `assets/LICENSE-scrcpy` and `NOTICE` for attribution.
