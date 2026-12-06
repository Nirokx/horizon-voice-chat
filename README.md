# Horizon Voice Chat

A native Horizon mod (Minecraft 26.3, **Horizon Nightly 2026-11-22**, `f1bb66f`) that is a client for
the [Simple Voice Chat](https://github.com/henkelmax/simple-voice-chat) protocol. It uses the same
protocol as the Java mod, so on any server with the voice chat mod or plugin you can talk with players
who play on the regular Java launcher with Simple Voice Chat.

Original mod by **Nirokx**. Version 2.0.0 ports it to Horizon's mod API (a `.hmod` the launcher builds
against its prebuilt SDK) by **Zeropainter2386**. See [CHANGELOG-2.0.0.md](CHANGELOG-2.0.0.md).

## Install

1. Use Horizon launcher **0.2.108 or newer** and select **Nightly 2026-11-22** (the newest nightly with an SDK, shown as Latest, as of 2026-12-03). If the launcher can't
   download the SDK from GitHub, start it with the SDK mirror from the Horizon Discord
   (`HORIZON_SDK_BASE`); the launcher still checks the SDK against Horizon's release signature.
2. Put `horizon-voice-chat-2.0.0.hmod` in the game folder's `horizon-native-mods/`
   (`%APPDATA%\horizon\horizon-native-mods\` on Windows).
3. On the launcher's Mods page press **Build** and allow native code. Only the mod is compiled; you
   don't build the game.

Nothing else to install: Opus is built in (pure Rust), so no libopus or `opus.dll`.

## What it does

- **Menu (V)**: the connection's status, microphone and voice chat on/off, push to talk or voice
  activation, voice volume, microphone gain and activation level (with a live meter), the
  **Mic** and **Speakers** devices, and the server's groups: **Join** (a password group asks for its
  password), **Leave**, and **New group**.
- **Talking**: hold **Caps Lock** (push to talk), or switch to voice activation. Voices come from where
  players stand: quieter with distance, panned left or right.
- **Keys** (Options > Controls): menu (V), push to talk (Caps Lock), whisper (not bound), mute the
  microphone (U), voice chat off/on (Y).
- **Above players**: their group name, and an icon when they talk, whisper, are muted, have voice chat
  off or are disconnected.
- **On screen** (top right, under the effect icons): connecting, talking or whispering, muted, voice chat off, your group, and
  who is talking.
- **`/vc`**: `status`, `mute`/`unmute`, `off`/`on`, `mode ptt|voice`, `volume <0-200>`,
  `volume <player> <0-200>`, `gain <10-500>`, `threshold <dB>`, `groups`, `join <group> [password]`,
  `leave`, `create <name> [password] [normal|open|isolated]`, `devices`, `mic <n|default>`,
  `speakers <n|default>`. The server's own `/voicechat` command works too.
- **Settings** (Options > Mods > Horizon Voice Chat): activation, microphone, voice chat, volumes,
  gain, activation level, protocol, status on screen, group names above players.

Both Simple Voice Chat protocols are supported: **2.6.x** (compatibility version 20) and **2.7** (21).
Automatic asks with 2.6.x only; for a 2.7 server set Settings > Protocol to 2.7.

## Known limits

- Pinned to Nightly 2026-11-22 (`f1bb66f`): a newer nightly needs the `[native]` pins in
  `horizon-mod.toml` and `compatibility.json` moved, and probably a rebuild.
- The mod API gives a client only its own player, so other players' positions come from matching
  Tab-list names to players in the world near the camera.
- No voice icons in the Tab list yet (the hooks for that came after 2026-11-24).
- No SRV lookup: the server address is the one you connected with.
- 2.7 servers are untested live.

## Not affiliated

This is an unofficial project. It is not made, endorsed or supported by Max Henkel or the Simple
Voice Chat project; please don't report its problems to them. "Simple Voice Chat" is named to say
which mod and plugin it works with.

## Where the protocol code comes from

This is **not** a clean-room implementation. The mod was written with an AI coding assistant
(Claude Code), which read [Simple Voice Chat's source](https://github.com/henkelmax/simple-voice-chat)
on GitHub (its packet classes, `AudioChannel`, `MicThread` and some config defaults) to implement the
protocol. No code is copied verbatim (this is Rust, Simple Voice Chat is Java), but the protocol and
audio code follow Simple Voice Chat's implementation, and comments name its classes. Simple Voice Chat
is "Copyright (c) Max Henkel - All Rights Reserved". If you are its author and want this changed or
taken down, open an issue and it will be.

## Build from source

The launcher builds the mod itself from the `.hmod`. To make one:

```sh
python3 tools/package.py --check-lock <launcher data>/native/prebuilt-package/Cargo.lock --install
```

`Cargo.lock` is committed on purpose: the launcher's build refuses any library version the game
doesn't lock, so it is the game's lock trimmed to this mod, and `tools/verify_lock.py` checks it
(version, checksum and dependency edges). Add a crate only if the game's lock has it, and never one
whose native library the game already links (`ring`, for one).

To type-check or run the engine's tests outside the launcher, point the `horizon-mod-api` path in
`Cargo.toml` at an unpacked copy of the f1bb66f SDK (the launcher keeps it in `.horizon/sdk/`), then
`cargo check` and `cargo test -p voicechat-engine`.

## Layout

- `horizon-mod.toml`: id, version, the `[native]` pins
- `src/lib.rs`: the mod-API hooks (packets, ticks, frame, HUD, keys, commands, settings, the menu)
- `src/engine/`: the mod's own crate, with its unit tests
  - `proto.rs`: Simple Voice Chat's packets, both versions; `buf.rs`: `FriendlyByteBuf`
  - `crypt.rs`: AES-128-GCM over the `aes` crate; `opus.rs`: Opus via `rusty-opus`
  - `net.rs`: the UDP connection and the mic thread; `mix.rs`: jitter buffers, distance, panning
  - `audio.rs`: microphone and speakers (cpal on Windows and macOS, ALSA loaded at run time on Linux) and device choice; `store.rs`: saved settings
  - `ui.rs`: the menu; `labels.rs`, `icons.rs`: what shows above players; `lib.rs`: the session, keys, HUD, `/vc`
- `assets/voicechat/lang/en_us.json`: key and setting names
- `tools/package.py`, `tools/verify_lock.py`: make the `.hmod`, check the lock

## Tested

- Engine unit tests (22): packets of both versions, the AES-GCM NIST vector and a round trip, Opus
  encode and decode of a tone, the mixer, the session, the group display and the menu.
- In the game on Nightly 2026-11-22 (the newest, as of 2026-12-03) against a server with Simple Voice Chat: the mod builds from the
  `.hmod` in the launcher, connects, the menu, settings and `/vc` work. Voice works both ways with
  Java Simple Voice Chat players: Caps Lock push to talk is heard on the Java side, Java players are
  heard with the talking icon above them, and choosing the speakers in the menu works.
- Not tested yet: 2.7 servers live, and choosing a microphone other than the default.

## License

MIT, see [LICENSE](LICENSE), for the parts that are this project's own work. Simple Voice Chat itself is
not covered by this license and remains its author's, including whatever of its design the protocol
code follows (see above).
