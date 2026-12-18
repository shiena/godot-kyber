// SPDX-FileCopyrightText: 2026 KOGA Mitsuhiro
// SPDX-License-Identifier: MIT

mod audio;
mod audio_capture;
mod audio_stream;
mod backend;
mod file_video;
mod frame;
#[cfg(windows)]
mod gpu_texture;
mod input_event;
mod media_capabilities;
mod multiplayer;
mod multiplayer_transport;
mod session;
mod statistics;
mod video_codec;
mod video_node;
mod video_stream;

mod config;
mod data_stream;
use godot::prelude::*;

struct KyberExtension;

// Native callbacks decode/copy into mailboxes without accessing Godot objects.
#[gdextension]
unsafe impl ExtensionLibrary for KyberExtension {}
