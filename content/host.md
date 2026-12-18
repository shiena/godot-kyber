<!-- SPDX-FileCopyrightText: 2026 KOGA Mitsuhiro -->
<!-- SPDX-License-Identifier: MIT -->

# Kyber hosts and data streams

[Documentation](README.md) | [日本語](host_ja.md)

This guide assumes the addon is already installed.

## Choose the connection type

This page is for an existing Kyber host that provides an address and Basic authentication credentials. The addon's file/Viewport sender uses a different connection code and protocol; follow the [video guide](video.md) for that connection.

**Local display demo** shows a local test image without a network connection. It can check display integration, but it does not verify host authentication or streaming.

## Connect to an existing host

You need the Kyber host address and Basic authentication credentials. For a self-signed certificate, obtain the SHA-256 fingerprint from the host.

1. Enter the hostname, username, and password. This demo uses port `8080`.
2. For a self-signed certificate, enter its fingerprint.
3. Click **Connect**.

For audio playback, see [Receive audio from an existing Kyber host](audio.md#receive-audio-from-an-existing-kyber-host).

<!-- capture: host-settings | Existing-host settings before connecting -->

The demo requests the first display at its original resolution and 20 Mbps. **Stop video** keeps the host connection open. Use **Start video** to resume. To change the bitrate while streaming, enter the target in Mbps and click **Apply bitrate**.

Select the input checkbox and click the video to forward input. Press Esc or move focus away from the window to release capture. See [input and clipboard controls](extensions.md).

## Use the extension from GDScript

Add a `KyberSession` and a `VideoStreamPlayer` to the scene. Attach the script below to their parent. In the Inspector, create a `KyberConnectionConfig` for `connection` and a `KyberStreamConfig` for `stream`. Enter the host and username in `connection`. Pass the password directly to `open()` to keep it out of the resource.

```gdscript
extends Node

@export var connection: KyberConnectionConfig
@export var stream: KyberStreamConfig
@onready var session: KyberSession = $KyberSession
@onready var player: VideoStreamPlayer = $VideoStreamPlayer

func _ready() -> void:
    session.error_occurred.connect(push_error)
    session.data_ready.connect(_start_video, CONNECT_ONE_SHOT)
    session.open(connection, OS.get_environment("KYBER_PASSWORD"))

func _start_video() -> void:
    if session.start_stream(stream):
        player.stream = session.create_video_stream()
        player.play()
```

A true return value from `open()` or `start_stream()` means the request was accepted. Wait for the corresponding signals for completion. The session defers signal delivery so handlers can call back into the session. Use `CONNECT_ONE_SHOT` for initial playback because `data_ready` also fires after stopping video and reconnecting.

| Read-only property | States | Key signals |
|---|---|---|
| `connection_state` | `DISCONNECTED`, `CONNECTING`, `CONNECTED`, `RECONNECTING`, `FAILED` | `connected`, `reconnecting(attempt, limit)`, `connection_failed(reason)`, `disconnected` |
| `data_state` | `DATA_CLOSED`, `DATA_OPENING`, `DATA_READY` | `data_ready` |
| `stream_state` | `IDLE`, `STARTING`, `STREAMING`, `STOPPING` | `stream_started`, `stream_stopped` |

Each property has a corresponding `_changed` signal. At `connected`, call `get_displays()` to read the `id`, `width`, and `height` of each display. Wait for `data_ready` before starting video or opening data streams.

## Configure a connection and stream

- Set `host`, `port` (default 8080), `username`, and `fingerprint` on `KyberConnectionConfig`. Choose `QUIC` (default) or `WEBSOCKET` for `transport`. Automatic reconnection defaults to off.
- Set `KyberStreamConfig.display_id` to `AUTO` (first display) or a display ID. Set `output` to `ORIGINAL` (default) or `CUSTOM`. Custom output scales decoded frames locally to `width` and `height`. Each output dimension must be 1–4096 pixels.
- Set `video_protocol` to `VIDEO_GOP_STREAM` (default), `VIDEO_RELIABLE`, `VIDEO_UNRELIABLE`, or `VIDEO_UNRELIABLE_FEC`. Set `audio_protocol` to `AUDIO_RELIABLE` (default), `AUDIO_UNRELIABLE`, or `AUDIO_UNRELIABLE_FEC`. Support depends on the host and transport.
- `audio_enabled` and `input_enabled` default to true. `clipboard_enabled` defaults to false and requires input. See [input and clipboard](extensions.md).
- Specify `bitrate` in bits per second. During streaming, call `session.set_bitrate(8000000)`. The host notification updates `session.bitrate` and triggers `bitrate_changed`.
- `stop_stream()` stops video and audio. The SDK also tears down data connections, so the session reopens the data plane while keeping the authenticated connection. Call `close()` to disconnect completely. See [SDK reconnection](video.md#enable-kyber-sdk-reconnection).

## Exchange data packets

Video is optional. After `data_ready`, one participant calls `session.register_data_stream("game/telemetry")` and waits for `data_stream_registered`. Both participants open the same name and wait for `opened` before sending.

```gdscript
var telemetry: KyberDataStream

func open_telemetry() -> void:
    telemetry = session.open_data_stream("game/telemetry")
    if telemetry == null:
        return
    telemetry.error_occurred.connect(push_error)
    telemetry.packet_received.connect(func(packet: PackedByteArray): print(packet))
    telemetry.opened.connect(func(): telemetry.send_packet(PackedByteArray([1, 2, 3])))
```

Call `list_data_streams()` and listen for `data_streams_listed(names)`. Use `unregister_data_stream(name)` and wait for `data_stream_unregistered(name)`. Listen for `data_streams_changed` to refresh the list and `data_stream_error(name, reason)` for asynchronous management errors.

Use a `group/name` path up to 255 bytes with ASCII letters, digits, and `-_.` in each component. Each session supports 16 streams. `send_packet()` returns false if the stream isn't open, the queue is full, or the packet exceeds 64 KiB. Call `close()` to close a stream. If a video stop or reconnection triggers `closed`, open the required streams again after the next `data_ready`.

## Display video and send input

To use a `TextureRect`, assign `session.get_texture()` when `frame_received` fires. For 3D playback, set `client_path` in `demo/spatial_screen.gd` to the session.

| Input API | Description |
|---|---|
| `send_key(usage, pressed)` | Sends a USB HID Keyboard Usage ID. For example, A is `4`. |
| `send_mouse_motion(dx, dy)` | Sends relative movement in the range -32768 to 32767. |
| `send_mouse_button(button, pressed)` | Send `0` for left, `1` for right, or `2` for middle. |

Input methods return true on local acceptance. Interoperability with a deployed Kyber host remains unverified.
