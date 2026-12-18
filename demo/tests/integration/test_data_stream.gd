# SPDX-FileCopyrightText: 2026 KOGA Mitsuhiro
# SPDX-License-Identifier: MIT

extends GutTest

const Fixture = preload("res://tests/fixture_config.gd")
const PATH := "game/telemetry"
var session: KyberSession


func before_each() -> void:
	session = KyberSession.new()
	add_child_autofree(session)
	watch_signals(session)


func _ready_session(reconnect := false) -> void:
	assert_true(session.open(Fixture.connection("sdk-reconnect" if reconnect else "fixture", 8080, reconnect), ""))
	assert_eq(session.connection_state, KyberSession.CONNECTING)
	assert_eq(session.data_state, KyberSession.DATA_CLOSED)
	assert_true(await wait_until(func(): return session.data_state == KyberSession.DATA_READY, 2.0))
	assert_eq(session.connection_state, KyberSession.CONNECTED)
	assert_eq(session.stream_state, KyberSession.IDLE)


func _open_channel() -> KyberDataStream:
	assert_true(session.register_data_stream(PATH))
	assert_true(await wait_until(func(): return get_signal_emit_count(session, "data_stream_registered") > 0, 2.0))
	var channel := session.open_data_stream(PATH)
	assert_not_null(channel)
	if channel != null:
		watch_signals(channel)
		assert_eq(channel.stream_name, PATH)
		assert_eq(channel.state, KyberDataStream.OPENING)
		assert_false(channel.send_packet(PackedByteArray([1])))
		assert_true(await wait_until(func(): return channel.state == KyberDataStream.OPEN, 2.0))
	return channel


func test_data_only_registration_and_binary_packets() -> void:
	assert_null(session.open_data_stream(PATH))
	assert_false(session.list_data_streams())
	await _ready_session()
	assert_false(session.register_data_stream("../test"))
	var channel := await _open_channel()
	if channel == null:
		return
	assert_true(session.list_data_streams())
	assert_null(session.open_data_stream(PATH))
	var packet := PackedByteArray([0, 127, 128, 255])
	assert_true(channel.send_packet(packet))
	var oversized := PackedByteArray()
	oversized.resize(KyberDataStream.MAX_PACKET_SIZE + 1)
	assert_false(channel.send_packet(oversized))
	assert_true(await wait_until(func(): return get_signal_emit_count(channel, "packet_received") == 1, 2.0))
	assert_signal_emitted_with_parameters(channel, "packet_received", [packet])
	var largest := PackedByteArray()
	largest.resize(KyberDataStream.MAX_PACKET_SIZE)
	largest.fill(255)
	assert_true(channel.send_packet(largest))
	assert_true(channel.send_packet(PackedByteArray()))
	assert_true(await wait_until(func(): return get_signal_emit_count(channel, "packet_received") == 3, 2.0))
	assert_signal_emitted_with_parameters(channel, "packet_received", [largest], 1)
	assert_signal_emitted_with_parameters(channel, "packet_received", [PackedByteArray()], 2)
	assert_signal_emitted_with_parameters(session, "data_streams_listed", [PackedStringArray([PATH])])
	assert_eq(session.stream_state, KyberSession.IDLE)
	channel.close()
	channel.close()
	assert_false(channel.send_packet(packet))
	assert_true(session.unregister_data_stream(PATH))
	assert_true(await wait_until(func(): return get_signal_emit_count(session, "data_stream_unregistered") > 0, 2.0))
	assert_signal_emit_count(channel, "closed", 1)
	assert_eq(session.data_state, KyberSession.DATA_READY)


func test_errors_do_not_disconnect_session() -> void:
	await _ready_session()
	assert_true(session.register_data_stream("fixture/denied"))
	var channel := session.open_data_stream("game/missing")
	watch_signals(channel)
	assert_true(await wait_until(func(): return channel.state == KyberDataStream.CLOSED, 2.0))
	assert_signal_emitted(channel, "error_occurred")
	assert_signal_emitted(session, "data_stream_error")
	assert_false(channel.get_last_error().is_empty())
	assert_eq(session.data_state, KyberSession.DATA_READY)


func test_reconnect_closes_channel_and_restores_stream_snapshot() -> void:
	await _ready_session(true)
	var channel := await _open_channel()
	var options := Fixture.stream()
	assert_true(session.start_stream(options))
	options.width = 99
	assert_true(await wait_until(func(): return session.stream_state == KyberSession.STREAMING, 2.0))
	assert_true(session.set_bitrate(2000000))
	assert_true(await wait_until(func(): return get_signal_emit_count(session, "stream_started") == 2, 3.0))
	assert_signal_emitted_with_parameters(session, "reconnecting", [1, 10])
	assert_signal_emit_count(session, "data_ready", 2)
	assert_eq(channel.state, KyberDataStream.CLOSED)
	assert_eq(session.get_texture().get_width(), 64)
	assert_eq(session.bitrate, 2000000)


func test_stop_and_restart_use_one_control_connection() -> void:
	await _ready_session()
	var channel := await _open_channel()
	var options := KyberStreamConfig.new()
	assert_eq(options.output, KyberStreamConfig.ORIGINAL)
	assert_eq(options.display_id, KyberStreamConfig.AUTO)
	options.audio_enabled = false
	options.input_enabled = false
	options.clipboard_enabled = true
	assert_false(session.start_stream(options))
	options.clipboard_enabled = false
	assert_true(session.start_stream(options))
	assert_false(session.start_stream(options))
	assert_true(await wait_until(func(): return session.get_texture() != null, 2.0))
	assert_eq(session.get_texture().get_size(), Vector2(640, 360))
	assert_false(session.send_key(4, true))
	assert_false(session.get_capabilities().input)
	assert_false(session.set_bitrate(0))
	assert_true(session.set_bitrate(8000000))
	assert_true(await wait_until(func(): return session.bitrate == 8000000, 2.0))
	assert_true(session.stop_stream())
	assert_eq(session.stream_state, KyberSession.STOPPING)
	assert_eq(channel.state, KyberDataStream.CLOSED)
	assert_true(await wait_until(func(): return session.data_state == KyberSession.DATA_READY, 2.0))
	assert_signal_emit_count(session, "connected", 1)
	assert_signal_emit_count(session, "stream_stopped", 1)
	assert_eq(session.connection_state, KyberSession.CONNECTED)
	assert_eq(session.stream_state, KyberSession.IDLE)
	assert_true(session.start_stream(Fixture.stream()))
	assert_true(await wait_until(func(): return session.get_texture() != null, 2.0))
	assert_eq(session.get_texture().get_width(), 64)
	assert_true(session.send_key(4, true))
	session.close()
	assert_eq(session.data_state, KyberSession.DATA_CLOSED)
