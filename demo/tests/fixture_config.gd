# SPDX-FileCopyrightText: 2026 KOGA Mitsuhiro
# SPDX-License-Identifier: MIT

extends RefCounted


static func connection(host := "fixture", port := 8080, reconnect := false) -> KyberConnectionConfig:
	var config := KyberConnectionConfig.new()
	config.host = host
	config.port = port
	config.auto_reconnect = reconnect
	return config


static func stream(audio := false, clipboard := false) -> KyberStreamConfig:
	var config := KyberStreamConfig.new()
	config.display_id = 42
	config.output = KyberStreamConfig.CUSTOM
	config.width = 64
	config.height = 32
	config.bitrate = 1000000
	config.audio_enabled = audio
	config.clipboard_enabled = clipboard
	return config
