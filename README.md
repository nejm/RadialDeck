# RadialDeck

A radial launcher for Windows. Hold a keyboard shortcut or a mouse side button, move toward an item, and release to run it.

<p align="center"><img src="docs/wheel.gif" width="480" alt="The wheel opens at the pointer, the pointer moves to Programs, its submenu opens, and Paint is selected"></p>

- **Fast and small:** one exe written in Rust, with no runtime to install
- **Eight directions,** each holding one action or a submenu of up to eight items
- **Four kinds of action:** open a folder, a browser profile, a program or a terminal
- **Three themes:** Segments, Glass and Cards
- **Settings page** with an icon picker, and a plain JSON file behind it

| Glass | Cards |
|---|---|
| <img src="docs/glass.png" width="330" alt="The same menu in the Glass theme: round icons on a dark disc"> | <img src="docs/cards.png" width="480" alt="The same menu in the Cards theme: white cards around the pointer"> |

## Download

Get `radialdeck.exe` from the [latest release](https://github.com/nejm/RadialDeck/releases/latest), put it where you like and run it. It needs 64-bit Windows.

The exe is not signed, so Windows SmartScreen may warn you the first time. To run it anyway, choose **More info**, then **Run anyway**.

## Using it

| Input | Result |
|---|---|
| Hold `Ctrl+Alt+Space`, or the Forward side button | Opens the wheel at the pointer |
| Move toward an item, then release | Runs it |
| Move past a group's outer edge | Enters its submenu |
| Release in the center, press `Esc` or right-click | Closes the wheel and runs nothing |

A quick click on the side button still goes Forward as usual.

The tray icon's menu has the theme, the settings, a pause switch, "Start with Windows" and Quit.

## Settings

Choose **Settings** in the tray menu. The page opens in your browser, but it is served by RadialDeck itself and can only be reached from your own computer.

<p align="center"><img src="docs/settings.png" width="720" alt="The Settings page: a preview of the wheel on the left, and the selected spot's name, icon and items on the right"></p>

Everything is stored in `%APPDATA%\RadialDeck\config.json`, which you can also edit by hand: changes apply as soon as the file is saved. If the file has a mistake, RadialDeck keeps the last valid version and tells you where the problem is. The format is described in [the spec](RadialDeck-SPEC.md#7-config).

An icon can be one of the [built-in names](crates/app/assets/icons), or the path of an `.ico`, `.png` or `.exe` file.

## Building

You need a recent stable [Rust](https://rustup.rs) (built with 1.99) with the MSVC toolchain, on 64-bit Windows.

```
cargo build --release
```

The result is `target\release\radialdeck.exe`. It needs no installation: put it where you like and run it.

| Option | Effect |
|---|---|
| `--config <file>` | Uses another config file |
| `--quit` | Stops the running instance |
| `--hardware` | Draws on the GPU instead of the CPU, which uses more memory |
| `--diag` | Logs how long opening and drawing take |

## Developing

```
cargo test
cargo clippy --all-targets -- -D warnings
```

- `crates/core`: config, interaction and layout, with no Windows APIs
- `crates/app`: input hooks, drawing, actions, tray and settings page

To work on the settings page without the rest of the app, serve it on a temporary config. The address is printed:

```
cargo test -p radialdeck settings_page_alone -- --ignored --nocapture
```

[RadialDeck-SPEC.md](RadialDeck-SPEC.md) describes the design in detail.

## Known limits

- The wheel does not open while a window running as administrator is active.
- Some full-screen games and anti-cheat tools dislike global input hooks. Use Pause in the tray menu.

Logs are in `%LOCALAPPDATA%\RadialDeck\logs`. They hold errors and events such as start and stop, never keystrokes.

## License

[MIT](LICENSE)
