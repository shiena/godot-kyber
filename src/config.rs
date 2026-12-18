// SPDX-FileCopyrightText: 2026 KOGA Mitsuhiro
// SPDX-License-Identifier: MIT

//! Inspector resources. The SDK receives a snapshot for each request.
use crate::backend::{Config, Display, StreamOptions};
use godot::prelude::*;

#[derive(GodotClass)]
#[class(init, base=Resource)]
pub(crate) struct KyberConnectionConfig {
    #[export]
    host: GString,
    #[export(range=(1.0,65535.0))]
    #[init(val = 8080)]
    port: i32,
    #[export]
    username: GString,
    #[export]
    fingerprint: GString,
    #[export(enum=(Quic=0, WebSocket=1))]
    transport: i32,
    #[export]
    auto_reconnect: bool,
}

#[godot_api]
impl KyberConnectionConfig {
    #[constant]
    const QUIC: i32 = 0;
    #[constant]
    const WEBSOCKET: i32 = 1;

    pub fn snapshot(&self, password: GString) -> Result<(Config, bool), String> {
        if !matches!(self.transport, Self::QUIC | Self::WEBSOCKET) {
            return Err("Invalid Kyber transport".into());
        }
        Ok((
            Config {
                host: self.host.to_string().trim().to_owned(),
                port: self.port.try_into().map_err(|_| "Invalid port")?,
                username: self.username.to_string(),
                password: password.to_string(),
                fingerprint: self.fingerprint.to_string(),
                auto_reconnection: self.auto_reconnect,
            },
            self.transport == Self::WEBSOCKET,
        ))
    }
}

#[derive(GodotClass)]
#[class(init, base=Resource)]
pub(crate) struct KyberStreamConfig {
    #[export]
    #[init(val=-1)]
    display_id: i64,
    #[export(enum=(Original=0, Custom=1))]
    output: i32,
    #[export(range=(1.0,4096.0))]
    #[init(val = 1280)]
    width: i32,
    #[export(range=(1.0,4096.0))]
    #[init(val = 720)]
    height: i32,
    #[export]
    #[init(val = 20_000_000)]
    bitrate: i64,
    #[export(enum=(GopStream=0,Reliable=1,Unreliable=2,UnreliableFec=3))]
    video_protocol: i32,
    #[export(enum=(Reliable=0,Unreliable=1,UnreliableFec=2))]
    audio_protocol: i32,
    #[export]
    #[init(val = true)]
    audio_enabled: bool,
    #[export]
    #[init(val = true)]
    input_enabled: bool,
    #[export]
    clipboard_enabled: bool,
}

#[godot_api]
impl KyberStreamConfig {
    #[constant]
    const AUTO: i64 = -1;
    #[constant]
    const ORIGINAL: i32 = 0;
    #[constant]
    const CUSTOM: i32 = 1;
    #[constant]
    const VIDEO_GOP_STREAM: i32 = 0;
    #[constant]
    const VIDEO_RELIABLE: i32 = 1;
    #[constant]
    const VIDEO_UNRELIABLE: i32 = 2;
    #[constant]
    const VIDEO_UNRELIABLE_FEC: i32 = 3;
    #[constant]
    const AUDIO_RELIABLE: i32 = 0;
    #[constant]
    const AUDIO_UNRELIABLE: i32 = 1;
    #[constant]
    const AUDIO_UNRELIABLE_FEC: i32 = 2;

    pub fn snapshot(&self, displays: &[Display]) -> Result<StreamOptions, String> {
        let display = displays
            .iter()
            .find(|item| self.display_id == Self::AUTO || self.display_id == i64::from(item.id))
            .ok_or("Requested Kyber display is unavailable")?;
        let (width, height) = match self.output {
            Self::ORIGINAL => (0, 0),
            Self::CUSTOM
                if (1..=4096).contains(&self.width) && (1..=4096).contains(&self.height) =>
            {
                (self.width as u32, self.height as u32)
            }
            _ => {
                return Err(
                    "Select original output or a custom size from 1 to 4096 pixels per axis".into(),
                );
            }
        };
        if !(0..=3).contains(&self.video_protocol) || !(0..=2).contains(&self.audio_protocol) {
            return Err("Invalid Kyber media protocol".into());
        }
        if self.clipboard_enabled && !self.input_enabled {
            return Err("Clipboard sharing requires input".into());
        }
        Ok(StreamOptions {
            display: display.id,
            width,
            height,
            bitrate: bitrate(self.bitrate)?,
            video_protocol: self.video_protocol,
            audio_protocol: self.audio_protocol,
            audio: self.audio_enabled,
            input: self.input_enabled,
            clipboard: self.clipboard_enabled,
        })
    }
}

pub fn bitrate(value: i64) -> Result<u32, String> {
    u32::try_from(value)
        .ok()
        .filter(|&v| v > 0)
        .ok_or_else(|| "Bitrate must be between 1 and 4294967295 bits/s".into())
}
