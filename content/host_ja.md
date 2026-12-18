<!-- SPDX-FileCopyrightText: 2026 KOGA Mitsuhiro -->
<!-- SPDX-License-Identifier: MIT -->

# 既存Kyberホストへの接続とデータストリーム

[ドキュメント一覧](README_ja.md) | [English](host.md)

アドオンを導入済みの状態から説明します。

## 接続方式を確認する

このページは、アドレスとBasic認証情報を使って既存のKyberホストに接続する手順です。アドオンのファイル・Viewport送信とは接続コードとプロトコルが異なります。そちらに接続する場合は[映像ガイド](video_ja.md)を参照してください。

［Local display demo］はネットワーク接続なしでテスト画像を表示します。表示の組み込みを確認できますが、ホスト認証や配信の検証にはなりません。

## ホストに接続する

Kyberホストのアドレス、Basic認証情報を用意します。自己署名証明書を使用する場合は、ホスト側で確認したSHA-256フィンガープリントを指定します。

1. ホスト名、ユーザー名、パスワードを入力します。デモの接続ポートは8080です。
2. 自己署名証明書の場合は、フィンガープリントを入力します。
3. ［Connect］をクリックします。

音声の再生方法は[既存Kyberホストから音声を受信する](audio_ja.md#既存kyberホストから音声を受信する)を参照してください。

<!-- capture: host-settings | 既存ホストの接続設定（未接続） -->

デモは先頭のディスプレイの映像を元の解像度、20Mbpsで要求します。［Stop video］で映像を停止してもホストへの接続は続きます。［Start video］で配信を再開できます。配信中にビットレートを変更するには、Mbps単位で値を入力し、［Apply bitrate］をクリックします。

入力を転送するにはチェックボックスをオンにし、映像をクリックします。Escキーを押すか、ウィンドウからフォーカスを外すと解除できます。[入力とクリップボード](extensions_ja.md)も参照してください。

## GDScriptで使う

シーンに`KyberSession`と`VideoStreamPlayer`を追加し、親ノードに次のスクリプトを設定します。インスペクターで`connection`に`KyberConnectionConfig`を、`stream`に`KyberStreamConfig`を作成します。接続先とユーザー名は`connection`で指定します。パスワードは`open()`の引数で渡すため、リソースには保存されません。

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

`open()`と`start_stream()`の戻り値は要求の受付結果です。完了はシグナルで確認します。シグナルは遅延送信されるので、ハンドラーからセッションを操作できます。最初の自動再生には`CONNECT_ONE_SHOT`を使います。映像停止後と再接続後にも`data_ready`が届くためです。

| 読み取り専用プロパティ | 状態 | 主なシグナル |
|---|---|---|
| `connection_state` | `DISCONNECTED`, `CONNECTING`, `CONNECTED`, `RECONNECTING`, `FAILED` | `connected`, `reconnecting(attempt, limit)`, `connection_failed(reason)`, `disconnected` |
| `data_state` | `DATA_CLOSED`, `DATA_OPENING`, `DATA_READY` | `data_ready` |
| `stream_state` | `IDLE`, `STARTING`, `STREAMING`, `STOPPING` | `stream_started`, `stream_stopped` |

各プロパティには同名に`_changed`を付けたシグナルがあります。`connected`で`get_displays()`から画面の`id`、`width`、`height`を取得できます。映像の開始とデータ通信は`data_ready`を待ちます。

## 接続と映像を設定する

- `KyberConnectionConfig`の`host`、`port`（既定は8080）、`username`、`fingerprint`を指定します。`transport`は`QUIC`（既定）か`WEBSOCKET`です。`auto_reconnect`は既定で無効です。
- `KyberStreamConfig.display_id`は`AUTO`（先頭）または画面IDです。`output`は`ORIGINAL`（既定）か`CUSTOM`です。後者は復号後に`width`と`height`へ拡縮します。出力は各辺1〜4096ピクセルです。
- `video_protocol`は`VIDEO_GOP_STREAM`（既定）、`VIDEO_RELIABLE`、`VIDEO_UNRELIABLE`、`VIDEO_UNRELIABLE_FEC`から選択します。`audio_protocol`は`AUDIO_RELIABLE`（既定）、`AUDIO_UNRELIABLE`、`AUDIO_UNRELIABLE_FEC`から選択します。利用できる方式はホストと転送方式に依存します。
- `audio_enabled`と`input_enabled`は既定で有効です。`clipboard_enabled`は既定で無効で、利用するには入力を有効にします。[入力とクリップボード](extensions_ja.md)も参照してください。
- `bitrate`の単位はビット毎秒です。配信中は`session.set_bitrate(8000000)`で変更を要求できます。ホストの通知後に`session.bitrate`が更新され、`bitrate_changed`が届きます。
- `stop_stream()`は映像と音声を停止します。SDKがデータ通信も終了するため、セッションは認証済みの接続を維持してデータ通信を開き直します。`close()`はすべての通信を終了します。[自動再接続](video_ja.md#kyber-sdkの自動再接続を有効にする)も参照してください。

## データストリームを使う

映像の受信は任意です。`data_ready`の後、一方の参加者が`session.register_data_stream("game/telemetry")`を呼び、`data_stream_registered`を待ちます。両者が同じ名前で接続し、`opened`の後に送信します。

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

`list_data_streams()`の結果は`data_streams_listed(names)`で届きます。`unregister_data_stream(name)`の完了は`data_stream_unregistered(name)`、登録一覧の変更は`data_streams_changed`、非同期の操作エラーは`data_stream_error(name, reason)`で確認できます。

名前は英数字と`-_.`を使った`group/name`形式で、全体で255バイトまでです。1セッション16本、1パケット64KiBまでです。未接続、送信キューの満杯、サイズ超過の場合、`send_packet()`は`false`を返します。`close()`で個別に閉じます。映像停止や再接続で`closed`が届いたら、次の`data_ready`で必要なストリームを開き直します。

## 映像を表示して入力を送る

`TextureRect`には`frame_received`の通知時に`session.get_texture()`を設定します。3D表示では`demo/spatial_screen.gd`の`client_path`にセッションを指定します。

| 入力API | 内容 |
|---|---|
| `send_key(usage, pressed)` | USB HID Keyboard Usage IDを送ります。Aキーには4を指定します。 |
| `send_mouse_motion(dx, dy)` | -32768〜32767の相対移動を送ります。 |
| `send_mouse_button(button, pressed)` | 0＝左、1＝右、2＝中央を送ります。 |

入力APIの`true`はローカルでの受付を示します。実際のKyberホストとの相互運用は未検証です。
