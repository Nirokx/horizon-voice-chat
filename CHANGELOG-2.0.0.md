# Horizon Voice Chat 2.0.1

- **Works on Nightly 2026-11-22 and 2026-12-04 from one file.** The `.hmod` now carries `uses.json`
  (made by `cargo horizon-mod build`), the list of API items the mod uses, so the launcher builds it on
  any Nightly where those items are unchanged. Checked with `horizon-stage fits`: fits 11-22 (`f1bb66f`)
  and 12-04 (`8c40222`), 391 items each.
- Internal renames so Horizon's API scan doesn't mistake the mod's own types for the API's
  (`Reader`/`Writer` → `PacketReader`/`PacketWriter`, `Draw::Text` → `Draw::Label`). No behaviour change.
- Includes the Linux ALSA fix.
- **New default keys: mute (U) and voice chat off/on (Y).** 2.0.0 used J and K, which Customizable
  Player Models also uses, so picking a model muted the mic. Simple Voice Chat's own M and N are taken
  too, by World Map (open map, toggle minimap), and B by World Map's waypoints and Horizon's emotes.
  Menu (V), push to talk (Caps Lock) and whisper (unbound) are unchanged. Keys you set before stay as
  they were: reset them in **Options > Controls** if they are still J/K.
- **The on-screen status moved to the top right**, under the effect icons, so World Map's minimap (top
  left by default) no longer covers it.

# Horizon Voice Chat 2.0.0

Changes since 1.0.1. Port to the Horizon mod API (Nightly 2026-11-22) by Zeropainter2386; original mod
by Nirokx. Still an unofficial client for the Simple Voice Chat protocol, not affiliated with Simple
Voice Chat or Max Henkel.

## Install

- Needs Horizon launcher 0.2.108 or newer with **Nightly 2026-11-22** (`f1bb66f`), the newest
  nightly with an SDK (shown as Latest) as of 2026-12-03.
- Put `horizon-voice-chat-2.0.0.hmod` in `%APPDATA%\horizon\horizon-native-mods\`.
- On the launcher's Mods page, press Build and allow native code. You don't build the game yourself:
  the launcher compiles only the mod against Horizon's prebuilt SDK.
- You no longer need `opus.dll`, libopus, or any other install.

## Changed

- **New mod format.** It is now a native `.hmod` that uses the Horizon mod API (`api = "0.2"`)
  instead of the `.hnmod` patch format that injected code into the game. It is pinned to Nightly
  2026-11-22, where 1.0.1 was pinned to `fdc87ae` (Nightly 2026-11-08).
- **Opus is built in.** It uses `rusty-opus`, a pure-Rust Opus encoder and decoder, at the same
  version the game uses. It no longer loads the system libopus at run time, which failed on most
  Windows machines.
- **Encryption is pure Rust.** Voice packets still use AES-128-GCM, now written over the `aes` crate
  instead of `ring`. The launcher refuses `ring` because the game already provides its native
  library. It passes the NIST GCM test vectors.
- **Keys are in Options > Controls.** They are listed with the game's own key bindings and changed
  there: menu (V), push to talk (Caps Lock), whisper (unbound), mute (J), and voice chat off/on (K).
  Push to talk and whisper read whether the key is held each frame, so Caps Lock works.
- **The settings page uses the mod API.** It is under Options > Mods > Horizon Voice Chat:
  activation mode, volumes, microphone gain, activation level, and protocol. Settings and device
  choices are kept in `config/voicechat/voicechat.txt` in the instance folder.

## Added

- **Device picker:** Mic and Speakers buttons in the V menu step through your audio devices. Also
  `/vc devices`, `/vc mic <n|default>` and `/vc speakers <n|default>`.
- **Overhead icons:** a talking, whispering, muted, voice-chat-off or disconnected mark above each
  player, next to their group label.

- **Builds on Linux.** On Linux (and the BSDs) the mod talks to ALSA directly, loading libasound
  when it starts, instead of going through cpal. The game already links its own `alsa-sys`, and the
  launcher refused to build a mod that brought a second copy, so 2.0.0 failed to build on Linux.
  PulseAudio and PipeWire work through ALSA's `default` device; `/vc devices` lists ALSA's devices
  (as `aplay -L` does). Windows and macOS still use cpal, unchanged. Reported by shu.n9ne on Discord.

- **Where other players are.** 1.0.1 read player positions from inside the game's multiplayer
  code, which the mod API doesn't expose: a client can only get its own player. 2.0.0 matches names
  in the Tab list to nearby players in the world, so voices still come from where players stand.

## Known limits

- **Pinned to one game build.** A native mod is built against one Horizon commit. When the nightly
  changes, the mod needs a manifest bump and probably a rebuild.
- **Positions need the Tab list:** a player is heard only when their Tab-list name matches their
  in-world name and they are within voice range of your camera.
- **No icons in the Tab list yet:** Horizon only added the hooks for this after 2026-11-24.
- **No SRV record lookup:** the voice port comes from the server, but the address is the one you
  connected with.
- **Protocol 2.7 (compatibility 21) is untested live.** The 2.6.x protocol (compatibility 20) is
  the one that has been tested.
- **Tested in game** on Nightly 2026-11-22, the newest nightly, with Java Simple Voice Chat players: voice both ways,
  Caps Lock push to talk, the talking icon, and the speakers picker. Not yet tested: choosing a
  microphone other than the default, and Linux audio in game (the ALSA code is tested against a
  real libasound, without a sound card).
