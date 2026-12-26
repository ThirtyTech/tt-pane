<img src="assets/tt-pane.svg" alt="tt-pane logo" width="96" height="96">

# tt-pane

A keyboard-first window position manager written in Rust, with a GPUI settings screen and native platform backends.

![Window-snapping illustration: Ctrl+Alt+1 snaps the active window to the left half, Ctrl+Alt+3 centers it at half width and height, and Ctrl+Alt+9 snaps it to the top-right quarter.](assets/window-snapping-preview.svg)

Snap the active window into place with a shortcut. Each illustration shows the monitor's usable work area, with the active window in green.

## Documentation site

The [Astro Starlight documentation site](docs-site/README.md) includes an animated position playground, light and dark themes, and the complete keybind reference. Run `npm ci` then `npm run dev` from `docs-site`, and open the printed local URL under `/tt-pane/`.

Every action targets the **active window on its current monitor**, using that monitor's work area. Windows spanning displays use the display with the largest overlap; an off-screen window uses the nearest display. The first Center press resizes the window to 50% of the work area's width and height and centers it on both axes. There is no primary-monitor assumption in the positioning engine.

See [CHANGELOG.md](CHANGELOG.md) for changes by release.

## Install

Download packages from [GitHub Releases](https://github.com/thirtytech/tt-pane/releases). Release packages become available after a matching version tag is published.

- **Windows x64:** in PowerShell, run the install script. It downloads the setup, verifies its checksum, installs silently with the defaults (no desktop or sign-in shortcut), closes a running tt-pane for an upgrade and starts tt-pane afterwards. Set `TTPANE_TASKS` to `desktopicon` for a desktop shortcut; upgrades otherwise keep your earlier choice. `TTPANE_VERSION` picks a release and `TTPANE_NO_LAUNCH=1` skips starting it.

  ```powershell
  powershell -ExecutionPolicy Bypass -c "irm https://github.com/ThirtyTech/tt-pane/releases/latest/download/install.ps1 | iex"
  ```

  Or run `tt-pane-vVERSION-windows-x64-setup.exe` yourself. It installs for your account without administrator rights, adds a Start menu shortcut, and offers an optional desktop shortcut. Launch tt-pane from Start, then open Settings from its tray menu. The portable ZIP can be unpacked anywhere instead.
- **macOS Apple Silicon:** open `tt-pane-vVERSION-macos-arm64.dmg` and drag **tt-pane** onto **Applications**. Open tt-pane from Applications, Launchpad, or Spotlight; it runs in the menu bar with no Dock icon and no terminal. On first launch macOS asks to let tt-pane control the computer: choose **Open System Settings** and turn on tt-pane under **Privacy & Security → Accessibility**. Settings opens and explains this until access is granted; shortcuts work as soon as it is on. Opening tt-pane again while it runs shows Settings. If the build is not notarized, macOS blocks the first launch: choose **Done**, then **System Settings → Privacy & Security → Open Anyway**. The CLI is the same executable: `/Applications/tt-pane.app/Contents/MacOS/tt-pane`.
- **Linux x64** (and the macOS command-line executable)**:** run the install script. It verifies the download's checksum and installs `tt-pane` into `~/.local/bin`; on Linux it also adds an app launcher and icon under `~/.local/share`. Set `TTPANE_VERSION` (such as `v0.2.0`) for a specific release, or `TTPANE_PREFIX` for another location (`/usr/local` with `sudo` for every user). Rerun it to upgrade; pass `--uninstall` to remove it. On macOS this installs only the bare executable for scripted use; the `.dmg` above is the app.

  ```sh
  curl -fsSL https://github.com/ThirtyTech/tt-pane/releases/latest/download/install.sh | sh
  ```

  Or extract the matching `.tar.gz` and run `./tt-pane`. It is a standalone executable, not a system package. See the platform prerequisites below; Linux requires its native libraries and a tray host.

Windows and Linux packages are unsigned; the macOS app is signed and notarized when the release has signing credentials, and signed ad hoc otherwise. Each release includes `SHA256SUMS.txt`; compare your download with `Get-FileHash -Algorithm SHA256` (Windows), `sha256sum` (Linux), or `shasum -a 256` (macOS).

Quit the existing tray instance before upgrading. On macOS, quit from the menu-bar icon and drag the new tt-pane onto Applications, replacing the old one; an ad-hoc-signed update may need Accessibility turned off and on again. On Windows, rerun the installer; deselecting a previously selected shortcut removes it. Uninstall through **Settings → Apps → Installed apps → tt-pane**. From PowerShell: `$env:TTPANE_UNINSTALL = '1'; irm https://github.com/ThirtyTech/tt-pane/releases/latest/download/install.ps1 | iex`. Your configuration in `%APPDATA%\tt-pane\config` is preserved. The installer does not change PATH; use the installed executable's full path for CLI commands. tt-pane starts at sign-in by default on every platform; turn it off in **Settings → General → Launch at login**. Uninstalling removes the sign-in entry. To remove a script install: `curl -fsSL https://github.com/ThirtyTech/tt-pane/releases/latest/download/install.sh | sh -s -- --uninstall`.

### Update from the tray

Choose **Check for updates…** from the tray or menu-bar icon (or Settings). tt-pane checks the latest stable GitHub release and shows whether a newer version is available. Choose **Update and restart** to download it, verify its SHA-256 checksum, install it, and restart with the same configuration. Save any settings edits first. Checks run quietly at startup and every eight hours while tt-pane is running; you can also check manually. When an update is found, the tray item changes to **Update and restart…**. Installation always requires your click; prereleases and older versions are never installed.

Windows installer copies keep their installation directory and shortcut choices; portable copies replace their executable in place. On macOS the app in Applications updates from the release's disk image and a standalone executable from its archive; Linux archive and `install.sh` installs update from the archive. The folder must be writable. Download or verification failures keep the app running and let you retry; failures after exit show a dialog and retain diagnostics in a `tt-pane-update-*` folder under your temporary directory. Debug builds can check releases but cannot install updates. On macOS and Linux the new version is checked and swapped in before tt-pane closes, and the previous version is restored if it doesn't start. An ad-hoc-signed macOS app or standalone executable may ask for Accessibility access again after updating.

For local packaging, release workflow details, and installer artwork, see [packaging/README.md](packaging/README.md).

## Run from source

Install a recent stable Rust toolchain, then:

```sh
cargo run --release
```

tt-pane starts in the system tray without a settings window. Open **Settings…** from its tray menu, click a shortcut to record a replacement, then **Save changes**. Escape cancels recording; the red ⊘ that appears when you hover a shortcut's row (or Backspace while recording) unassigns it. Settings is split into **Shortcuts**, **Snapping**, **Tiling**, **Focus** and **General** tabs; a dot marks tabs with unsaved changes, and **Reset defaults** and **Save changes** at the bottom apply to every tab. Changes are validated for duplicate actions and shortcuts. Native registration conflicts appear in the settings screen and the tray tooltip: a shortcut another application already owns is skipped and named, and the other shortcuts still register. Saving uses a temporary file in the same directory followed by replacement.

Closing Settings leaves the tray and shortcuts running. **Quit tt-pane** in the tray menu exits the app. `tt-pane settings` opens settings immediately when starting an instance. Only one tray instance runs per configuration: starting tt-pane (or `tt-pane settings`) again while it runs prints that it is already running and exits, so open Settings from the tray instead. Commands such as `tt-pane apply` still run alongside it. Reopening the macOS app from Finder, Launchpad, or Spotlight shows Settings in the running instance.

Hover over a keybinding row to animate **Position preview** to that action's initial placement. The green rectangle represents the window and the dark rectangle represents the monitor's usable space. The preview keeps the last hovered action when the pointer leaves. Clicking the shortcut button starts recording; hovering only changes the illustration.

Windows GUI builds do not allocate a console. When launched from a terminal (including `cargo run`), they attach to that terminal so **Ctrl+C quits tt-pane** the same way the tray's Quit does, with exit code 0 (a second Ctrl+C kills it if it doesn't respond). Launching from Explorer or a shortcut remains console-free; piped CLI output is preserved. macOS uses an accessory app with a menu-bar icon and no Dock icon. Linux uses the StatusNotifierItem D-Bus protocol; enable a tray host such as KDE, a Waybar tray module, or the GNOME AppIndicator extension. No GTK tray event loop is required.

Automatic configuration-file watching remains future work.

### Build prerequisites

- **Windows:** Visual Studio Build Tools with Desktop development with C++ and a Windows SDK. GPUI uses Direct3D. Run normally; elevated apps may reject changes from an unelevated process.
- **macOS:** Xcode and its command-line tools, including the Metal Toolchain (`xcodebuild -downloadComponent MetalToolchain` on Xcode 26). Grant the executable Accessibility access in System Settings → Privacy & Security → Accessibility. Rebuilding or moving an unsigned executable can require granting access again.
- **Linux:** a GPU driver supporting GPUI, compiler/build tools, pkg-config, and the development packages for fontconfig, FreeType, X11/XCB, XKB, and Wayland. On Ubuntu/Debian, start with:

```sh
sudo apt install build-essential clang cmake pkg-config libssl-dev libfontconfig1-dev libfreetype-dev libx11-dev libx11-xcb-dev libxcb1-dev libxcb-shape0-dev libxcb-xfixes0-dev libxkbcommon-dev libxkbcommon-x11-dev libwayland-dev libvulkan-dev
```

The command-line positioning tool can be built independently of GPUI:

```sh
cargo build --release --no-default-features
```

## Animated snapping

Snaps glide the window into place from wherever it is, snapped or not. Turn this off with **Settings → Snapping → Animation → Animate snapping**. Motion follows a fast-slow-fast curve over 160 ms (`[animation] duration_ms`, 50–1000). A window larger than its target shrinks early, so the application relayouts fewer times. Focusing an offset window in a centered group glides it into the center too. It is on by default; tiling moves stay instant. See the [configuration reference](docs-site/src/content/docs/configuration.md#animated-snapping).

## Experimental dock (Windows, macOS and GNOME)

Turn on **Settings → Dock → Show the dock** and save to add a panel along one edge of the primary monitor (bottom by default; top, left or right, 5–40% of the screen thick, 10% by default). The panel is only as long as its docked windows need, growing from the end you choose (**Fill from**), and disappears when nothing is docked. Dock the focused window with **Ctrl+Alt+D**, or drag a window onto the panel. Each docked window shows as a live preview, rendered at 1920×1080 just off the screen and kept up to date. Click a preview to bring that window into the Center position of the remaining screen; focusing any other window sends it back. To choose one from the keyboard, press **Ctrl+Alt+P**: the previews get numbers, **1**–**9** bring out that window, and the arrows or H/J/K/L step through the dock; **Esc** finishes. Ctrl+Alt+D on a docked window undocks it, as does dragging its preview off the panel (Windows and GNOME), and turning the dock off or quitting puts every docked window back; after quitting, the next start docks them again. On GNOME (X11 and Wayland) the tt-pane Shell extension draws the dock, so restart GNOME Shell once after turning it on (Alt+F2, r in X11, or log out and back in); pick mode works in X11 sessions only. On macOS (12.3 or later) the previews need Screen Recording access, which macOS asks for once the dock is on, and each docked window leaves a thin sliver at the screen's edge. It is off by default. See the [configuration reference](docs-site/src/content/docs/configuration.md#dock-experimental--windows-macos-and-gnome).

## Experimental automatic tiling

Turn on **Settings → Tiling → Tile windows automatically** and save (Windows, macOS, GNOME on Wayland and X11). Dwindle tiles existing and newly opened eligible windows on the current virtual desktop, Space or workspace, with a separate layout per monitor. It is off by default. Closing/minimizing a tile reflows its neighbors; moving or snapping a tile makes it floating. Turning tiling off leaves windows in place. Keep the tray running for automatic updates.

The new toggle-float, swap-left/down/up/right, toggle-split, split-grow/shrink, and toggle-tiling actions default to Win+Shift+H/J/K/L (swap), Win+Shift+F (float) and Win+Shift+O (split) and Win+Shift+G (toggle tiling), with grow/shrink unbound; all work through Settings shortcuts, `tt-pane apply`, and Herdr. On a tiled window, H/J/K/L navigates the tree (then other monitors), -/= changes the split ratio, and Up/Down moves the nearest horizontal boundary. Win+Shift+E enters resize mode: H/J/K/L or the arrows move the divider next to the focused tile in that direction (or the shared window edge with tiling off), I switches to sizing the focused window alone, Shift or Ctrl with H/J/K/L or an arrow moves one edge of the focused window alone by 5% of the work area, the way the key points (Shift the right edge with H/L and the bottom edge with J/K, Ctrl the left edge with H/L and the top edge with J/K), Ctrl+Z undoes the last resize for every window it moved, and Esc or Enter finishes. The same edge moves are the `trim-top`, `trim-bottom`, `trim-left`, `trim-right`, `extend-top`, `extend-bottom`, `extend-left` and `extend-right` actions, and Ctrl+Z is `undo-resize`, all unbound by default. With tiling off, Win+Shift+H/J/K/L still swaps the focused window with its nearest neighbor in that direction. See the [configuration reference](docs-site/src/content/docs/configuration.md) for options, runtime toggling, exclusions, and current limitations. Tiling also runs on macOS, GNOME Wayland (extension version 4) and X11 with an EWMH window manager, with tiling shortcuts unbound by default there.

## Default bindings

| Shortcut | Action |
| --- | --- |
| Ctrl+Alt+1 | Left half |
| Ctrl+Alt+2 | Right half |
| Ctrl+Alt+3 | Center at 50% width and 50% height |
| Ctrl+Alt+4 | Bottom left quarter |
| Ctrl+Alt+5 | Bottom center (bottom half) |
| Ctrl+Alt+6 | Bottom right quarter |
| Ctrl+Alt+7 | Top left quarter |
| Ctrl+Alt+8 | Top center (top half) |
| Ctrl+Alt+9 | Top right quarter |
| Ctrl+Alt+0 | Fill work area |
| Ctrl+Alt+- | Shrink width by 25% |
| Ctrl+Alt+= | Expand width by 25% |
| Ctrl+Alt+. (period) | Fill the last saved gap |
| Ctrl+Alt+Up | Move shared horizontal boundary up |
| Ctrl+Alt+Down | Move shared horizontal boundary down |
| Ctrl+Alt+H | Focus left |
| Ctrl+Alt+J | Focus down |
| Ctrl+Alt+K | Focus up |
| Ctrl+Alt+L | Focus right |
| Ctrl+Alt+D | Dock / undock window (Windows, macOS and GNOME; turn the dock on first) |
| Ctrl+Alt+P | Pick a docked window: 1–9, arrows or H/J/K/L bring one out; Esc finishes (Windows, macOS, GNOME on X11) |

The digit shortcuts use number-row keys (Digit0 through Digit9). The minus shortcut uses the `-` key; expansion uses the single key normally labeled `=` and `+`. **Shift is not required**. Ctrl+Alt+Shift+= also expands, unless that combination is explicitly assigned to another action. The recorder also supports distinct numpad keys when explicitly assigned. macOS uses the same Control+Option defaults; Command shortcuts can be recorded too. System and application shortcuts can reserve combinations; choose alternatives where needed. Some applications impose minimum window sizes, so requested bounds are not always achievable.

### Width adjustment

**Ctrl+Alt+-** reduces the current width by 25%; **Ctrl+Alt+=** increases it by 25%. Both preserve height and vertical position. The last matching placement supplies the anchor: left positions keep their left edge, right positions keep their right edge, and centered positions keep their midpoint. For a manually placed window, its horizontal position on the current monitor determines the anchor. Shrinking a bottom-left window moves only its right edge inward.

Repeated presses keep resizing, with no reset cycle. Expansion stops at the available monitor boundary for that anchor, and shrinking stops at the application's minimum width (at least one pixel). Steps are measured from the placed width, so shrinking and expanding undo each other: 1000 → 750 → 1000 pixels (and 1000 → 1250 → 1000). Adjust the shared percentage under **Settings → Snapping → Width change per press** (1–99%, default 25%). The two-dimensional growth controls below it apply only to repeated positioning shortcuts.

In Position preview, hover a placement first, then Shrink width or Expand width to see how the width changes for that placement. The preview uses the configured width percentage.

### Centered window groups (Windows)

Use **Ctrl+Alt+3** on two or more windows on the same monitor to form a group. The focused member returns to its saved centered size and position, including growth. Inactive members shrink to the first Center snap size (half the work-area width and height), and stagger left/right and down by up to **25% of the focused window's width and height** per step. Spacing compresses to fit the work area. Circular enrollment order keeps both sides populated. Selecting a window outside the group preserves its current layout and main window size. The main window shrinks only when another centered member on the same monitor takes over; groups on other monitors keep their layout.

**Ctrl+Alt+H/L** rotates through centered members with wraparound, including covered windows. Repeated L continues cycling; a single-member group stays put on a tap. Hold H/L for **400 ms** to exit to background edge-snapped windows on the same monitor. **J/K** leaves for background windows above/below, preferring the leftmost column. Clicking or Alt+Tabbing to a member restores its saved size while the tray app runs.

Only the Center action enrolls windows; manually placing a window in the middle does not. Manually moving/resizing a member, using another placement or width adjustment, changing its monitor/work area, or closing it removes it from the group. On Windows, a member that is minimized, maximized, hidden or on another virtual desktop keeps its place and rejoins once it is back where tt-pane left it (on GNOME these still remove it). Each removal is logged with its reason in `config.toml.centered.log` beside the configuration. Use Center again to rejoin. Repeated Center presses still grow the focused window and update its saved size. Each monitor has its own group.

CLI `apply center` and focus commands share the group state with the tray. Continuous mouse/Alt+Tab observation requires the tray app; standalone CLI processes only update groups when commands run.

### Directional focus

Tap **Ctrl+Alt+H/L** (release before **400 ms**) for regular navigation. Hold for **400 ms** from a background edge-snapped window to enter middle windows, including covered ones; when a centered group lies in that direction, the hold goes to its active member even if another floating window is nearer. From a floating window outside a group, a hold reaches background edge-snapped windows or a centered group. From a centered member, hold to exit to background edge-snapped windows on the same monitor. Holds fire once; release before holding again. If no candidate qualifies, focus stays put. Remapped horizontal focus shortcuts work the same way. Holds require the running tray app.

**Include middle windows in H/J/K/L navigation** in Settings defaults to **Off**, including for existing configurations. Outside a centered group, regular H/J/K/L and CLI focus navigate background edge-snapped windows. Turn it On to include floating and centered windows. Inside a centered group, H/L always rotates through its members. Spatial navigation chooses the nearest eligible window in a 90-degree cone and can cross monitors. A window straight beside the focused one, in its row or column, wins over a nearer diagonal one next to it. Equal-distance ties prefer the topmost window. Edge snaps fit inside the work area and touch an edge within two pixels. Several windows sharing a corner all count as edge-snapped, also after you resize them: those the dock panel pushed away from the edge, and those that only touch other snapped windows (at least two sides one gap away from them, or on a middle line of the work area). Explicit Center members remain middle windows even when grown to an edge.

When middle-window navigation is enabled, **Settings → Focus → Filter middle windows by visibility** optionally requires more than the **Minimum visible** percentage of a middle window's frame to be on-screen and uncovered. The filter defaults to Off and the percentage to 10% (range 0–99%). This applies to spatial navigation, not H/L rotation inside a group or hold-to-enter. Edge snaps remain reachable when covered. Minimized, hidden, cloaked, and utility windows stay excluded.

```toml
[focus]
include_middle_windows = false
visibility_filter_enabled = false
minimum_visible_percent = 10
lower_centered_windows = false
```

**Settings → Focus → Centered windows → Send to background** (`lower_centered_windows`, Off by default) puts centered windows behind all others when you focus a window snapped to a side or corner of the same monitor. Focus a centered window to bring it back to the front. It covers windows placed with the Center action, on Windows and GNOME on Wayland; following clicks and Alt+Tab requires the tray app.

Spatial navigation stays put when there is no candidate. Centered-group H/L wraps around. Saved growth and gap state is preserved.

### Focus glow (Windows)

Moving/resizing a window or using Vim-style focus navigation briefly highlights the target with a soft gradient glow. The cue fades in and out over 480 ms without taking focus or intercepting clicks. Repeated tray shortcuts replace the previous cue. In **Settings → Focus**, toggle **Highlight the focused window** or click **Glow color** to choose any color, then **Save changes**. It defaults to On with neutral off-white (`#F2F0E8`), including existing configurations.

The `[focus]` section also accepts `glow_enabled = true` and `glow_color = "#F2F0E8"` (six hex digits). CLI actions use the same settings and wait for the brief animation before exiting. The cue ends early if focus changes, the target moves again, or it becomes hidden/minimized. Other platforms retain these settings but do not render the glow.

The focus actions are editable in Settings and available as `tt-pane apply focus-left`, `focus-down`, `focus-up`, and `focus-right` (also with `--window HWND --json`). Existing configurations gain missing focus bindings on load; custom or explicitly disabled focus bindings remain unchanged. If a default key is already assigned to another action, the new focus action stays unbound so you can choose a key in Settings. Directional focus works on Windows, macOS and GNOME on Wayland; on macOS it targets standard windows on the current Space and needs Accessibility access, and on GNOME it targets windows on the active workspace through the tt-pane Shell extension. Centered groups rotate on Windows and GNOME. Hold gestures are Windows only. Other Linux sessions report that directional focus is not yet supported.

**Ctrl+Alt+Up/Down** moves the shared horizontal boundary by **25% of half the pair's combined height**, the same distance on every press, so shrinking and expanding undo each other from any split. With the bottom-left window selected, Up grows it upward and shrinks the window above: a 50/50 split becomes 62.5/37.5. Down shrinks the bottom window and grows the top window by the same pixel amount. With 800 pixels combined, each press moves 100 pixels: 400 grows to 500, then Down returns it to 400; a 300/500 split goes to 400/400 and back to 300/500. There is a **50/50 stop** in the middle: a press that would reach or cross equal heights lands on them instead, and another press continues past equal. Pressing the other arrow undoes the last press exactly, putting both windows back where they were, even when that press landed on the stop: a terminal under a window the dock squeezed, at 1031/825, goes to 928/928 and back to 1031/825. This holds for several presses in a row (Down Down Up Up) as long as neither window is moved in between. Odd combined heights give the bottom window the extra pixel. With the top window selected, Up shrinks it and grows the window below. Widths and the pair's outside edges stay fixed; any existing gap is preserved.

The neighbor must be visible, restored, on the same monitor, and directly above or below the selected window, with left and right edges each within the inner gap of the selected window's (at least 4 pixels). tt-pane accepts vertical spacing up to twice the inner gap (at least 16 pixels) and overlap up to the inner gap (at least 4 pixels). It excludes minimized, maximized, cloaked, desktop, and tool windows. If there are neighbors both above and below, the arrow chooses that side; with only one neighbor, both arrows adjust that pair. When no window pairs (nothing above or below, or a window of another width), Up and Down resize the selected window alone instead, by 5% of the work area per press: Up makes it shorter and Down taller, the same as resize mode's window-alone mode (I). Pressing the other arrow puts the window back exactly where it was before each press, so Down then Up, or Down Down Up Up, returns it to its starting size and position; this holds for every window-alone press, widths included, as long as the window hasn't been moved in between. Ambiguous neighbors produce an error without moving windows.

The boundary stops before either window reaches zero height. If an application rejects the requested size (for example, its minimum height), tt-pane attempts to restore both original bounds and reports the error. Successful paired adjustments clear saved growth/gap state to avoid reusing stale rectangles. Pairing currently requires Windows; on other backends Up and Down always resize the selected window alone.

The actions are editable in Settings and available as `tt-pane apply resize-up` / `tt-pane apply resize-down`, including `--window HWND --json` and Herdr actions. Older saved configurations preserve their bindings: record Ctrl+Alt+Up/Down for the two **Move shared boundary** actions in Settings, or reset defaults and save. These use a fixed 25% step independent of the width and repeated-growth settings. The preview shows the selected bottom-left window in green and its neighbor in blue.

### Fill a freed gap

After positioning and shrinking a window, select a **different window on the same monitor** and press **Ctrl+Alt+.** (period). tt-pane resizes and places that window into the space freed from the original position. For example, shrinking a 1000-pixel-wide bottom-left slot to 750 pixels leaves a 250-pixel-wide gap immediately to its right, at the same height. Repeated shrinking accumulates the freed space within that original slot.

One gap is remembered per monitor. Switching windows does not lose it; successfully filling it consumes it. If a centered window leaves two gaps, the larger side is selected, with the right side winning ties. A missing gap or selecting the source window reports an error without repositioning it. Use `tt-pane apply fill-gap --json` for the same operation from scripts or Herdr. The binding is editable in Settings; a numpad Multiply key can also be recorded.

To fill what is left of a corner without a saved gap, snap to that corner (see below). Gaps record tt-pane's own resizing operations, rather than scanning the desktop for empty space. tt-pane updates or clears them when it resizes/repositions their source, or places a window over the saved slot. Manual dragging, resizing, and closing windows outside tt-pane are not monitored; make a fresh width adjustment to update the gap. A monitor work-area change requires a new gap. Application minimum sizes can constrain how closely a destination fits.

### Snap beside a window in a corner

When another window takes up part of a corner, snapping to that corner fills the free part first. Press the same shortcut again to take the whole corner; further presses grow the window as below. For example, narrow a top-left window to half its width, select another window and press **Ctrl+Alt+7**: it goes beside the first one, and a second press covers the corner. Move it away, by shortcut or mouse, and snapping it back starts with the free part again.

This works for the four corners, whichever way the first window was resized, because tt-pane looks at where windows are when you press. The window takes the largest free rectangle, with the usual gaps, and stays clear of the dock. The whole corner is used straight away when nothing in it is free, or when the free part is under a fifth of the corner's width or height. Windows floating over the corner, centered windows, and anything behind a window that covers the whole corner don't count. Halves, Center and Fill work area are placed as usual, and so are all snaps while automatic tiling is on.

### Repeated shortcuts

Press the same positioning shortcut again on the same window to grow it. By default, each repeat multiplies its width and height by **1.15**, with **three growth steps** before returning to the original placement:

**Place → 115% → 132.25% → 152.0875% → original placement → repeat.** Percentages describe dimensions, not area; dimensions round to the nearest pixel.

Corners stay anchored: bottom left grows upward and to the right. Left/right halves grow inward horizontally; top/bottom halves grow inward vertically. Center starts at 50% width and 50% height, grows equally in every direction, and resets to that centered size. For example, Center after a left-half snap reduces the full height to half height. Growth is capped at the current monitor's available work area, so an already full dimension stays full. Fill work area remains full throughout the cycle.

In **Settings → Snapping**, use **Growth per press** (1–100%) and **Steps before reset** (0–20), then **Save changes**. Zero steps disables growth. Changing the action, target window, monitor work area, or growth settings starts a new cycle. Moving or resizing the window externally also starts a new cycle (allowing two pixels for platform rounding). There is no timeout between presses.

Tray shortcuts, `apply`, Herdr actions, and GNOME shortcuts share the same cycle for a configuration file. State is stored in `<config-path>.cycle.json`, with a separate `.cycle.lock` file to serialize concurrent invocations. Deleting the state file resets the cycle. Failed native requests do not advance it. Windows and macOS store observed bounds; X11/Wayland store requested bounds because their operations are asynchronous, so compositor-imposed bounds can restart a cycle.

## Platforms and limits

| Platform | Window control | Global shortcuts |
| --- | --- | --- |
| Windows | Win32 `GetForegroundWindow`, `MonitorFromWindow`, `GetMonitorInfoW`, `SetWindowPos`; DWM visible-frame correction and per-monitor DPI context | Native `RegisterHotKey` through `global-hotkey` |
| macOS | Accessibility AX focused-window position/size, `NSScreen.visibleFrame`; conversion from Cocoa to AX coordinates | Native Carbon registration through `global-hotkey` |
| Linux X11 | EWMH active-window/move-resize messages, RandR monitors, monitor-specific partial panel struts | X11 key grabs through `global-hotkey` |
| Wayland / GNOME | Bundled GNOME Shell extension over session D-Bus; focused window's frame and current-monitor work area | GNOME custom keyboard shortcuts, registered by tt-pane |
| Wayland / KDE, Sway, Hyprland, other compositors | **Not supported.** Use an X11 session | Not supported |

Wayland does not offer a universal API to reposition another application's windows. Native Wayland windows cannot be controlled through the X11 backend. GNOME is the only supported Wayland desktop; tiling compositors such as Sway and Hyprland already manage window placement and focus themselves. Exit fullscreen before positioning on GNOME or macOS. On X11, the window manager must implement EWMH move/resize and RandR 1.5 monitor enumeration. Panels exposing only legacy struts are not yet accounted for.

### GNOME on Wayland

GNOME doesn't let applications move other applications' windows, so tt-pane ships a small GNOME Shell extension (`packaging/gnome/tt-pane@thirtytech.net`) that reads and moves the focused window on request over the session bus. Click **Set up GNOME** (Settings → General) or **Save changes** in Settings, or run:

```sh
tt-pane gnome setup
```

This installs or updates the extension under `~/.local/share/gnome-shell/extensions/`, enables it, and registers tt-pane's bindings as GNOME custom keyboard shortcuts (Settings → Keyboard → Custom Shortcuts) that run `tt-pane apply`. Only entries named `tt-pane-*` are written or removed; your own custom shortcuts are kept. GNOME loads a newly installed extension at the next login, so log out and back in once. A release build re-registers the shortcuts at startup so they follow the running executable. Directional focus and centered-group rotation work through the extension; holding a focus key does nothing extra, since GNOME shortcuts only report presses. Paired vertical resizing isn't available on Linux yet, so those bindings aren't registered.

GNOME shortcuts embed the executable's absolute path, so run setup again after moving the executable. They support letters, number-row and numpad digits, function keys, arrows, and common navigation keys; other physical keys report an explicit error. The shortcuts run tt-pane directly, so the settings window need not stay open.

## Configuration and CLI

The default file is:

- Windows: `%APPDATA%\tt-pane\config\config.toml`
- macOS: `~/Library/Application Support/tt-pane/config.toml`
- Linux: `${XDG_CONFIG_HOME:-~/.config}/tt-pane/config.toml`

Existing installations continue using their previous `stile` configuration directory when it contains `config.toml` and the new `tt-pane` configuration does not exist. This preserves custom shortcuts and adjacent saved placement state. Explicit `--config` paths are unchanged.

The settings screen displays the resolved path. Use `--config PATH` for a different file. A missing file uses defaults; an invalid existing file returns an error instead of overwriting it. Omitted actions appear disabled in the UI. An empty shortcut disables an action.

```toml
version = 1

[growth]
percent = 15
steps = 3

[width_resize]
percent = 25

[[bindings]]
action = "left"
shortcut = "Ctrl+Alt+1"

[[bindings]]
action = "top-left"
shortcut = "Ctrl+Alt+7"

[[bindings]]
action = "shrink-width"
shortcut = "Ctrl+Alt+-"

[[bindings]]
action = "expand-width"
shortcut = "Ctrl+Alt+="

[[bindings]]
action = "fill-gap"
shortcut = "Ctrl+Alt+."
```

```sh
tt-pane apply top-left
tt-pane apply center
tt-pane apply shrink-width
tt-pane apply expand-width
tt-pane apply fill-gap
tt-pane config
tt-pane --config ./my-config.toml
```

`apply` acts immediately on the current foreground window and reads the configuration's resize options (or defaults when the file is absent). It does not require GPUI, a tray instance, or global key registration. Repeated positioning commands advance the same growth cycle; width commands resize continually. Use `--config PATH` to select a configuration and its independent state. Older files without `[growth]` use 15% and three steps; missing `[width_resize]` uses 25%. Existing bindings are preserved: add the two width bindings above, record them in Settings, or reset defaults to enable them in an older file. GNOME shortcuts include the selected configuration path and the shifted-plus alias when available.

## Executable plugin interface

The root `herdr-plugin.toml` follows [Herdr’s executable plugin contract](https://herdr.dev/tui/docs/plugins/): an argv command per action, without a shell wrapper or plugin SDK. It declares all ten positions, two width adjustments, gap filling, two shared-boundary adjustments, the window-alone sizing and edge pulls, undoing a resize, and a build step for the standalone CLI. For a local checkout:

```sh
cargo build --release --locked --no-default-features --target-dir target/plugin
herdr plugin link /absolute/path/to/tt-pane
herdr plugin action invoke dev.tt-pane.top-left
```

Build before linking: `plugin link` does not run build commands. Herdr executes relative commands from the plugin root; Windows resolves the executable’s `.exe` extension. Herdr pane IDs identify terminal panes, not OS windows. These actions position the foreground desktop window on the machine running the plugin; they do not reposition remote client windows over SSH. Use Herdr’s plugin keybindings to invoke them within Herdr. The manifest is tested against the CLI action inventory; installation/invocation inside Herdr still needs integration testing.

For scripts and test runners:

```sh
tt-pane actions
tt-pane apply top-left --json
# Windows only: target a decimal HWND without changing focus.
tt-pane apply bottom-right --window 123456 --json
```

`actions` returns a JSON object with `schema_version: 1` and an `actions` array of `id`/`title` pairs without accessing the desktop. `apply --json` returns one JSON object with `schema_version`, `ok`, `action`, `window` (null for foreground), and `error`. Exit code 0 means the native request succeeded, 1 means execution failed, and 2 means invalid CLI arguments. Argument errors use Clap’s stderr diagnostics, not JSON. Success acknowledges the backend request; compositors or application minimum sizes may constrain the resulting geometry. Handles are transient and must be refreshed if a window closes.

## Icon and tray lifecycle

`assets/tt-pane.svg` is the editable window-grid mark. PNG, multi-resolution ICO, ICNS, and macOS template tray assets are included. Windows embeds the ICO; macOS uses a template icon that adapts to the menu bar. Regenerate raster assets with Pillow and `python scripts/generate_icons.py`.

GPUI 0.2.2 normally exits after closing its last Windows/X11/Wayland window. The pinned, vendored dependency adds an opt-in `keep-alive` feature so settings can be destroyed while the tray keeps running. See `vendor/README.md` for the exact changes. No hidden GPUI window is created at startup.

## Native tests without Computer Use

Command-level tests spawn the actual binary and verify JSON and exit codes. On Windows, tests create hidden disposable windows, invoke all ten positioning commands and their growth/reset cycles for every attached monitor, and read back bounds with Win32. They also repeatedly shrink/expand bottom-left, bottom-right, and centered windows, verifying width-only changes and maximum-width clamping. Two-window tests fill gaps from 25%/50% reductions, leave the source untouched, reject source-window fills, and reject consumed gaps without changing bounds or state. Each press is a separate CLI process. Paired-resize tests briefly show a disposable neighbor without activation, verify both windows and successive Up/Down steps, and reject missing/hidden neighbors. Native constraint tests verify rollback when either window rejects its size. Tests do not activate windows, inject input, or move user windows. This was verified against four attached monitors (784 command-level bounds checks).

An opt-in Windows GPU/desktop test verifies windowless tray startup and closing Settings while keeping the process alive:

```sh
cargo test --test tray_lifecycle -- --ignored --nocapture
```

The lifecycle test briefly creates its own settings window, closes it with a native message, and terminates only its own child processes. macOS and Linux tray rendering/lifecycle still require runtime validation on those platforms.

## Structure and validation

- `crates/tt-pane-platform/src/geometry.rs`: shared placement math and monitor selection.
- `crates/tt-pane-platform/src/tiling.rs`: pure dwindle/BSP layout engine; `src/tiling.rs`: tiling polling, shared state, and tiling actions for Windows, macOS and GNOME Wayland.
- `config.rs`: versioned TOML, validation, atomic save.
- `positioning.rs`: shared repeated-action cycles, persisted baseline and cross-process locking.
- `shortcuts.rs`: native shortcut lifetime, conflict handling, and GNOME accelerator conversion.
- `crates/tt-pane-platform/`: native Windows, macOS, X11, and GNOME adapters, plus Windows icon/console interop. The application reexports geometry and platform APIs at their existing paths.
- `ui.rs`: GPUI settings, shortcut recorder, preview, save/error feedback.

```sh
cargo fmt --all --check
cargo test --workspace --locked
cargo test --workspace --locked --no-default-features
cargo clippy --workspace --locked --all-targets --all-features -- -D warnings
```

Tests cover secondary/negative-origin monitors, spanning/off-screen selection, centering, odd pixel dimensions, configuration persistence, duplicate validation, GNOME shortcut registration, and native Windows shortcut conflicts. Platform-specific runtime behavior still needs validation on physical macOS and Linux desktops; compiling a backend is not a substitute for that testing.

References: [GPUI](https://gpui.rs/), [EWMH](https://specifications.freedesktop.org/wm/latest-single/), [KWin scripting API](https://develop.kde.org/docs/plasma/kwin/api/).

## Rust safety boundary

The application package forbids unsafe Rust through Cargo's `unsafe_code = "forbid"` lint and explicit `#![forbid(unsafe_code)]` attributes on its library, executable, build script, and integration tests. These restrictions apply to our application code; dependencies such as GPUI still contain unsafe implementations.

`tt-pane-platform` exposes safe functions and denies unsafe code by default. Only its private Windows/macOS modules and feature-gated native test helpers allow it. Unsafe operations must be explicit and have `SAFETY:` explanations, enforced by Clippy. Portable geometry forbids unsafe entirely; the Linux adapters inherit the platform crate's default denial.

Windows icon setup borrows a native window handle for the duration of synchronous calls. Window positioning accepts opaque OS identifiers and handles invalid windows as errors; DPI awareness is restored by a thread-bound guard, including on early returns and unwinding. Handles can still expire or be reused by the OS, so explicit targeting does not establish a persistent window identity.

macOS position/size helpers bind each native AX type tag to `CGPoint` or `CGSize`, check Core Foundation object types before interpreting Accessibility results, and adopt Create/Copy references exactly once. The native signatures and type checks follow Apple's [AX value](https://developer.apple.com/documentation/applicationservices/1462933-axvaluegetvalue) and [AX element type](https://developer.apple.com/documentation/applicationservices/1460085-axuielementgettypeid) APIs. macOS unit tests cover typed round trips and rejection of mismatched/non-AX values without requiring Accessibility permission.

The `test-support` feature is enabled by the application's dev-dependency only. It keeps native test mechanics inside the same safety boundary while integration tests exercise the real executable through safe entry points. It is not enabled by normal application builds. Use workspace-wide validation to include the extracted geometry tests and platform-specific tests.
