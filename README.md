# OpenCrosshair

A free and open-source crosshair for your screen. Use one of the presets or draw your own.

Windows only for now.

## How to use it

Left click to draw, right click to erase.

- **Resolution** is how many pixels you get to draw with (8 to 128).
- **Scale** is how big it ends up on your screen.
- `Ctrl+Shift+F8` hides the crosshair and brings it back.
- `Ctrl+Z` and `Ctrl+Y` undo and redo.
- **Hide to tray** gets the editor out of the way. Click the tray icon to bring it back.

Changes save as you make them.

## Building it

You'll need [Rust](https://rustup.rs) and the Visual Studio C++ Build Tools. Then:

```
cargo run --release
```

## Before you play

Use borderless or windowed mode, because exclusive fullscreen can hide the crosshair.