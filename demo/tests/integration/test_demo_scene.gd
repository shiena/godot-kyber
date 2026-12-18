# SPDX-FileCopyrightText: 2026 KOGA Mitsuhiro
# SPDX-License-Identifier: MIT

extends GutTest


func test_receiver_scene_displays_and_clears_local_video() -> void:
	var scene = load("res://main.tscn").instantiate()
	add_child_autofree(scene)
	scene.client.start_demo()
	await wait_process_frames(5)
	assert_not_null(scene.screen.texture)
	assert_same(scene.screen.texture, scene.client.get_texture())
	assert_string_contains(scene.status.text, "no network")
	scene._close()
	await wait_process_frames(3)
	assert_null(scene.screen.texture)
	assert_eq(scene.client.get_state(), KyberSession.DISCONNECTED)


func test_spatial_screen_receives_texture_and_clears_on_disconnect() -> void:
	var parent := Node3D.new()
	add_child_autofree(parent)
	var client := KyberSession.new()
	client.name = "Receiver"
	parent.add_child(client)
	var screen := MeshInstance3D.new()
	screen.mesh = PlaneMesh.new()
	screen.set_script(load("res://spatial_screen.gd"))
	screen.set("client_path", NodePath("../Receiver"))
	parent.add_child(screen)
	client.start_demo()
	await wait_process_frames(5)
	var material := screen.material_override as StandardMaterial3D
	assert_not_null(material.albedo_texture)
	assert_same(material.albedo_texture, client.get_texture())
	client.close()
	await wait_process_frames(3)
	assert_null(material.albedo_texture)


func test_host_demo_waits_for_data_and_stays_stopped_until_restart() -> void:
	var scene = load("res://main.tscn").instantiate()
	add_child_autofree(scene)
	scene.host.text = "fixture"
	scene.password.text = "runtime-only"
	scene.host_audio.button_pressed = false
	scene.stream.output = KyberStreamConfig.CUSTOM
	scene.stream.width = 64
	scene.stream.height = 32
	scene._connect_host()
	assert_eq(scene.password.text, "")
	assert_true(await wait_until(func(): return scene.screen.texture != null, 2.0))
	assert_eq(scene.client.stream_state, KyberSession.STREAMING)
	scene._stop_video()
	assert_true(await wait_until(func(): return scene.client.data_state == KyberSession.DATA_READY, 2.0))
	await wait_process_frames(3)
	assert_null(scene.screen.texture)
	assert_eq(scene.client.stream_state, KyberSession.IDLE)
	scene._start_video()
	assert_true(await wait_until(func(): return scene.screen.texture != null, 2.0))
	scene._close()
