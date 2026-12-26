# FingerPlay

Control an Android phone from a Windows PC with a keyboard and mouse. FingerPlay offers touch mode for everyday apps, game key mapping, multi-touch controls, an on-screen HUD editor (`F3`), in-game chat, and optional phone audio forwarding (Android 11+).

> **A project by gakai, developed with AI assistance (Claude).** Licensed under Apache-2.0. This project is experimental. The Windows GitHub Actions build has succeeded, but real Android device and game compatibility still need validation.

![FingerPlay game-mode overlay](docs/images/moba-game.png)

The screenshot uses a mock phone display for testing. The control overlay is rendered by FingerPlay; it is not a screenshot of live gameplay.

## Download the Windows build (no sign-in required)

You do **not** need to clone the source code, install Rust, compile the program, or sign in to GitHub.

1. Open [FingerPlay Releases](https://github.com/gakaisieuchay-glitch/FingerPlay/releases).
2. Select the newest **FingerPlay Windows preview** at the top of the page. It is marked **Pre-release** because the project is still experimental.
3. Under **Assets**, download **fingerplay-windows.zip**. Do not choose the **Source code** archives.
4. Extract the ZIP.
5. Copy **all extracted files** next to `adb.exe` (for example, into your scrcpy folder). Do not copy only `fingerplay.exe`; the launch scripts and license files are included in the package.

A new public Windows preview is published whenever a push to `main` passes the Windows tests and build. If a build fails, the previous release remains available.

> **Note:** A successful Windows build does not prove compatibility with every Android phone or game. This is experimental software; see the project status in [README.md](README.md).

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

The Windows GitHub Actions workflow runs `cargo test --locked --release` and `cargo build --locked --release`, uploads a temporary Actions artifact, and publishes a public Windows preview release after successful builds on `main`. Pushing a `v*` tag creates a versioned GitHub Release.

## License

FingerPlay is Apache-2.0. The bundled scrcpy server is also Apache-2.0; see `assets/LICENSE-scrcpy` and `NOTICE` for attribution.
