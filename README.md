<div align="center">

<img src="assets/icon.png" alt="" width="80">

# Wndw Reszr

**Set the position and size of any window to exact values.**

![Platform: Windows](https://img.shields.io/badge/platform-Windows-0078D4)
![GPUI 0.3](https://img.shields.io/badge/GPUI-0.3-5B93FF)
![Rust: stable](https://img.shields.io/badge/Rust-stable-CE422B?logo=rust&logoColor=white)
[![License: MIT](https://img.shields.io/badge/license-MIT-5DA10C)](LICENSE)

---

*Pick a window → type or drag X, Y, width and height → the window follows.*

---

</div>

Values are in pixels or in percent of the monitor's work area, which is the screen without the taskbar.

![Wndw Reszr in the dark theme: the window list with a search for Chrome on the left, and on the right a monitor preview, the fields for X, Y, width and height, and the presets](Screenshot.png)

## What it does

- Lists the visible windows of other programs with their icons and a search field.
- Sets position and size in pixels or percent. X and Y refer to the top-left corner or to the window center.
- Changes a value when you drag its label (X, Y, Width, Height) or type into the field and press Enter. Up and Down step by 1 px or 0.1 %, Shift steps ten times as far, and Esc while dragging restores the starting value.
- Applies changes live, or only when you press Apply. While "Apply live" is on, Apply and Load are hidden.
- Keeps the window inside the work area. At the monitor edge it either stops growing or shifts the window so it can keep growing.
- Has presets for the left, right, top and bottom half, the full work area, and centering. A preset applies at once, even when "Apply live" is off.
- Follows the window when you move it yourself, and shows target and current position in a preview.
- Comes with a light and a dark theme and a German and an English interface.
- Shows the desktop and the windows behind it blurred through an Acrylic background on Windows 11.

## Requirements

- Windows 10 or 11
- A graphics driver with DirectX 11 support
- Windows 11 22H2 or newer for the Acrylic background. Older versions get opaque surfaces.

Windows of programs that run as administrator show up greyed out. Start Wndw Reszr as administrator to change them.

There is no Linux or macOS version. All window handling goes through the Win32 API.

## Build

The interface is built with [GPUI](https://gpui.rs).

You need the [Rust toolchain](https://rustup.rs) with the MSVC target and the Windows SDK, which ships with the Visual Studio Build Tools.

```
cargo build --release
```

The result is `target\release\windows-resizer.exe`. It is a single file and needs no installer.

## Settings

Theme and language are stored in `%APPDATA%\windows-resizer\settings.txt`. Delete the file to go back to the system defaults.

## License

[MIT](LICENSE). The bundled Inter font in `assets/fonts` is under the [SIL Open Font License](assets/fonts/Inter-LICENSE.txt).
