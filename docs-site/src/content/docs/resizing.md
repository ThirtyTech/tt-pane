---
title: Resize & refine
description: Learn anchored growth, width adjustments, gap filling, and paired vertical resizing.
---

## Repeat to grow

Press the same positioning shortcut on the same window to cycle through:

**Place → 115% → 132.25% → 152.0875% → original placement.**

These percentages describe each dimension relative to the initial placement, not area. Each repeat multiplies width and height by 1.15, rounded to pixels and capped at the monitor work area. A full dimension stays full.

Corners stay anchored. Bottom left grows upward and right; left and right halves grow inward; center grows around its midpoint. Fill work area stays full throughout the cycle.

In **Settings → Snapping → Repeat shortcut to grow**, adjust **Growth per press** (1–100%) and **Steps before reset** (0–20). Zero steps disables growth. Changing action, window, monitor work area, or growth settings starts a new cycle. External moves or resizes also reset it, allowing two pixels for platform rounding. There is no timeout.

## Snap beside a window in a corner

When another window takes up part of a corner, snapping to that corner fills the free part first:

1. Snap a window to the top left and make it narrower or shorter, with a shortcut or the mouse.
2. Select another window and press **Ctrl + Alt + 7**. It takes the free part of the corner.
3. Press it again to take the whole corner. Further presses grow it as above.

Move the window away and snap it back, and it starts with the free part again. All four corners work this way.

The window takes the largest free rectangle, with the usual gaps, and stays clear of the dock. It takes the whole corner straight away when nothing in it is free, or when the free part is under a fifth of the corner’s width or height. Windows floating over the corner, centered windows, and anything behind a window that covers the whole corner don’t count. Halves, Center and Fill work area are placed as usual, and so are all snaps while automatic tiling is on.

## Adjust only the width

**Ctrl + Alt + -** shrinks the current width by 25%; **Ctrl + Alt + =** expands it by 25%. Height and vertical position stay fixed.

The last matching placement supplies the anchor: left positions keep the left edge, right positions keep the right edge, and centered positions keep the midpoint. A manually placed window’s horizontal position determines its anchor.

Width adjustments do not cycle or reset. Expansion stops at the monitor boundary; application minimum widths can stop shrinking. Steps are measured from the placed width, so shrinking and expanding undo each other: **1000 → 750 → 1000 pixels**.

Change the shared percentage in **Settings → Snapping → Width adjustment → Width change per press** (1–99%). It is separate from repeated-placement growth.

## Fill the gap

1. Position a window, for example in the bottom-left quarter.
2. Shrink its width with **Ctrl + Alt + -**.
3. Select a **different window on the same monitor**.
4. Press **Ctrl + Alt + .** (period) to fill the freed space.

A 1000-pixel-wide slot reduced to 750 pixels leaves a 250-pixel-wide gap to its right. Repeated shrinking accumulates space in the original slot. One gap is remembered per monitor; successfully filling it consumes it. For a centered window, the larger gap wins, with the right side winning ties.

Gaps come from tt-pane’s own resizing, not a scan of empty desktop space. Manual dragging, resizing, or closing outside tt-pane is not monitored: make a fresh width adjustment to update the gap. Selecting the source window or filling without a saved gap reports an error without repositioning it.

## Move a shared boundary — Windows

**Ctrl + Alt + ↑ / ↓** moves a shared horizontal boundary by 25% of half the pair’s combined height. Every press moves it the same distance, so shrinking and expanding undo each other: from a 300/500 split, Up then Down returns to 300/500.

With the bottom window selected, Up grows it upward and shrinks its neighbor. A 50/50 split becomes 62.5/37.5. Down reverses the direction. With the top window selected, Up shrinks it and grows the bottom window.

There is a **50/50 stop** when approaching or crossing equal heights; another press continues past it. Pressing the other arrow undoes the last press exactly, stop or not, so ↓ then ↑ always puts both windows back where they were, as long as neither was moved in between. Widths, outside edges, and existing gaps stay fixed. The step is independent of the width and growth settings.

The neighbor must be visible, restored, on the same monitor, and directly above or below the selected window. Its left and right edges may each be a few pixels off, and the two may overlap by a few pixels, as DPI rounding and app frames leave them: up to the inner gap, and at least 4 pixels. The space between them can be up to twice the inner gap, and at least 16 pixels. With neighbors on both sides, the arrow chooses the side; with one neighbor, both arrows adjust that pair.

When no window pairs (nothing above or below, or a window of another width, for example), Up and Down resize the selected window alone instead, by 5% of the work area per press: Up makes it shorter and Down taller, as in resize mode's window-alone mode (I). Pressing the other arrow puts the window back exactly where it was before each press: Down then Up returns it to its starting size and position, as long as it hasn't been moved in between. Ambiguous neighbors produce an error. If an application refuses the size, tt-pane attempts to restore both original bounds and reports the error. Successful adjustments clear saved growth and gap state.

## Move one side of a window

In resize mode (**Win + Shift + E**), hold **Shift** or **Ctrl** to move one edge of the selected window by 5% of the work area, the way the key points. The other edges and the neighboring windows stay where they are.

| Hold | H / L or ← / → | J / K or ↓ / ↑ |
| --- | --- | --- |
| **Shift** | Right edge left / right | Bottom edge down / up |
| **Ctrl** | Left edge left / right | Top edge down / up |

Opposite keys take each other back: with Shift held, H then L returns the right edge to where it was. Without Shift or Ctrl, the same keys move the edge the window shares with its neighbors, so those resize too.

With tiling on, moving one side of a tile takes it out of the layout, and the other tiles fill its place. Ctrl + Z puts it back.

## Undo a resize

In resize mode (**Win + Shift + E**), **Ctrl + Z** undoes the last resize. Every window that resize moved goes back, so when moving a shared edge pushes a neighbor, both return to where they were. Press it again to go further back, up to 32 resizes. It doesn't matter which window is selected.

- **What it undoes:** everything the resize mode keys do, and the same moves from other shortcuts, such as **Ctrl + Alt + ↑ / ↓**, or from `tt-pane apply`. Snaps and **Ctrl + Alt + - / =** aren't included.
- **Tiles:** the split goes back to its earlier position, and a tile that Shift or Ctrl took out of the layout returns to its place.
- **If a window was moved since:** nothing moves and tt-pane says why. The next press goes on to the resize before it. Closed and minimized windows are skipped.
- **Maximized windows:** resizing one restores it first, and undo doesn't maximize it again.

Ctrl + Z is only taken while resize mode is on, so your apps keep their own undo the rest of the time. To undo without entering the mode, assign a shortcut to **Undo last resize** in Settings, or run `tt-pane apply undo-resize`.
