# Settings page design

The old page was a Dioxus port: a sidebar with one item ("Image Updates") next to a card of
four tiles and an Update button. This design starts over from what someone holding a
controller in front of a TV can actually change, and from what the server's admin allows.

## Permissions

Wolf UI is a drop-in replacement for the original Wolf UI, which had no settings. So settings
are off unless the admin turns them on, one capability at a time, in the Wolf UI app's `env`
in Wolf's `config.toml`:

```toml
env = [ "WOLF_UI_SETTINGS=device,sounds,update,pairing" ]
```

| Name | Section | Default |
| --- | --- | --- |
| `device` | This device: controller type, mouse speed, scroll speed | off |
| `sounds` | Sound: interface sounds | off |
| `pairing` | Pair a device: approve a new Moonlight client by PIN | off |
| `update` | Updates: pull the Wolf UI image | off |

- With nothing listed the profiles screen has no cog, and `screens::navigate` refuses the
  settings route. One capability is enough for the cog.
- A capability that isn't listed leaves no trace: no section, no greyed-out row, nothing to
  focus. A player can't tell what the admin left out.
- Parsing never fails. Names are split on commas or whitespace, case-insensitive; an unknown
  name is skipped with a warning naming the valid ones. The resulting set is logged at startup.
- `WOLF_UI_SETTINGS_ENABLED=true` (the old single switch) means `device,sounds,update`. Pairing
  decides who can stream from the server, so nothing turns it on except its own name. There is
  no `all` keyword for the same reason. If `WOLF_UI_SETTINGS` is set the old switch is ignored.
- Admin documentation lives in the crate README. The page itself never mentions env vars,
  image names or tags.

In code ([`src/permissions.rs`](../src/permissions.rs)) each capability is a zero-sized grant
token (`DeviceGrant`, `SoundsGrant`, `UpdateGrant`, `PairingGrant`) with a private
constructor; `Permissions` holds an `Option` of each. The page draws a section only from its
token (`if let Some(grant) = permissions.pairing { pairing_section(s, grant, ..) }`), and every
action behind a section takes the token (`load_device`, `save_device_choice`,
`set_ui_sounds`, `load_wolf_ui_image`, `update_wolf_ui_image`, `pairing::load_requests`,
`pairing::submit_pin`). A screen that forgets the check doesn't compile.

## What is real

Every row is backed by Wolf's API or by Wolf UI itself.

| Setting | Backed by | Persistence |
| --- | --- | --- |
| Controller type | `controllers_override` on this device's paired client (`POST /api/v1/clients/settings`) | Wolf's `config.toml`, per client |
| Mouse speed | `mouse_acceleration` on the same client | Wolf, per client |
| Scroll speed | `v_scroll_acceleration` and `h_scroll_acceleration` (written together) | Wolf, per client |
| Interface sounds | `crate::audio` blips | `preferences.json` |
| Pair a device | `GET /api/v1/pair/pending`, `POST /api/v1/pair/client`, `GET /api/v1/clients` | Wolf's `config.toml` (paired clients) |
| Wolf UI update | `docker/images/pull` for the Wolf UI app's image | Docker |

Wolf finds this device's client through `WOLF_SESSION_ID`. Saved settings come from
`GET /api/v1/clients`; the settings this session is using come from the session itself.

**Changes apply the next time you connect.** Wolf saves client settings to its config, but a
running session keeps the copy it started with (`input_handler.cpp` and `create_new_joypad`
read `session.client_settings`). The page says this once, on the row it is true for: when a
row's saved value differs from the session's, the row's help line is replaced by "Applies the
next time you connect". The page used to also say it in the section header on every visit;
that line was always there, so it stopped meaning anything, and it doubled the row note. The
note takes the help line's place, so a row never grows when it appears. It is derived from
Wolf's data, not a local flag, so it is also right after a `config.toml` edit or a restart.

### Pairing

Moonlight on a new device asks Wolf to pair and shows a 4-digit PIN. Wolf lists the request
(client IP plus a one-time secret) until someone hands it the PIN.

1. The section lists the waiting clients by IP, each with an "Enter PIN" action. With none it
   shows one row, "No devices waiting", with the one hint a player needs ("In Moonlight on the
   new device, pick this server to get a PIN.") and a "Check again" action.
2. A opens the shared PIN dialog with the digits shown, not masked: the PIN is on another
   screen in the room, and seeing it is how you catch a typo. Pair is disabled until four
   digits are in; a fifth is ignored.
3. Pair sends the PIN. Wolf answers as soon as it has passed the PIN on, before the handshake
   checks it, so Wolf UI notes the paired clients before sending and then looks for a new one
   (every 500 ms, 6 s at most, inside the one request task). Meanwhile the button reads
   "Pairing…" with a spinner and keeps focus; digits, Cancel and Back are ignored.
4. The outcome is a toast and the dialog closes, focus back on the list:
   - **Device paired** — "192.168.1.42 can start streaming now."
   - **Pairing didn't finish** — "Check the PIN and pair again from Moonlight." (a wrong PIN;
     Wolf has dropped the request, so Moonlight must start over)
   - **That request has expired** — Wolf no longer knows the secret (HTTP 500 "Invalid pair
     secret").
   - **Couldn't reach Wolf** — "Nothing was paired. Try again." The PIN was never sent.

No polling while idle. The list loads when the page opens, after each attempt, on "Check
again", and when Wolf's event stream reports `wolf::core::events::PairSignal` while the
settings page is open. That stream is the profiles screen's lobby listener, which keeps running
under settings (settings is only reachable from profiles), so pairing adds no connection.

### Considered and dropped

- **Stream summary** (resolution, refresh, audio, client IP). Nothing on it can be changed and
  no player needs it to pick a controller type. Removed with its code.
- **Automatic updates note** ("Automatic updates are off (WOLF_UI_AUTOUPDATE)") and the image
  reference under the update row. Admin facts; they are in the README and the logs.
- **Motion controller override.** Depends on motion routing in Wolf that hasn't landed.
- **Per-slot controller types.** One type is written to all 16 slots; a mixed `config.toml`
  reads "Custom".
- **Button prompt style override.** Controller type fixes both the game and the prompts.
- **Run UID/GID, app state folder.** Admin settings that can break the client's storage.
- **Paired clients list and unpair.** Wolf only knows clients by certificate hash, and
  unpairing from the TV could cut off the device you're using.
- **End session.** Already in the profiles and apps headers.

### Preference file

Local preferences live in `$XDG_CONFIG_HOME/wolf-ui/preferences.json`, or
`/home/retro/.config/wolf-ui/preferences.json`: Wolf bind-mounts `/home/retro` persistently in
every app container, while `$HOME` is `/root` here and dies with the container. One small JSON object (`{"ui_sounds": true}`), read
once after the first frame, written only when the player changes a preference (temp file plus
rename). Unknown keys are ignored. Without the `sounds` grant the file is still read, so an
admin who removes the switch keeps the last choice.

## Layout

One centred column of sections, like a console's settings app. The shell header puts Back and
the title on the column's left edge (`settings::column_left`), so the page reads as one column.

```
               [<]  Settings

                THIS DEVICE
               ┌──────────────────────────────────────────────────────┐
               │ Controller type                         Automatic  › │
               │ The controller games see when you connect a pad      │
               ├──────────────────────────────────────────────────────┤
               │ Mouse speed                               Faster   › │
               │ Applies the next time you connect                    │
               ├──────────────────────────────────────────────────────┤
               │ Scroll speed                              Default  › │
               └──────────────────────────────────────────────────────┘
                SOUND
               ┌──────────────────────────────────────────────────────┐
               │ Interface sounds                           On  (●──) │
               └──────────────────────────────────────────────────────┘
                PAIR A DEVICE
               ┌──────────────────────────────────────────────────────┐
               │ 192.168.1.42                           [ Enter PIN ] │
               └──────────────────────────────────────────────────────┘
                UPDATES
               ┌──────────────────────────────────────────────────────┐
               │ Wolf UI                        [ Check for updates ] │
               └──────────────────────────────────────────────────────┘

 (footer)                                  ↕ Navigate   Ⓑ Back   Ⓐ Change
```

- Column: capped at 1040 pt at 1080p (`ui::list::column_max_width`), centred, never closer than
  48 pt to the window edge (24 pt below `sm`). On a phone-sized window rows go full width.
  Sizes are designed at 1920×1080; resolution scaling is owned by the app-wide scaling work.
- Sections: a 14 pt uppercase muted heading, then a card of rows with hairline dividers. No
  section captions: each row says what it is.
- Rows: at least 88 pt, a 20 pt semibold title, the trailing element on the title's line, and
  one muted line under it at most.
- Trailing elements: a value and chevron for choice rows; a switch plus "On"/"Off" for toggles;
  a button-shaped label for action rows ("Check for updates", "Enter PIN", "Try again") so a
  row whose point is pressing looks pressable; a status word ("Up to date") when the answer is
  the point; a spinner plus a word while busy. The action label is drawn at rest only. The row
  is the one focus target and its focus look is the shared one (`ui::interactive`).

## Controls

Every row is one focusable target. A, Enter, Space, click and tap do the same thing.

| Row | Press | Trailing |
| --- | --- | --- |
| Controller type, Mouse speed, Scroll speed | Opens a picker | Current choice and chevron |
| Interface sounds | Flips it and saves | Switch plus "On"/"Off" |
| A pairing request (its IP) | Opens the PIN pad | "Enter PIN" |
| No devices waiting / pairing list error | Loads the list again | "Check again" / "Try again" |
| Wolf UI | Pulls the image | See below |

The Wolf UI row: "Check for updates" (nothing tried yet), "Download" (the configured image isn't
on the server), "Updating 63%" with a spinner and progress bar (a press does nothing), "Up to
date", "Update ready" with "Starts the next time you connect.", or "Try again" with "Couldn't
download the update.". A failed lookup shows "Couldn't check for updates." with "Try again";
Wolf's message goes to the log. The footer's Confirm hint is the row's action ("Check for
updates", "Check again", "Enter PIN").

The **picker dialog** uses the shared modal. Each option is a full-width row; the current one
has a check and gets focus. Picking saves, closes, and returns focus to the row. Cancel, B,
Escape, mouse Back and a scrim tap close it without saving. **Saving** is optimistic: the row
shows the new value with a spinner and ignores presses until Wolf answers; on failure the old
value comes back with a toast.

## Focus order

Strictly one column, top to bottom, over the granted sections only: device rows, Interface
sounds, pairing rows, Wolf UI.

- **Entering from the cog** focuses the first row that can act, every visit: Controller type,
  else Interface sounds, else the first pairing row, else the update row. When nothing granted
  is ready yet, the shared fallback applies; a late load never steals focus.
- **Up** from the first row goes to the header Back button. **Down** from Back lands on the
  first row: Back sits on the column's edge, so the first row is straight below it. (With a
  centred column and a left-aligned header, the geometric search picked a lower row inside its
  60° cone.) **Down** from the last row stays put. Nothing wraps.
- **Left/Right** do nothing inside the column (Left reaches Back through the shared region
  fallback). Rows don't act as steppers.
- **Back** closes an open picker or PIN pad (not while Wolf is answering a PIN), otherwise
  leaves for Profiles. Focus returns to the cog.
- In the PIN pad the D-pad walks the keypad, then Down reaches Cancel/Pair. Keypad cells are
  equal thirds whatever the labels measure, so Down from 8 lands on 0.

## States

| Section | Loading | Error | Empty / unavailable |
| --- | --- | --- | --- |
| This device | Three placeholder rows with real titles | A retry row | Not streaming: "Device settings are available while streaming from Moonlight." |
| Pair a device | One placeholder row | A retry row | "No devices waiting" row |
| Updates | One placeholder row | "Couldn't check for updates." row | |

Loads start when the page is entered, only for granted sections, and never stack. Leaving the
page keeps the data, so re-entering shows it at once while a refresh runs.
