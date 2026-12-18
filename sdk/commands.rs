// SPDX-FileCopyrightText: 2026 KOGA Mitsuhiro
// SPDX-License-Identifier: MIT

// Shared wire format for the statically linked bridge and its fixture.
#[derive(serde::Serialize, serde::Deserialize)]
pub enum Command {
    OpenData { websocket: bool },
    Start(StreamOptions),
    Stop,
    Bitrate(u32),
}

#[derive(Clone, Copy, serde::Serialize, serde::Deserialize)]
pub struct StreamOptions {
    pub display: u32,
    pub width: u32,
    pub height: u32,
    pub bitrate: u32,
    pub video_protocol: i32,
    pub audio_protocol: i32,
    pub audio: bool,
    pub input: bool,
    pub clipboard: bool,
}
