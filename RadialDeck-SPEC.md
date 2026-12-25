# RadialDeck: spec v3 (Rust)

A personal Windows radial launcher. Hold a shortcut or a mouse side button, move toward an item, release to run it.

This replaces the earlier Electron and WPF versions. Do not reuse their architecture.

## 1. Scope

**In v1**
- Two triggers: keyboard chord and mouse side button, both hold-and-release
- One wheel with 8 fixed directions, and one level of submenus (up to 8 items each)
- Four action types: folder, browser profile, program, terminal
- Three themes, switchable live from the tray: Segments, Glass, Cards
- One JSON config file, reloaded on save
- Tray icon and optional start with Windows
- Settings page in the browser, opened from the tray (added after milestone 7)

**Not in v1**
- Installer, import/export, auto-update
- Different wheels per active app
- Terminal in the folder currently open in File Explorer
- Real background blur (Glass uses a translucent fill)
- Nested submenus

**Priorities, in order:** never break normal keyboard or mouse input, open instantly, look good.

## 2. Stack

- Rust stable, 2024 edition, target `x86_64-pc-windows-msvc`
- `windows` crate for all Windows APIs
- Direct2D + DirectWrite for drawing, DirectComposition for the transparent overlay
- `serde` + `serde_json` (with `preserve_order`) for config
- Tray icon and notifications through `Shell_NotifyIconW`
- No web UI for the wheel, no UI framework, no async runtime. The settings page is the one exception: plain HTML, CSS and JavaScript in the exe, shown by the user's own browser
- Small helper crates are fine for embedding the manifest and icon, and for logging. Ask before adding anything else

**Build**
- One exe with no console window (`windows_subsystem = "windows"`), static C runtime
- Manifest: PerMonitorV2 DPI awareness, `asInvoker` (never elevated)
- Keep `panic = "unwind"`: the hook callbacks depend on it (section 4)

**Budget:** under 30 MB of private memory when idle. Measure it in milestones 0 and 7.

## 3. Structure

```
radialdeck/
├─ Cargo.toml                   workspace
├─ crates/
│  ├─ core/                     no Windows APIs, #![forbid(unsafe_code)], fully testable
│  │  └─ src/
│  │     ├─ config/             models, parsing, validation
│  │     ├─ interaction/        wheel and trigger state machines
│  │     └─ layout/             WheelLayout trait, RadialLayout, CardsLayout
│  └─ app/
│     ├─ build.rs               manifest and icon
│     ├─ assets/icons/          built-in SVG icons
│     ├─ assets/settings/       the settings page
│     └─ src/
│        ├─ main.rs             startup, single instance, message loop
│        ├─ input/              hooks, SendInput replay
│        ├─ overlay/            window, composition, positioning
│        ├─ render/             Direct2D device, text, shadows, icons
│        ├─ themes/             segments, glass, cards
│        ├─ actions/            one module per action type
│        ├─ settings/           local server for the settings page, file dialogs
│        ├─ config_watch.rs
│        └─ tray.rs
```

A theme is a layout (positions and hit-testing) plus a painter (drawing). Triggers, menu data, state and actions know nothing about themes. Segments and Glass share `RadialLayout` with different radii. Cards has its own layout.

**Threads**
- **Hook thread:** hooks, trigger state machine and its message loop
- **UI thread:** overlay, drawing, tray, config
- **Worker thread:** runs actions, so a slow launch never freezes the wheel. Initialize COM on it

The hook thread sends events to the UI thread with `PostMessageW`. No locks shared with slow code.

**Unsafe code:** keep it in thin wrappers around Windows calls, each block with a `// SAFETY:` comment. Release handles, hooks and GDI objects through `Drop`.

## 4. Interaction

### Triggers

Use `WH_KEYBOARD_LL` and `WH_MOUSE_LL` hooks on a dedicated thread with its own message loop. `RegisterHotKey` is not enough because it does not report key release.

**Hook rules**
- The callback only updates a small state and posts a message. No I/O, no launching, no UI work. Windows can silently remove a slow hook.
- Ignore events that the app injected itself (tag them through `dwExtraInfo`).
- Wrap the callback body in `catch_unwind`. On a panic, log it, reset the trigger and pass the event on. A panic must never cross the Windows boundary or block input.
- Swallow only what the trigger owns. Everything else goes to `CallNextHookEx`.

**Keyboard** (default `Ctrl+Alt+Space`)
- Opens on key down and commits when the main key (Space) is released.
- Swallow the main key's down, auto-repeat and up events while the chord is active.
- **AltGr must not trigger it.** On AZERTY, AltGr is reported as Left Ctrl + Right Alt, so typing `|` then a space could open the wheel. Only accept Left Alt.
- Before running the action, wait until the modifiers are released, for 300 ms at most, so the launched app does not receive them.

**Side button** (default `XButton2`, Forward)
- Swallow the button down and start a pending state.
- Open the wheel after 180 ms (a timer on the hook thread), or as soon as the pointer moves more than 12 px.
- If the button is released before the wheel opens, replay a normal click with `SendInput`, so Back/Forward still works.

### While open

| Input | Result |
|---|---|
| Pointer in the center dead zone | Cancel state |
| Pointer toward an item | Item highlighted, chosen by angle, no need to touch it |
| Pointer past a group's outer edge | That group locks and its submenu takes the pointer |
| Pointer back inside the main ring | Submenu selection clears |
| Release on an item | Close, then run |
| Release on a group itself, or in the center | Close, do nothing |
| `Esc` or right click | Close, do nothing (swallow the event) |

The submenu is displayed as soon as its group is highlighted, before the pointer reaches it.

Only one trigger can be active at a time. Session lock, display change or a config reload while open closes the wheel without running anything.

### Overlay window

- Borderless, transparent, topmost, not in the taskbar or Alt+Tab
- Styles: `WS_POPUP` with `WS_EX_NOACTIVATE`, `WS_EX_TOOLWINDOW`, `WS_EX_TOPMOST` and `WS_EX_NOREDIRECTIONBITMAP`
- Never takes focus: show it with `SW_SHOWNOACTIVATE` and answer `WM_MOUSEACTIVATE` with `MA_NOACTIVATE`
- Draw with Direct2D into a composition swap chain with premultiplied alpha, shown through DirectComposition
- Use grayscale text antialiasing. ClearType looks wrong on a transparent surface
- Create the window and device once at startup and keep the window hidden. Do not recreate them on each open
- Recreate the graphics device if it is lost (driver update, sleep, GPU change)
- Redraw only when the state changes or during the fade. No permanent render loop
- Draw shadows once into a cached bitmap, per theme and DPI
- Centered on the cursor, on the cursor's monitor. Position it in physical pixels with `SetWindowPos`
- Near a screen edge, shift the wheel so it fits and move the cursor to its new center
- Open: 120 ms fade, using the composition visual's opacity. Close: immediate. No animation if Windows animations are turned off
- Target: visible in under 50 ms after the open event

## 5. Menu

Items are keyed by direction, so a theme change never moves them.

| Direction | Default |
|---|---|
| up | Folders (group) |
| right | Browser (group) |
| down | Programs (group) |
| left | Terminal (group) |
| upLeft, upRight, downRight, downLeft | Favorites (direct actions) |

Any direction can hold a group, an action or nothing. An empty direction selects nothing.

## 6. Actions

Launch programs with `std::process::Command` and pass arguments one by one with `.arg()`, never as a concatenated string. Expand environment variables in all paths with `ExpandEnvironmentStringsW`.

Use `ShellExecuteExW` for folders, `.lnk` shortcuts and packaged apps, and as a fallback when a program needs elevation (error 740).

**Folder:** open `path` with `ShellExecuteExW`. If it does not exist, show a tray notification.

**Browser**
- `browser`: `brave`, `chrome` or `edge`. Find the exe through the `App Paths` registry key, with an optional `exe` override.
- Launch with `--profile-directory=<profile>` and the optional `url`.
- `profile` is the folder name (`Default`, `Profile 1`), not the display name. The mapping is in the browser's `Local State` file, under `profile.info_cache`.

**Program**
- `path`, optional `args`, `workingDirectory` and `ifRunning`: `focus` or `new`.
- Default is `focus`, or `new` when `args` is set.
- To focus: go through visible, non-cloaked, unowned top-level windows in z-order and match the process's full exe path. Restore the window if minimized. If none is found, launch it.
- Also accept packaged apps through `shell:AppsFolder\<AUMID>` (launch only).

**Terminal**
- Run `wt.exe -d <path>`, with optional `command` and `shell` (`pwsh` or `powershell`, default `powershell`).
- With a command: `wt.exe -d <path> <shell> -NoExit -Command <command>`.
- `;` separates commands for `wt`, so escape it as `\;`. Remove a trailing backslash from the path, except for a drive root.
- If `wt.exe` is missing, start the shell directly in that folder.

**Foreground:** Windows can refuse to let a background app bring a window to the front. Test this in milestone 0. If refused, inject a tagged, empty `SendInput` event just before `SetForegroundWindow`. Do not use `AttachThreadInput`.

Every failure gives a tray notification with the item name and the reason. Never fail silently.

## 7. Config

Location: `%APPDATA%\RadialDeck\config.json`

```json
{
  "version": 1,
  "theme": "segments",
  "startWithWindows": false,
  "triggers": {
    "keyboard": { "enabled": true, "keys": "Ctrl+Alt+Space" },
    "mouse": { "enabled": true, "button": "XButton2", "holdMs": 180, "movePx": 12 }
  },
  "accents": { "segments": "#FFB224", "glass": "#4C9BFF", "cards": "#1F4FD8" },
  "menu": {
    "up": {
      "label": "Folders", "icon": "folder",
      "items": [
        { "label": "Documents", "action": { "type": "folder", "path": "%USERPROFILE%\\Documents" } }
      ]
    },
    "right": {
      "label": "Browser", "icon": "globe",
      "items": [
        { "label": "Personal", "icon": "user", "action": { "type": "browser", "browser": "brave", "profile": "Default" } }
      ]
    },
    "down": {
      "label": "Programs", "icon": "grid",
      "items": [
        { "label": "Notepad", "action": { "type": "program", "path": "%WINDIR%\\System32\\notepad.exe" } }
      ]
    },
    "left": {
      "label": "Terminal", "icon": "terminal",
      "items": [
        { "label": "Home", "action": { "type": "terminal", "path": "%USERPROFILE%" } }
      ]
    },
    "upLeft": { "label": "Downloads", "icon": "download", "action": { "type": "folder", "path": "%USERPROFILE%\\Downloads" } }
  }
}
```

**Rules**
- An entry has either `items` or `action`, never both.
- Maximum 8 items per group. More is a validation error.
- `icon` is a built-in icon name or a path to an `.ico`, `.png` or `.exe`. Load images with WIC and exe icons with `IShellItemImageFactory`, then cache them.
- Without `icon`, a program uses its own exe icon, a browser item uses the browser's icon, and the others use the icon for their action type.
- On first run, generate this file and fill the Browser group from the profiles found in the `Local State` files.
- Reload on save, with a 300 ms debounce. If the file is invalid, keep the last valid config and notify with the location of the error.
- When the app changes the theme or startup setting, update only that value, write to a temp file, then replace the original. Ignore the reload caused by its own write.

## 8. Themes

Sizes are in device-independent pixels from the wheel's center. Text is always horizontal. Up is -90°, and each main item covers 45°.

### Segments (default)

| Element | Value |
|---|---|
| Center disc | radius 64, `#15171A` |
| Main wedges | radius 72 to 170, `#202327`, 4 px gaps |
| Submenu wedges | radius 176 to 252, 26° each, `#30343A` |
| Selected main item | accent fill, text `#15171A` |
| Selected submenu item | white fill, text `#15171A` |
| Group marker | 5 px accent band on the wedge's outer edge |
| Text | `#F1F2F4`, semibold, 14 main, 15 submenu |
| Dead zone / submenu starts | 64 / 172 |

Icon above label in the main ring, label only in the submenu.

### Glass

| Element | Value |
|---|---|
| Disc | radius 168, `#12151B` at 90%, 1 px white border at 14% |
| Main items | 56 px circles at radius 118, `#272C36`, 24 px icon |
| Submenu items | 48 px circles at radius 232, 26° apart, `#1A1E26`, 20 px icon |
| Submenu labels | 12 px, white on a `#12151B` rounded chip, under each circle |
| Selected item | accent fill, icon `#0B0E13` |
| Group marker | 6 px dot at radius 157 |
| Dead zone / submenu starts | 50 / 165 |

The main ring has no permanent labels. The center shows the selected label, so it must update instantly.

### Cards

| Element | Value |
|---|---|
| Center | 40 px white circle with a close icon |
| Cards | 156 × 44, radius 10, white, border `#AAB3C0`, text `#1A1F28` at 14 px |
| Card centers | up/down (0, ∓128), left/right (∓188, 0), diagonals (±160, ±68) |
| Submenu | white list, 172 wide, radius 12, 36 px rows |
| Selected card or row | accent fill, white text |
| Group marker | `›` at the right of the card |
| Dead zone | 28 |

- The list opens outward: above the up card, below the down card, beside the left and right ones. For a group on a diagonal, use the left or right side.
- Main selection is the nearest card by angle. Inside the list, including a 10 px margin, selection is by row.

### Common to all themes

- Font: Segoe UI Variable, falling back to Segoe UI
- Center text (Segments and Glass): selected label, with a small hint below ("Release to open", "Keep going", "Cancel")
- For the two radial themes, center the submenu fan on its group's angle. The group stays locked while the pointer is within the fan plus 10° on each side
- Shorten long labels with an ellipsis
- Window bounds depend on the theme and the largest submenu, so nothing is ever cut off
- Choose black or white text on the accent color, whichever has the better contrast

## 9. Tray menu

- Theme ▸ Segments / Glass / Cards (check mark on the current one)
- Settings
- Edit config file
- Pause RadialDeck (removes the hooks)
- Start with Windows (`HKCU\...\Run`)
- Quit

Add the tray icon again when Explorer restarts (`TaskbarCreated` message). Allow a single instance only, using a named mutex. Write logs to `%LOCALAPPDATA%\RadialDeck\logs`: errors and lifecycle events only, **never keystrokes**.

### Settings page

- Served from `127.0.0.1` on a free port, started the first time Settings is chosen. The config decides which programs run, so every address starts with a random key and requests under another host name are refused
- Edits the whole config: menu, icons, theme, accents, triggers, start with Windows. The app checks it with the same rules as the file before writing it, and the normal reload applies it
- Refuses to overwrite changes made elsewhere since the page was loaded, unless the user saves again
- Files and folders are chosen in Windows' own dialogs, since a browser does not reveal full paths

## 10. Known limits

- When an elevated (admin) window is active, a normal app does not receive its input, so the wheel will not open there.
- Some full-screen games and anti-cheat tools can block or dislike global hooks. Use Pause.
- With the side button enabled, its normal click happens on release instead of on press.

## 11. Milestones

Stop after each milestone for a manual test.

| # | Deliverable | Done when |
|---|---|---|
| 0 | Spike: hooks, transparent Direct2D overlay, bring a window to the front | A hold shows an antialiased circle with text at the cursor, the active app keeps focus, Notepad can be brought to the front, and idle memory is measured |
| 1 | `core` crate: config models, validation, both state machines, `RadialLayout` | `cargo test` passes, with no UI |
| 2 | Segments theme with the real menu | Selection, submenus, cancel and screen edges work with both triggers |
| 3 | The four actions | Each works, including paths with spaces and accents, and failures notify |
| 4 | Tray, first-run config, live reload | Editing and saving the file updates the wheel, and an invalid file breaks nothing |
| 5 | Glass theme and live switching | Switching needs no restart and is remembered |
| 6 | Cards theme with `CardsLayout` | Same menu and same directions as the other themes |
| 7 | Polish: program icons, mixed DPI, startup option, logs | Final checklist passes |

## 12. Tests

`cargo clippy -- -D warnings` must be clean at every milestone.

**Unit tests (`core` crate)**
- Angle to direction at every wedge boundary, including the ±180° wrap
- Group lock and unlock, for submenus of 1, 4 and 8 items
- Trigger states: tap, hold, fast flick before the wheel is drawn, Esc, AltGr
- Config: valid, missing fields, more than 8 items, `items` with `action`, malformed JSON
- Cards list hit-testing on all four sides

**Final manual checklist**
- [ ] A quick click on the side button still goes Forward in a browser
- [ ] AltGr characters followed by a space type normally on AZERTY
- [ ] No modifier key stays stuck after using the wheel
- [ ] The active app never loses focus when the wheel is cancelled
- [ ] The wheel is correct on two monitors with different scaling
- [ ] The wheel is fully visible in all four screen corners, in every theme
- [ ] It still opens after sleep, screen lock and a full day of use
- [ ] The wheel still draws after sleep or a graphics driver restart
- [ ] The tray icon comes back after restarting Explorer
- [ ] CPU is close to 0% and memory is under 30 MB when idle
