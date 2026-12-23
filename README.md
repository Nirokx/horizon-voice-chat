# Horizon Voice Chat

A native Horizon mod (Minecraft 26.3) that is a client for the
[Simple Voice Chat](https://github.com/henkelmax/simple-voice-chat) protocol. It uses the same
protocol as the Java mod, so on any server with the voice chat mod or plugin you can talk with players
who play on the regular Java launcher with Simple Voice Chat.

- **Menu (V)**: everything without chat commands. The left side has the connection's status, buttons
  for the microphone, voice chat on/off, push to talk or voice activation and the group names, `-`/`+`
  for voice volume, microphone gain and the activation level (with a live microphone meter), and
  **Hotkeys**: every key of the mod as it is bound now. The right side lists the server's groups
  with their members: **Join** (a password group asks for its password), **Leave** for yours, and
  **New group** (name, optional password, type, Create). Tab moves between fields, Enter submits,
  Escape or V closes, the wheel scrolls the groups.
- **Talking**: hold **Caps Lock** (push to talk), or switch to voice activation. Voices come from where
  the players stand: they get quieter with distance and pan left or right, as the Java mod's do.
- **Keys** (Options > Controls): the menu (V), push to talk (Caps Lock), whisper (not bound), mute the
  microphone (J), voice chat off/on (K). The menu shows whatever you bind them to.
- **Groups**: each player's group shows above their head (`[Builders]`; yours in green, others in
  yellow). Your group and its members are on screen, and `/vc groups` lists every group with its members.
  Join, leave and create them in the menu, or with `/vc join <group> [password]`, leave with `/vc leave`,
  make one with `/vc create <name> [password] [normal|open|isolated]`. The server's own `/voicechat`
  command works too.
- **On screen** (top left): connecting, talking or whispering, muted, voice chat off, your group, and
  who is talking. It hides with the rest of the HUD (F1) and while F3 is open.
- **`/vc`**: `status`, `mute`/`unmute`, `off`/`on`, `mode ptt|voice`, `volume <0-200>`,
  `volume <player> <0-400>`, `gain <10-500>`, `threshold <dB>`, and the group commands above.
- **Settings** (Options > Mods > Horizon Voice Chat > Config): activation, microphone, voice chat, voice
  volume, microphone gain, voice activation level, protocol, status on screen, group names above players.

Both Simple Voice Chat protocols are supported: **2.6.x** (compatibility version 20, the current
releases) and **2.7** (21, the pre-release). Automatic asks with 2.6.x only, because a server can kick a
client that asks with a version it doesn't speak; a server that answered 2.7 before is asked with 2.7
again. For a 2.7 server, set Protocol to 2.7 the first time.

## What you need

- **libopus**, the system's:
  - Linux: the `opus` package (`libopus0` on Debian and Ubuntu); most desktops have it already.
  - macOS: `brew install opus`, or MacPorts' `libopus`.
  - Windows: a 64-bit `opus.dll` in `C:\Windows\System32`. It is loaded from there only, by its full
    path, never from the game's folder or the `PATH`.
- The default microphone and speakers.

## Install

From the launcher's Mods page, or download `voicechat.hmod` from the
[releases](https://github.com/Nirokx/horizon-voice-chat/releases) and add it there. Remove version 1.x
(`voicechat.hnmod`) if you have it.

Your settings from 1.x are kept. The protocol version each server answered with moves to
`config/voicechat/servers.txt` at the first start; the old files stay where they are.

## Multiplayer

The server decides: without the Simple Voice Chat mod or plugin on it there is no voice chat, and its
rules on groups, passwords and distance hold. Voice chat doesn't change the game or your movement. Some
servers may not allow other clients or mods than the ones they name: check the rules first.

## What it reads, writes and sends

- **Reads**: the server's `voicechat:*` messages, the positions of players the server shows you, and
  your microphone. The microphone is open while the server's voice chat is connected, also while you are
  muted or not talking (the menu's meter shows its level). Your voice is sent only while you talk: with
  the push to talk or whisper key held, or above the activation level, and a moment after.
- **Sends to the Minecraft server**: the list of voice chat channels and a request to join voice chat when
  you join any server, then your muted and off state and the group actions you take.
- **Sends to the voice server**: your voice, over UDP, encrypted (AES-128-GCM) with the key the Minecraft
  server gave you. The Minecraft server names that address; by default it is its own. The voice server
  decrypts it to pass it on, so whoever runs the server can hear it.
- **Asks your DNS server** where the Minecraft server's address leads (its SRV record), as the game does.
- **Writes**: its settings in `horizon-mods/.horizon-mod-data/voicechat/` and `config/voicechat/servers.txt`
  (server names and protocol versions). Nothing you say or hear is saved, nor are group passwords.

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

## Build

With Rust (on Linux also ALSA's development files, `libasound2-dev` or `alsa-lib`):

```sh
cargo install --locked --git https://github.com/horizon-rust/horizon cargo-horizon-mod
cargo horizon-mod build                                    # target/horizon-mod/voicechat.hmod
cargo horizon-mod check target/horizon-mod/voicechat.hmod
cargo test                                                 # the hooks' tests
cargo test -p voicechat-engine                             # the engine's tests
git checkout Cargo.lock                                    # cargo test adds the SDK's crates to it
```

`Cargo.lock` holds only the mod's own crates, as `horizon-launcher native-lock .` writes it. The mod uses
only the mod API, so it carries on to later Nightlies while the parts it uses stay the same.

## Layout

- `src/lib.rs`: the hooks: keys, payloads, positions, settings, `/vc`, and drawing the HUD, labels and menu
- `src/engine/`: the mod's own crate, without the game's API, with its unit tests
  - `proto.rs`: Simple Voice Chat's packets, both versions; `buf.rs`: `FriendlyByteBuf`
  - `crypt.rs`: AES-128-GCM, as `Secret` encrypts; `opus.rs`: libopus, loaded at run time
  - `net.rs`: the UDP connection (authenticate, check, keep alive) and the mic thread; `dns.rs`: SRV records
  - `mix.rs`: jitter buffers, distance and panning, resampling; `audio.rs`: microphone and speakers (cpal)
  - `ui.rs`: the menu; `labels.rs`: group names above players; `lib.rs`: the session, HUD lines, `/vc` and settings

## Tested

Version 2.0.0, on Linux:

- Unit tests: the packet formats of both versions, the AES-GCM test vector, Opus through the system
  libopus, the mixer, distance and panning, the session, the group display, the menu (hotkeys and groups
  shown, joining a password group, typing a new group), SRV replies, and reading 1.x's settings and servers.
- A connection test against a stand-in voice server on the same computer: authenticating, sending a tone
  with push to talk, and hearing it come back as a group voice.
- `cargo horizon-mod build` and `check` against Horizon `c666da0`. The engine type-checks for Windows and
  macOS; it has not been run there.

- Live, on Horizon `fe2aeab` (Minecraft 26.4.1) against Paper 26.4.1 with the Simple Voice Chat 2.6.28
  plugin: two clients connected to voice chat, and the menu and microphone meter worked with a test tone as
  the microphone.

Version 1.0 was also tested live, against Paper 26.3 with the Simple Voice Chat 2.6.27 plugin: one client
heard the other's test tone, and groups, members and labels came from the server. That has not been
repeated with 2.0.0 yet.

Not tested yet: hearing another player with 2.0.0 in the game, 2.7 servers live, a real microphone and
speakers in the game, and talking with the Java mod itself.

## License

MIT, see [LICENSE](LICENSE), for the parts that are this project's own work. Simple Voice Chat itself is
not covered by this license and remains its author's, including whatever of its design the protocol
code follows (see above).
