# FingerPlay

Control an Android phone from a Windows PC with a keyboard and mouse. FingerPlay offers touch mode for everyday apps, game key mapping, multi-touch controls, an on-screen HUD editor (`F3`), in-game chat, and optional phone audio forwarding (Android 11+).

> **A project by gakai, developed with AI assistance (Claude).** Licensed under Apache-2.0. This project is experimental; Windows builds and real-device/game compatibility still need validation.

![FingerPlay game-mode overlay](docs/images/moba-game.png)

The screenshot uses a mock phone display for testing. The control overlay is rendered by FingerPlay; it is not a screenshot of live gameplay.

## Quick start

1. Enable **Developer options → USB debugging** on your Android phone.
2. Connect the phone by USB, unlock it, and accept the USB debugging prompt.
3. Obtain `fingerplay.exe` from a successful **Actions → windows-build** run, or build from source using `build-windows.bat`.
4. Put `fingerplay.exe` and the `chay-*.bat` launchers next to `adb.exe` (for example, in your scrcpy folder).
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
