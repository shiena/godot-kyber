<!-- SPDX-FileCopyrightText: 2026 KOGA Mitsuhiro -->
<!-- SPDX-License-Identifier: MIT -->

# 映像受信と動画ファイル送受信

[ドキュメント一覧](README_ja.md) | [English](video.md)

アドオンを導入済みで、Godotでデモプロジェクトを開ける状態から説明します。

## 動画ファイルを送受信する

送信側はWindowsではMedia Foundation、macOS/iOSではAVFoundation、LinuxではシステムのGStreamer、AndroidではMediaExtractorで動画を読み込みます。FFmpegコマンドや外部SDKランタイムは不要です。対応形式はシステムのコーデックに依存します。

ファイル動画デモは既定でJPEGフレームをKyProto/QUICで送信します。H.264も選択できます。設定は[H.264ガイド](h264_ja.md)を参照してください。全プラットフォーム共通で、JPEGの圧縮・復号を別スレッドへ分離しています。これにより、CPU処理がQUICの送受信や応答を待たせることを防ぎます。既存KyberホストのH.264受信は別の実装です。

### Godotからデモを起動する

1. Godotでデモプロジェクトの`project.godot`を開きます。
2. ［デバッグ］メニューから［実行インスタンスのカスタマイズ…］を開きます。
3. ［複数インスタンスを有効］をオンにします。
4. インスタンス数を［2］に設定します。
5. ［プロジェクトを実行］（F5）をクリックします。デモが2つ起動します。

設定項目には英語名を併記しています。表示名はエディタの言語設定によって異なります。

<!-- capture: run-instances-ja | Godotの実行インスタンス設定ダイアログ。複数インスタンスを有効にし、起動数を2にした状態。 -->

### 送信側と受信側を接続する

1. 片方を［Sender］にし、［Open video…］で動画を選択します。H.264のMP4など、システムが読み込める形式を利用します。その他の形式はシステムのコーデックに依存します。
2. ［Start streaming］を押し、表示された接続コードをコピーします。受信側が接続すると、動画の先頭から送信を開始します。
3. もう片方を［Receiver］にし、接続コードを貼り付けて［Connect and receive］を押します。同じPCではIPを`127.0.0.1`、ポートを両方とも`4433`にします。
4. 送信側にプレビュー、受信側に受信映像が表示されます。［Stop］またはモード切替で通信を終了します。

LAN内の別PCに送る場合は、送信側の待受IPを`0.0.0.0`、受信側の接続先を送信PCのIPv4アドレスにします。指定したUDPポートをファイアウォールで許可してください。接続コードは送信開始ごとに変わり、証明書のSHA-256と認証トークンを含みます。

映像はアスペクト比を保って640×360へ変換し、最大24 fpsのJPEGフレームとしてKyProtoの映像エンドポイントへ送ります。既定の転送方式はReliableです。送信中は同じ接続コードで複数の受信者が参加・再参加できます。Windows・macOS・Linux・Android・iOSでは音声トラックがある動画の音声も送信します。シークと切断後の自動再接続は未対応です。[Viewportと複数受信者の詳細](extensions_ja.md)を参照します。ループをオフにすると動画終了時に通信を終了し、最後のフレームを表示します。

このデモのペイロードと接続手順はアプリ専用です。既存KyberホストのH.264配信とは互換ではありません。通信層は[SDK統合仕様](sdk.md)で固定したKyber公式ソースを使用しています。

| `KyberMediaSender` API | 内容 |
|---|---|
| `start_file(file, bind_ip, port, repeat)` | 絶対パスの動画を指定して待受を開始します。 |
| `get_connection_code()` | 待受開始後にコードを返します。 |
| `get_texture()` / `get_frame_count()` | 最新テクスチャ／表示フレーム数を返します。 |
| `is_active()` / `has_failed()` / `get_status()` | 非同期処理の状態を返します。開始APIの`true`は要求の受付を意味します。 |
| `stop()` | ワーカーを停止し、テクスチャとコードを消去します。 |

<!-- capture: file-sender | 送信側のプレビュー -->

<!-- capture: file-receiver | 受信側の再生画面 -->

## VideoStreamPlayerで映像を受信する

`KyberSession.create_video_stream()`で、標準の`VideoStreamPlayer`用に`KyberVideoStream`を作成します。

### 接続を共有して入力と詳細状態を扱う

接続前に`KyberSession`ノードをシーンへ追加します。動画ファイルデモはこの方式を使い、映像の縦横比も維持します。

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
        $Status.text += " | 表示は一時停止中"
```

SDKホストに接続するときは`session.open(connection, password)`を呼び、`data_ready`を待ってから`session.start_stream(stream_config)`を呼びます。[ホスト設定とデータ通信](host_ja.md)を参照してください。

| API | 用途 |
|---|---|
| `get_state()` | `DISCONNECTED`、`CONNECTING`、`CONNECTED`、`STARTING`、`STREAMING`、`STOPPING`、`FAILED`、`DEMO`、`FINISHED`、`RECONNECTING` |
| `get_status()` / `get_last_error()` | 現在の詳細メッセージ／保持したエラー。ファイル転送の通信状態も取得可能 |
| `get_statistics()` | `received_frames`、`dropped_frames`、`width`、`height`。受信数は受信ノードが取り出したフレーム数 |
| `get_capabilities()` | 入力、ディスプレイ選択、シーク、Godot音声、ネイティブ音声要求の現在の対応状況 |
| `state_changed`、`status_changed`、`error_occurred` | 遅延通知。コールバック内でセッションの参照や操作が可能 |
| `connected`、`disconnected`、`displays_changed`、`frame_received` | 接続・映像の通知。`connected`はSDKのディスプレイ情報取得完了を通知 |
| `close()` | 全利用者の接続を終了。セッションをシーンツリーから外した場合も切断 |

セッションはプレイヤーとは独立して受信処理を進めます。一時停止はそのプレイヤーの表示だけを止め、受信、状態更新、入力操作は継続します。プレイヤーを停止・解放しても共有接続は切断しません。映像のみの場合は複数のプレイヤーで1つのセッションを共有し、それぞれ独立して一時停止できます。音声付きセッションでは、音声キューの読み出し先が1つのためプレイヤーは1つにします。複数箇所に表示する場合は、そのプレイヤーのテクスチャを共有します。利用終了時にはセッションを明示的に閉じます。シーンツリー全体を一時停止した場合は、通常のNodeと同じく`process_mode`に従います。

プレイヤーごとにリソースを作成します。受信テクスチャと統計はセッションで管理します。各プレイヤーが処理したフレーム数はリソースの`get_frame_count()`で確認できます。

`FINISHED`はファイル転送の正常終了を表します。`get_capabilities().seek`は`false`です。既存ホストには`KyberStreamConfig.audio_enabled`でOpus音声を要求します。

### Kyber SDKの自動再接続を有効にする

`open()`の前に`connection.auto_reconnect = true`を設定します。再試行の進捗は`reconnecting(attempt, limit)`で確認できます。再接続するとデータ通信を開き直し、SDKから再開要求があれば直前の配信設定と最後に確認したビットレートで映像を復元します。開始後にリソースを編集しても復元用の設定は変わりません。

名前付きデータストリームは`data_ready`の後に改めて開きます。`close()`で再試行を中止できます。再試行が尽きると`connection_failed(reason)`が届き、`FAILED`になります。動画ファイルの受信とRPCは別の通信方式を使用します。テスト用SDKで再接続の通知を確認しています。実ホストとの相互運用は未検証です。

### Godotの入力イベントを転送する

入力キャプチャ中の`_input()`から`KyberSession.send_input_event(event)`を呼び出します。キーボード、相対マウス移動、3ボタン、ホイール、標準ゲームパッドのボタン・軸に対応します。[拡張入力](extensions_ja.md#ホイールとゲームパッドを送る)を参照します。物理キーコードを優先し、未設定の場合は論理キーコードを使います。キーリピート、未対応キー、ホイールの解放、未対応のゲームパッド操作は`false`を返します。マウス移動量は整数へ丸め、SDKの符号付き16ビット範囲へ制限します。修飾キーは左側のHIDコードに変換します。

既存ホスト向けデモでは、このAPIとキャプチャ解除時のキー解放を使用します。変換表にないHIDコードは従来の`send_key()`で送信できます。`KyberSession`も同じ入力APIを提供し、`VideoStreamPlayer`と共有する接続へ入力を送信できます。

## メディア機能の確認

`KyberSession`または`KyberMediaSender`の`get_media_capabilities()`で、`backend`、`h264_decode`、`file_video`、`h264_encode`、`audio_playback`、`file_audio`、`jpeg_receive`、`reason`を取得できます。
`file_video`はシステムの動画読み込みAPIの利用可否を示します。`file_audio`はプラットフォーム用の音声読み込み実装があることを示し、コーデックの利用可否を保証しません。未対応のコーデックや不足したLinux音声プラグインは、ファイルを開く際に非同期エラーになります。

## 動画ファイルの音声

Windowsの送信側は、Media Foundationで最初の音声トラックを読み込みます。48 kHz・ステレオのPCMへ変換し、Opusで圧縮します。
macOSとiOSではAVFoundation、LinuxではGStreamerの`audioconvert`と`audioresample`で同じPCM形式に変換します。AndroidではMediaExtractorとMediaCodecで復号し、モノラル・ステレオのPCM16または浮動小数点PCMを、状態を保持する線形補間で48 kHz・ステレオへ変換します。Androidのその他のチャンネル構成は未対応です。OSから返る音声ブロックは20 ms単位に分割し、映像と時刻順に送信します。
Opusは20 ms単位、128 kbit/sで送信します。静的リンクするため、追加のコーデックDLLは不要です。
音声は映像と同じ接続内のKyProto音声エンドポイントで送ります。
音声バッファの調整と再生速度差の補正には、Kyberの`kyaudioreg`を利用します。

`KyberVideoStream`は`VideoStreamPlayback.mix_audio()`にPCMを渡します。`VideoStreamPlayer`の音量、音声バス、一時停止を利用できます。
`KyberMediaSender`は内部の`AudioStreamGenerator`と`AudioStreamPlayer`でプレビュー音声を再生します。
音声キューの読み出し先は1つです。1セッションに接続する動画プレイヤーは1つにします。

受信側は、PCMの待機量とGodotが報告する出力遅延から音声の再生位置を推定します。この位置に合わせて映像を選択します。
初期設定のバッファはKyber側が約80 ms、Godot側が最大40 msです。別途、デバイスの出力遅延が加わります。
`performance.av_sync`は、推定した音声位置に対する表示対象フレームの遅れです。実際のスピーカーと画面のずれを測定する値ではありません。
映像エンコードには独立したキューを使い、映像処理が音声送信を遅らせないようにしています。

ファイル送受信プロトコルはリビジョン2です。新しい受信側はリビジョン1の映像専用送信にも対応します。古い受信側ではリビジョン2を受信できません。
ファイルからの音声抽出はWindows・macOS・Linux・Android・iOSで実装しています。既存ホストのOpus音声受信も実装しています。実ホストとの相互運用は未検証です。音声バス・マイクのキャプチャ、`KyberAudioStream`、転送方式の選択は[ライブ音声](audio_ja.md)を参照してください。

送信開始前に`KyberMediaSender.audio_enabled = false`を設定すると、映像のみを送信します。送信側OSが音声コーデックに対応しないファイルでも、映像のみの送信を選択できます。

## H.264

ファイル・Viewport送信でH.264を選べます。JPEGが既定値です。設定、OSごとの制限、プロトコル互換性は[H.264ガイド](h264_ja.md)を参照してください。
