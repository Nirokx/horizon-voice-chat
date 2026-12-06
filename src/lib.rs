//! Horizon Voice Chat 2.0.0: the 1.0.1 mod ported from the old native hook points
//! (`horizon-mixin.toml` with `hook = "frame"` and mixins into `game::remote`) to the mod API's
//! `Hooks` (Nightly 2026-11-22, f1bb66f). The voice chat itself, in `engine/`, is 1.1.3's (Opus
//! from the mod's config folder first, player icons, `/vc` commands), with the keys left to
//! Options > Controls.
//!
//! Old hook (1.0.1)                          -> now
//! mixin `remote::Game::handle_packet`       -> `client_packet` (custom payloads, read-only)
//! mixin `remote::Game::tick_remote`         -> `client_tick_pre` + `send_packet`
//! hook `frame`                              -> `render_frame_pre`
//! hook `hud`                                -> `render_gui_post` (corners) + `host.camera()`
//! hook `key`                                -> `input_key` + registered key mappings
//! hooks `command`, `commands`               -> `command`, `register_client_commands`
//! hooks `mods`, `settings`, `settings_click`-> `register` (key mappings, settings); the game
//!                                              draws the settings page itself
//! mixins `native_screen_*`                  -> `screen_render_post`, `screen_*_pre`
use mod_api::{self, Hooks};
use mod_api::{
    ClientHost, ClientTickPreEvent, CommandEvent, Corner, Flow, Identifier,
    InputKeyEvent, KeyAction, KeyRegistration, RegisterClientCommandsEvent, Registrar,
    RegistrationContext, RenderFramePreEvent, RenderGuiPostEvent, ScreenCharTypedPreEvent,
    ScreenKeyPressedPreEvent, ScreenMouseButtonPressedPreEvent, ScreenMouseScrolledPreEvent,
    ScreenRenderPostEvent, ServerboundPlayPacket, SettingSpec, Text,
};
use voicechat_engine as vc;

#[derive(Default)]
struct Mod;

// ---- Settings: the engine's text values <-> the game's typed settings -----------------------

/// `mode`: the engine's `ptt` / `voice`, kept as a choice index.
const MODES: [&str; 2] = ["ptt", "voice"];
/// `protocol`: the engine's `auto` / `2.6` / `2.7`, kept as a choice index.
const PROTOCOLS: [&str; 3] = ["auto", "2.6", "2.7"];

fn settings() -> Vec<SettingSpec> {
    let l = |k: &str| format!("voicechat.setting.{k}");
    vec![
        SettingSpec::choice("mode", l("mode"), ["voicechat.mode.ptt", "voicechat.mode.voice"], 0),
        SettingSpec::toggle("muted", l("muted"), false),
        SettingSpec::toggle("disabled", l("disabled"), false),
        SettingSpec::range("volume", l("volume"), 0.0, 200.0, 25.0, 100.0),
        SettingSpec::range("mic_gain", l("mic_gain"), 50.0, 300.0, 25.0, 100.0),
        SettingSpec::range("threshold", l("threshold"), -70.0, -20.0, 5.0, -50.0),
        SettingSpec::choice(
            "protocol",
            l("protocol"),
            ["voicechat.protocol.auto", "voicechat.protocol.v26", "voicechat.protocol.v27"],
            0,
        ),
        SettingSpec::toggle("hud", l("hud"), true),
        SettingSpec::toggle("group_labels", l("group_labels"), true),
    ]
}

/// The per-server protocol memory (`compat.<address>`) has no fixed key, so it can't be a
/// registered setting: the engine keeps it in `config/voicechat/voicechat.txt`, the folder where
/// it also looks for `opus.dll` first.
fn open_store(host: &dyn ClientHost) {
    vc::store::open(host.instance_dir().join("config").join(vc::ID));
}

/// A setting as the engine reads it (its 1.0.1 text form).
fn get(host: &dyn ClientHost, key: &str) -> Option<String> {
    if key.starts_with("compat.") {
        return vc::store::get(key);
    }
    let raw = host.setting(vc::ID, key)?;
    let pick = |list: &[&str]| raw.trim().parse::<usize>().ok().and_then(|i| list.get(i)).map(|s| (*s).to_owned());
    match key {
        "mode" => pick(&MODES),
        "protocol" => pick(&PROTOCOLS),
        // Ranges are kept as f64 text ("100", "-50"); the engine parses whole numbers.
        "volume" | "mic_gain" | "threshold" => raw.trim().parse::<f64>().ok().map(|v| (v.round() as i64).to_string()),
        _ => Some(raw),
    }
}

/// Keeps a setting the engine changed (its 1.0.1 text form), as the game's typed setting.
fn set(host: &dyn ClientHost, key: &str, value: &str) {
    if key.starts_with("compat.") {
        return vc::store::set(key, value);
    }
    let index = |list: &[&str]| list.iter().position(|s| *s == value).map(|i| i.to_string());
    let stored = match key {
        "mode" => index(&MODES),
        "protocol" => index(&PROTOCOLS),
        _ => Some(value.to_owned()),
    };
    if let Some(stored) = stored {
        host.set_setting(vc::ID, key, &stored);
    }
}

fn load(host: &dyn ClientHost) {
    vc::load(&|k| get(host, k));
}

fn store(host: &dyn ClientHost) {
    for (k, v) in vc::take_store() {
        set(host, &k, &v);
    }
}

fn chat(host: &mut dyn ClientHost, line: &str) {
    let _ = host.chat_line(Text::literal(line));
}

/// The key bound to one of the mod's mappings, as `key.keyboard.v`.
fn bound(host: &dyn ClientHost, name: &str, default: &str) -> String {
    host.mod_key(vc::ID, name).map_or_else(|| default.to_owned(), |(key, _)| key)
}

/// On a server's world (not single player's own integrated server).
fn on_server(host: &dyn ClientHost) -> Option<String> {
    let server = host.client_session().client_server()?;
    if server.integrated_local {
        return None;
    }
    server.address
}

/// `minecraft:custom_payload`'s serverbound body: the channel as a VarInt-prefixed string, then
/// the bytes.
fn custom_payload(channel: &str, data: &[u8]) -> Vec<u8> {
    let mut body = Vec::with_capacity(channel.len() + data.len() + 5);
    let mut n = channel.len() as u32;
    loop {
        let byte = (n & 0x7F) as u8;
        n >>= 7;
        if n == 0 {
            body.push(byte);
            break;
        }
        body.push(byte | 0x80);
    }
    body.extend_from_slice(channel.as_bytes());
    body.extend_from_slice(data);
    body
}

/// The other players near the camera, by UUID, at their eyes. On a client `player(uuid)`
/// finds only the local player (1.1.1's bug: no one else was heard), so the players come from
/// the client level's entities near the camera, named as the Tab list names them.
fn other_players(host: &dyn ClientHost) -> Vec<(u128, [f64; 3])> {
    let me = host.local_player().map(|p| p.uuid());
    let Some(list) = host.client_session().client_tab_list() else { return Vec::new() };
    let by_name: std::collections::HashMap<String, u128> = list
        .entries
        .into_iter()
        .filter(|e| Some(e.uuid) != me)
        .map(|e| (e.name, e.uuid))
        .collect();
    let (Some(camera), Some(level)) = (host.camera(), host.level(host.dimension())) else {
        return Vec::new();
    };
    let [x, y, z] = camera.position;
    let r = vc::labels::RANGE;
    // The handles' reads take the side-independent Host.
    let h: &dyn mod_api::Host = host;
    let Some(entities) = level.entities_in(h, [x - r, y - r, z - r], [x + r, y + r, z + r]) else {
        return Vec::new();
    };
    entities
        .into_iter()
        .filter_map(|e| {
            let uuid = *by_name.get(&e.name(h)?)?;
            Some((uuid, e.eye_position(h)?))
        })
        .collect()
}

/// Push to talk and whisper while their keys are held, as the game's key mappings say
/// (`is_down`): 1.x read key events, and the window doesn't report Caps Lock's as a
/// press and release the way it does other keys. Not playing (a screen open) lets go.
fn held_keys(host: &mut dyn ClientHost) {
    use std::sync::atomic::{AtomicU8, Ordering};
    static HELD: AtomicU8 = AtomicU8::new(0);
    let playing = host.on(vc::ID) && host.playing();
    for (which, name, bit) in [(vc::Key::PushToTalk, vc::KEY_PTT, 1u8), (vc::Key::Whisper, vc::KEY_WHISPER, 2u8)] {
        let down = playing && host.is_down(vc::ID, name);
        let was = HELD.load(Ordering::Relaxed) & bit != 0;
        if down != was {
            if down {
                HELD.fetch_or(bit, Ordering::Relaxed);
            } else {
                HELD.fetch_and(!bit, Ordering::Relaxed);
            }
            let _ = vc::key(which, down);
        }
    }
}

/// The mod API has no SRV lookup: the voice server is reached at the address as typed.
/// (1.0.1 used the game's internal `horizon_protocol::server_redirect`.)
fn no_redirect(host: &str, port: u16) -> (String, u16) {
    (host.to_owned(), port)
}

#[mod_api::horizon_mod]
impl Hooks for Mod {
    /// Once at startup: the hotkeys on Options > Controls and the settings page.
    fn register(&self, r: &mut dyn Registrar, cx: &RegistrationContext) {
        let _ = cx;
        // The game keeps the keys (Options > Controls): the menu and `/vc key` say so.
        vc::KEYS_IN_CONTROLS.store(true, std::sync::atomic::Ordering::Relaxed);
        for (name, _what, default) in vc::HOTKEYS {
            r.register_key_mapping(
                KeyRegistration::new(name, default)
                    .label(&format!("voicechat.key.{name}"))
                    .category("voicechat.category"),
            );
        }
        for spec in settings() {
            let _ = r.register_setting(spec);
        }
    }

    /// Server custom payloads: the voice chat's go to the engine (read-only for the game).
    fn client_packet(&self, host: &mut dyn ClientHost, event: &mut mod_api::ClientPacketEvent<'_>) {
        let _ = host;
        if let Some(p) = &event.packet.custom_payload {
            vc::payload(&p.channel, &p.data);
        }
    }

    /// Each client tick: where the player and the other players are, then the payloads,
    /// settings and chat lines the voice chat has.
    fn client_tick_pre(&self, host: &mut dyn ClientHost, event: &mut ClientTickPreEvent) {
        let _ = event;
        let address = match on_server(host) {
            Some(a) if host.on(vc::ID) => a,
            _ => {
                vc::tick(None, &|_| None);
                return;
            }
        };
        let players = other_players(host);
        // The listener hears from the camera, as the player sees.
        let listener = host.camera().map(|c| vc::mix::Listener { eye: c.position, yaw: c.yaw });
        let world = vc::World { address: &address, listener, players, redirect: no_redirect };
        let done = {
            let host = &*host;
            vc::tick(Some(world), &|key| get(host, key))
        };
        if let Ok(id) = Identifier::parse("minecraft:custom_payload") {
            for (channel, data) in done.payloads {
                let _ = host.send_packet(ServerboundPlayPacket::new(id.clone(), custom_payload(&channel, &data)));
            }
        }
        for (key, value) in done.store {
            set(host, &key, &value);
        }
        for line in done.chat {
            chat(host, &line);
        }
    }

    /// Each frame: off a server the voice chat hangs up; the menu closes when it asked to,
    /// and forgets a close the game did (Escape, another screen).
    fn render_frame_pre(&self, host: &mut dyn ClientHost, event: &mut RenderFramePreEvent) {
        let _ = event;
        open_store(host);
        held_keys(host);
        if on_server(host).is_none() || !host.on(vc::ID) {
            vc::tick(None, &|_| None);
        }
        if vc::menu_take_close() {
            host.mod_screen_close(vc::ID);
        }
        vc::menu_sync(host.mod_screen() == Some(vc::ID));
    }

    /// The status in the top right corner, and over each player's head their group and voice chat icon.
    fn render_gui_post(&self, host: &dyn ClientHost, event: &mut RenderGuiPostEvent<'_>) {
        if !host.on(vc::ID) {
            return;
        }
        let size = event.draw.size();
        if let Some(c) = host.camera() {
            let camera = vc::labels::Camera { pos: c.position, yaw: c.yaw, pitch: c.pitch, fov: c.fov_degrees };
            // Over each player's head: their group, and their voice chat icon (talking,
            // whispering, muted, off, not connected) left of it; the icon's 8x8 pixels at 1.25x.
            for o in vc::overhead(&camera, size) {
                let label_w = o.label.as_ref().map_or(0.0, |(t, _)| event.draw.text_width(t) + 4.0);
                let icon_w = if o.icon.is_some() { 14.0 } else { 0.0 };
                let w = label_w + icon_w;
                let [x, y] = [o.at[0] - w / 2.0, o.at[1] - 6.0];
                event.draw.fill([x, y, w, 12.0], 0x6000_0000);
                if let Some(icon) = o.icon {
                    let s = 1.25;
                    for &(mx, my, mw, mh, argb) in icon.mark() {
                        let (mx, my, mw, mh) = (f32::from(mx), f32::from(my), f32::from(mw), f32::from(mh));
                        event.draw.fill([x + 2.0 + mx * s, y + 1.0 + my * s, mw * s, mh * s], argb);
                    }
                }
                if let Some((text, rgb)) = &o.label {
                    event.draw.text(text, [x + icon_w + 2.0, y + 2.0], 0xFF00_0000 | rgb, true);
                }
            }
        }
        if !host.native_corner_shown(Corner::TopRight) {
            return;
        }
        let ptt = bound(host, vc::KEY_PTT, vc::DEFAULT_PTT);
        for line in vc::hud(&ptt) {
            let w = event.draw.text_width(&line.text) + 4.0;
            let (x, y) = event.corners.place(Corner::TopRight, w, 12.0);
            event.draw.fill([x, y, w, 12.0], 0x9000_0000);
            event.draw.text(&line.text, [x + 2.0, y + 2.0], 0xFF00_0000 | line.rgb, true);
        }
    }

    /// The menu key opens the menu; push to talk and whisper while held; mute and off/on on a
    /// press. A key goes down only while playing, but letting go always counts.
    fn input_key(&self, host: &mut dyn ClientHost, event: &mut InputKeyEvent<'_>) {
        if !host.on(vc::ID) {
            return;
        }
        let pressed = match event.action {
            KeyAction::Press => true,
            KeyAction::Release => false,
            _ => return,
        };
        let key = event.key;
        let menu = bound(host, vc::KEY_MENU, vc::DEFAULT_MENU);
        if pressed && key == menu && menu != "key.keyboard.unknown" && host.playing() {
            vc::menu_open(vc::key_char(key));
            if !host.mod_screen_open(vc::ID) {
                vc::menu_sync(false);
            }
            return;
        }
        // Push to talk and whisper are read as held keys each frame (`held_keys`); here only
        // the presses that toggle.
        let keys = [
            (vc::Key::Mute, vc::KEY_MUTE, vc::DEFAULT_MUTE),
            (vc::Key::Disable, vc::KEY_DISABLE, vc::DEFAULT_DISABLE),
        ];
        let Some(which) = keys.into_iter().find_map(|(which, name, default)| {
            let chosen = bound(host, name, default);
            (chosen == key && chosen != "key.keyboard.unknown").then_some(which)
        }) else {
            return;
        };
        if pressed && !host.playing() {
            return;
        }
        load(host);
        if let Some(line) = vc::key(which, pressed) {
            chat(host, &line);
        }
        store(host);
    }

    /// `/vc` completes and colours as the game's own commands do.
    fn register_client_commands(&self, host: &mut dyn ClientHost, event: &mut RegisterClientCommandsEvent<'_>) {
        let _ = host;
        event.commands.push(mod_api::Command::new(vc::COMMAND));
    }

    /// `/vc …`: answered in the chat.
    fn command(&self, host: &mut dyn ClientHost, event: &mut CommandEvent<'_>) -> Flow {
        if event.cancelled || !host.on(vc::ID) {
            return Flow::Continue;
        }
        load(host);
        let Some(lines) = vc::command(event.command) else {
            return Flow::Continue;
        };
        for line in lines {
            chat(host, &line);
        }
        store(host);
        Flow::Cancel
    }

    /// Draws the voice chat menu: the connection, the controls, the hotkeys and the groups.
    fn screen_render_post(&self, host: &dyn ClientHost, event: &mut ScreenRenderPostEvent<'_>) {
        if host.mod_screen() != Some(vc::ID) {
            return;
        }
        let hotkeys = vc::HOTKEYS
            .iter()
            .map(|(name, what, default)| (what.to_string(), vc::key_label(&bound(host, name, default))))
            .collect();
        let size = event.draw.size();
        let mouse = event.screen.mouse;
        let draws = {
            let draw = &*event.draw;
            let measure = |t: &str| draw.text_width(t);
            vc::menu_draw(size, mouse, &measure, hotkeys)
        };
        for d in draws {
            match d {
                vc::ui::Draw::Fill(rect, argb) => event.draw.fill(rect, argb),
                vc::ui::Draw::Label(text, at, rgb, shadow) => event.draw.text(&text, at, 0xFF00_0000 | rgb, shadow),
            }
        }
    }

    /// A click on the menu: the button or field under the pointer.
    fn screen_mouse_button_pressed_pre(&self, host: &dyn ClientHost, event: &mut ScreenMouseButtonPressedPreEvent<'_>) -> Flow {
        if host.mod_screen() != Some(vc::ID) {
            return Flow::Continue;
        }
        if event.button == 0 {
            vc::menu_click(event.screen.mouse);
            store(host);
        }
        Flow::Cancel
    }

    /// The wheel over the menu scrolls the groups.
    fn screen_mouse_scrolled_pre(&self, host: &dyn ClientHost, event: &mut ScreenMouseScrolledPreEvent<'_>) -> Flow {
        if host.mod_screen() != Some(vc::ID) {
            return Flow::Continue;
        }
        vc::menu_scroll(event.scroll[1]);
        Flow::Cancel
    }

    /// Keys over the menu are the menu's: typing, Tab, Enter, Escape, and the menu key closes it.
    fn screen_key_pressed_pre(&self, host: &dyn ClientHost, event: &mut ScreenKeyPressedPreEvent<'_>) -> Flow {
        if host.mod_screen() != Some(vc::ID) {
            return Flow::Continue;
        }
        let menu = bound(host, vc::KEY_MENU, vc::DEFAULT_MENU);
        vc::menu_key(event.key, event.modifiers & 1 != 0, &menu);
        store(host);
        Flow::Cancel
    }

    /// Characters typed on the menu go into its focused field.
    fn screen_char_typed_pre(&self, host: &dyn ClientHost, event: &mut ScreenCharTypedPreEvent<'_>) -> Flow {
        if host.mod_screen() != Some(vc::ID) {
            return Flow::Continue;
        }
        vc::menu_char(event.c);
        Flow::Cancel
    }
}
