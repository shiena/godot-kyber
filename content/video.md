<!-- SPDX-FileCopyrightText: 2026 KOGA Mitsuhiro -->
<!-- SPDX-License-Identifier: MIT -->

# Video reception and file transfer

[Documentation](README.md) | [日本語](video_ja.md)

This guide assumes the addon is installed and the demo project is available in Godot.

## Send and receive a video file

The sender reads video through Media Foundation on Windows, AVFoundation on macOS/iOS, system GStreamer on Linux, and MediaExtractor on Android. No FFmpeg executable or external SDK runtime is required. File format support depends on installed system codecs.

The file-video demo sends JPEG frames by default and supports optional H.264 over KyProto/QUIC. See the [H.264 guide](h264.md) for codec selection. On every platform, JPEG encoding and decoding run on blocking worker threads, leaving QUIC I/O and acknowledgements responsive. The existing Kyber-host H.264 path uses a separate implementation.

The demo uses English UI labels.

### Start the demo in Godot

1. Open the demo project's `project.godot` in Godot.
2. From the **Debug** menu, open **Customize Run Instances…**.
3. Turn on **Enable Multiple Instances**.
4. Set the number of instances to **2**.
5. Click **Run Project** (F5). Godot starts two instances of the demo.

<!-- capture: run-instances-en | Godot Customize Run Instances dialog with Enable Multiple Instances enabled and the instance count set to 2. -->

### Connect the sender and receiver

1. Select **Sender** in one instance.
2. Click **Open video…** to select a file. Use a format supported by your system, such as an H.264 MP4 file. Other containers and codecs depend on the system.
3. Click **Start streaming**. Playback starts from the beginning when the receiver connects.
4. Copy the connection code displayed by the sender.
5. Select **Receiver** in the other instance. For a local test, use `127.0.0.1` and port `4433` on both sides.
6. Paste the connection code into the receiver's connection code field.
7. Click **Connect and receive**. The sender shows a preview, and the receiver shows the received video.
8. Click **Stop** or switch modes to end the session.

For another PC on your LAN, bind the sender to `0.0.0.0` and connect the receiver to the sender's IPv4 address. Allow the selected UDP port through the firewall. Each new sending session generates a connection code containing the certificate's SHA-256 fingerprint and an authentication token.

Video is scaled to 640×360 while preserving its aspect ratio, then sent as JPEG frames at up to 24 fps through a KyProto video endpoint (Reliable by default). Multiple receivers can join with the same connection code while the sender remains active. Windows, macOS, Linux, Android, and iOS file senders include audio when the file has an audio track. Seeking and automatic reconnection aren't supported. See [capture and multi-client video](extensions.md). With looping disabled, the session ends at the end of the file and keeps the final frame visible.

The payload format and connection procedure are specific to this demo. They aren't compatible with an existing Kyber host's H.264 stream. The transport uses the official Kyber sources pinned by the [SDK integration specification](sdk.md).

| `KyberMediaSender` API | Description |
|---|---|
| `start_file(file, bind_ip, port, repeat)` | Starts listening. Specify an absolute path to the video file. |
| `get_connection_code()` | Returns the connection code after the listener starts. |
| `get_texture()` / `get_frame_count()` | Returns the latest texture / number of displayed frames. |
| `is_active()` / `has_failed()` / `get_status()` | Reports asynchronous operation status. A start method returning `true` means the request was accepted. |
| `stop()` | Stops the worker and clears the texture and connection code. |

<!-- capture: file-sender | Sender preview -->

<!-- capture: file-receiver | Receiver playback -->

## Receive video with VideoStreamPlayer

Call `KyberSession.create_video_stream()` to create a `KyberVideoStream` for a standard `VideoStreamPlayer`.

### Share a connection with input and status controls

Add a `KyberSession` node to the scene before connecting. The file demo uses this mode and preserves the video's aspect ratio.

```gdscript
@onready var session: KyberSession = $KyberSession
@onready var player: VideoStreamPlayer = $VideoStreamPlayer

func receive(host: String, port: int, connection_code: String) -> void:
    if not session.start_receiver(host, port, connection_code):
        $Status.text = session.get_last_error()
        return
    var stream := session.create_video_stream()
    player.stream = stream
    player.play()

func _process(_delta: float) -> void:
    $Status.text = session.get_status()
    if player.paused:
        $Status.text += " | Display paused"
```

For an SDK host, call `session.open(connection, password)` and wait for `data_ready` before calling `session.start_stream(stream_config)`. See [host configuration and data streams](host.md).

| API | Purpose |
|---|---|
| `get_state()` | `DISCONNECTED`, `CONNECTING`, `CONNECTED`, `STARTING`, `STREAMING`, `STOPPING`, `FAILED`, `DEMO`, `FINISHED`, or `RECONNECTING` |
| `get_status()` / `get_last_error()` | Current detailed message / retained error, including file transport messages |
| `get_statistics()` | `received_frames`, `dropped_frames`, `width`, and `height`; received frames count those consumed by the receiving node |
| `get_capabilities()` | Current support for input, display selection, seeking, and audio; Godot file audio is supported; native host Opus audio requests are supported |
| `state_changed`, `status_changed`, `error_occurred` | Deferred notifications; callbacks can safely query or control the session |
| `connected`, `disconnected`, `displays_changed`, `frame_received` | Connection and media notifications; `connected` indicates SDK display discovery is complete |
| `close()` | Disconnect all consumers; removing the session from the tree also closes the connection |

The session processes reception independently of its players. Pausing freezes that player's image while reception, status updates, and input continue. Stopping or freeing a player doesn't disconnect a shared session. Video-only sessions support multiple players with independent pause controls. Use one player for an audio session because its audio queue has one consumer. Share that player’s texture to display it in multiple places. Close the session explicitly when finished. As a regular Node, the session follows its `process_mode` when the scene tree is paused.

Create a resource for each player. The session owns the incoming texture and statistics. Use `get_frame_count()` on the resource to check how many frames that player processed.

`FINISHED` indicates normal file completion. `get_capabilities().seek` remains false. Use `KyberStreamConfig.audio_enabled` to request Opus from an SDK host.

### Enable Kyber SDK reconnection

Set `connection.auto_reconnect = true` before `open()`. The SDK reports retry progress through `reconnecting(attempt, limit)`. After reconnection the session reopens its data plane and restores the last accepted stream settings, including the last confirmed bitrate, if the SDK requests it. Editing the resource later does not change that snapshot.

Reopen any named data streams after `data_ready`. Use `close()` to cancel retries. A terminal failure emits `connection_failed(reason)` and leaves the session in `FAILED`. File receivers and RPC peers use separate protocols. Tests cover SDK reconnect callbacks with a fixture. A live host has yet to be verified.

### Forward Godot input events

Call `KyberSession.send_input_event(event)` from `_input()` while input capture is active. It accepts keyboard, mouse movement, three mouse buttons, wheel presses, and standard gamepad button/axis events. See [extended input](extensions.md#forward-wheel-and-gamepad-input). Physical keycodes take priority over logical keycodes. Echoes, unsupported keys, wheel releases, and unsupported gamepad controls return `false`. Mouse deltas are rounded and clamped to the SDK's signed 16-bit range. Modifier keys map to left-side HID usages.

The existing host demo uses this method and sends releases when capture ends. Keep using `send_key()` for HID usages outside the supported mapping. `KyberSession` exposes the same input methods for a connection shared with `VideoStreamPlayer`.

## Media capabilities

Call `get_media_capabilities()` on `KyberSession` or `KyberMediaSender` to inspect `backend`, `h264_decode`, `file_video`, `h264_encode`, `audio_playback`, `file_audio`, `jpeg_receive`, and `reason`.
`file_video` reports the system video reader’s availability. `file_audio` indicates a compiled audio reader for the platform, not installed codec availability. Unsupported codecs or missing Linux audio plugins cause an asynchronous error when opening a file.

## File audio

A Windows sender reads the first audio track through Media Foundation and converts it to stereo float PCM at 48 kHz.
macOS and iOS use AVFoundation; Linux uses GStreamer with `audioconvert` and `audioresample`. Android uses MediaExtractor and MediaCodec, then converts mono/stereo PCM16 or float PCM to stereo 48 kHz with a stateful linear resampler. Other Android channel layouts are unsupported. Native PCM blocks are split into 20 ms chunks before interleaving with video.
Opus uses 20 ms packets at 128 kbit/s. The codec is statically linked; no extra codec DLL is required.
KyProto carries audio on a separate endpoint, using the selected transport mode, in the same connection as video.
Kyber's `kyaudioreg` manages the audio jitter buffer and compensates playback-rate differences.

`KyberVideoStream` feeds PCM through `VideoStreamPlayback.mix_audio()`. Use the normal `VideoStreamPlayer` volume, bus, and pause controls.
`KyberMediaSender` plays preview audio through its internal `AudioStreamGenerator` and `AudioStreamPlayer`.
Use one video player per session: the audio queue has a single consumer.

The receiver compares video PTS with an estimated audio playback position, including queued PCM and Godot's reported output latency.
The default buffers hold about 80 ms in Kyber and up to 40 ms in Godot, plus device latency.
`performance.av_sync` reports the selected video frame's age relative to that estimate; it does not measure physical speaker/display synchronization.
Video encoding has its own bounded queue so a slow encoder cannot hold back audio.

The custom file protocol is revision 2. New receivers also accept revision 1 video-only senders; old receivers cannot receive revision 2 streams.
File audio extraction is implemented on Windows, macOS, Linux, Android, and iOS. Existing-host Opus audio reception is implemented; full host interoperability remains unverified. For bus/microphone capture, `KyberAudioStream`, and transport selection, see [live audio](audio.md).

Set `KyberMediaSender.audio_enabled = false` before starting a sender to keep video-only behavior, including files whose audio codec is unsupported by the sending OS.

## H.264

File and Viewport senders support optional H.264. JPEG remains the default. See the [H.264 guide](h264.md) for settings, platform limits, and protocol compatibility.
