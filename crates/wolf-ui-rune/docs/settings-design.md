# Settings page design

The old page was a Dioxus port: a sidebar with one item ("Image Updates") next to a card of
four tiles and an Update button. Entering it focused the sidebar item, which did nothing
useful, and the only thing on the page was an admin action. This design starts over from what
someone holding a controller in front of a TV can actually change.

## What is real

Every row below is backed by Wolf's API or by Wolf UI itself. Nothing is decorative.

| Setting | Backed by | Who it helps | Persistence |
| --- | --- | --- | --- |
| Controller type | `controllers_override` on this device's paired client (`POST /api/v1/clients/settings`) | A player whose pad shows up as the wrong type in games (wrong button prompts, no gyro). Moonlight on Android reports most pads as unknown, which Wolf turns into an Xbox pad. | Wolf's `config.toml`, per paired client |
| Mouse speed | `mouse_acceleration` on the same client | A player using a mouse or trackpad on a desktop or PC game | Wolf, per client |
| Scroll speed | `v_scroll_acceleration` and `h_scroll_acceleration` (always written together) | The same player, for scroll wheels and trackpads | Wolf, per client |
| Interface sounds | `crate::audio` (the navigate, select and back blips) | A player on headphones or sharing a room who finds the blips annoying | `preferences.json` (see below) |
| Wolf UI update | `docker/images/pull` for the image of the Wolf UI app (as before) | The admin | Docker |
| Automatic updates (read-only) | `WOLF_UI_AUTOUPDATE` | The admin, to see why updates are or aren't automatic | Container env |
| Stream summary (read-only) | This session's `StreamSession`: resolution, refresh rate, audio channels, client IP | A player asking why the picture is soft, and an admin finding the device | None |

Wolf finds this device's client through `WOLF_SESSION_ID`: Wolf UI already looks up its own
session with `sessions().by_client_id(session_id)` when it launches apps. Saved settings come
from `GET /api/v1/clients`. The settings this session is using come from the session itself.

**Changes apply the next time you connect.** Wolf saves client settings to its config, but a
running session keeps the copy it started with: `input_handler.cpp` reads
`session.client_settings` for mouse and scroll, and so does `create_new_joypad` for controllers.
The page says this up front, and a row whose saved value differs from the session's value says
"Applies the next time you connect" in warning colour. A row can be in that state after a change
here, after an edit to `config.toml`, or after a Wolf UI restart. It is derived from Wolf's data,
not from a local flag.

### Considered and dropped

- **Motion controller override.** Wolf's docs say it depends on motion routing in
  `create_new_joypad` that hasn't landed yet. A setting that does nothing is worse than none.
- **Per-slot controller types.** Wolf stores one type per controller slot. A couch rarely mixes
  pad types from one device, and four or more rows of slots is configuration, not play. The
  page writes one type to every slot (`MAX_CONTROLLERS = 16`, Moonlight's limit). When
  `config.toml` has a mix, the row reads "Custom" until someone picks a value.
- **Button prompt style override.** The footer already follows the pad gilrs sees, and inside
  Wolf that pad is the virtual one Wolf created from the controller type. A separate glyph
  setting would be a second source of truth. Controller type fixes both the game and the
  prompts.
- **Run UID/GID, app state folder.** These are for admins and can break the client's storage.
  They don't belong on a TV.
- **Paired clients list and unpair.** Wolf only knows clients by certificate hash, so the list
  would be a column of numbers. Unpairing from the TV could also cut off the device you're
  using.
- **Pending pair requests (PIN pairing).** This is real and could be useful: approve a new
  Moonlight client from the couch with the existing numpad. It's an admin flow with its own
  security questions, so it's listed under open questions instead of built.
- **End session.** It already lives in the header of the profiles and apps screens.

### Preference file

Local preferences live in `$XDG_CONFIG_HOME/wolf-ui/preferences.json`, or
`$HOME/.config/wolf-ui/preferences.json` without `XDG_CONFIG_HOME`. That directory is the
container's persistent home and is kept separate from the image cache another agent is adding.
The file is one small JSON object (`{"ui_sounds": true}`). Missing or unreadable means defaults.
It's read once when services start, after the first frame, and written only when the player
changes a preference (temp file plus rename, so a crash can't leave half a file). Unknown keys
are ignored, so older and newer builds can share the file.

## Layout

One vertical list of sections in one scrolling column, centred, like a console's settings app.
There is no sidebar: with three short sections, a sidebar is a second focus column that hides
content behind an extra press.

```
 [<]  Settings                                              (shell header)

      THIS DEVICE
      1920 × 1080 at 60 Hz · Stereo · 192.168.1.20
      Saved in Wolf for this device. Changes apply the next time you connect.
     ┌───────────────────────────────────────────────────────────────────┐
     │ Controller type                                     Automatic   › │
     │ Which pad games see when you connect a controller                 │
     ├───────────────────────────────────────────────────────────────────┤
     │ Mouse speed                                           Default   › │
     ├───────────────────────────────────────────────────────────────────┤
     │ Scroll speed                                          Default   › │
     └───────────────────────────────────────────────────────────────────┘

      SOUND
     ┌───────────────────────────────────────────────────────────────────┐
     │ Interface sounds                                       On  (●──) │
     │ Short sounds when you move, select and go back                    │
     └───────────────────────────────────────────────────────────────────┘

      WOLF UI
      Automatic updates are off (WOLF_UI_AUTOUPDATE).
     ┌───────────────────────────────────────────────────────────────────┐
     │ Update Wolf UI                                       [Installed] │
     │ ghcr.io/games-on-whales/wolf-ui · main                            │
     │ ███████████████░░░░░░░░  63 %     (only while updating)           │
     └───────────────────────────────────────────────────────────────────┘

 (footer)                         ↕ Navigate   Ⓑ Back   Ⓐ Change
```

- Column: left-aligned under the header title with the header's side padding (48 pt, 24 pt
  below `sm`), capped at 1040 pt (1280 pt at `xl`, 1600 pt at `2xl`/3840). On a phone-sized
  window rows go full width.
- Rows: at least 88 pt tall (100 at `xl`, 120 at `2xl`), a 20 pt semibold title (24 and 30 at
  `xl` and `2xl`). The value sits on the title's line at 18 pt, with a chevron for choice rows
  or a switch plus an "On"/"Off" word for toggles, so colour never carries meaning alone. The
  muted description and any note run the full width below, so their wrapping never depends on
  the value's width.
- Sections: a 14 pt uppercase muted heading (with letter spacing), an optional muted
  description, then a card of rows with hairline dividers.
- Focus: the shared `ui::focusable_tx` ring and wash. Rows don't restyle focus.

## Controls

Every row is one focusable target. A, Enter, Space, click and tap all do the same thing, so no
input path is special.

| Row kind | Press | Value shown |
| --- | --- | --- |
| Choice (Controller type, Mouse speed, Scroll speed) | Opens a picker dialog | Current choice, or "Custom (1.3×)" for a value set outside the presets |
| Toggle (Interface sounds) | Flips it on the spot and saves | Switch plus "On"/"Off" |
| Action (Update Wolf UI) | Starts the pull | Status badge: Installed, Not installed, Up to date, Downloaded (starts next session), Update failed |

The **picker dialog** uses the shared modal (`ui::dialog_with_footer_sized`). Its title is the
setting and its description is the help line. Each option is a full-width row; the current one
has a check mark and gets focus when the picker opens. Picking an option saves it, closes the
picker, and puts focus back on the row that opened it. Cancel, B, Escape, mouse Back and a scrim
tap all close it without saving.

The presets are Slower 0.5×, Default 1×, Faster 1.5× and Fastest 2× for both speeds, and
Automatic, Xbox, PlayStation and Nintendo for controller type.

**Saving** is optimistic. The row shows the new value at once with a spinner in place of the
chevron. It keeps focus but ignores presses until Wolf answers, so focus never drops. On failure the old value comes back and a toast
says "Couldn't save <setting>. Try again." Interface sounds saves locally and can't fail visibly
(a write error is logged).

## Focus order

Strictly one column, top to bottom:

1. Controller type, Mouse speed, Scroll speed. While loading these rows show their real title
   and description with a placeholder for the value, and aren't focusable. After a load
   failure their place holds one full-width retry row.
2. Interface sounds.
3. Update Wolf UI. After a load failure, a full-width retry row takes its place.

Retry is a row, not a small button at the end of a message. A small target at the far right of
a wide column loses to the header Back button in the geometric search, so Up from the next row
would skip it.

- **Entering from the cog** focuses the first focusable row: Controller type, or Interface
  sounds when this device's settings are loading, failed, or unavailable. It never focuses the
  header. Each visit re-runs the entry focus, like the old page.
- **Up** from the first row goes to the header Back button (geometric focus, as on every
  screen). **Down** from the last row stays put. Nothing wraps and nothing traps.
- **Right** has no target and does nothing. **Left** goes to the header Back button through
  the shared engine's region fallback, as on every other screen. Rows don't hijack Left and
  Right as steppers, because that would make the D-pad behave differently here than everywhere
  else.
- The shared focus engine treats a candidate that overlaps the origin across the direction of
  travel as straight ahead. Without that rule, Down from the header Back button skipped the
  first full-width row: its centre is far to the right, and the second row's centre fit the
  60° cone better.
- **Back** (B, Escape, mouse Back, the header arrow) closes an open picker, otherwise leaves
  settings for Profiles in one step. Focus returns to the cog.
- Scrolling follows focus with the shared 16 pt scroll margin. Read-only text (stream summary,
  auto-update note) sits above focusable rows in its section, so focusing the section's first
  row brings it into view.
- Placeholders keep the same height as real rows, so a late load never shifts the focused row.
  A late load never steals focus either.

## States

| Section | Loading | Error | Unavailable |
| --- | --- | --- | --- |
| This device | Three loading rows; "Checking this device…" stands in for the summary line, so nothing below moves when the data lands | A retry row: "Couldn't load this device's settings from Wolf." | Not in a Moonlight session (no `WOLF_SESSION_ID`, or Wolf has no session for it): inline notice "Device settings are available while streaming from Moonlight." Not focusable. |
| Sound | Always ready | | |
| Wolf UI | One loading row | A retry row: "Couldn't check for updates" with Wolf's message | |
| Update in flight | | | The row stays focusable but ignores presses, shows a spinner, the percent and a progress bar, and the footer drops its Confirm hint |

Both loads start when the page is entered and never stack: one request per resource at a time.
Nothing polls. Leaving the page leaves the data in place, so re-entering shows it at once while
a refresh runs.
