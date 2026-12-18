// SPDX-FileCopyrightText: 2026 KOGA Mitsuhiro
// SPDX-License-Identifier: MIT

//! A scene-owned connection shared by presentation and control clients.
use crate::{
    backend::{Command, Display, Session, StreamOptions},
    config::{self, KyberConnectionConfig, KyberStreamConfig},
    data_stream::{DataHub, KyberDataStream, Request, Response},
    frame::{Frame, Mailbox},
    input_event,
    video_node::KyberMediaSender,
};
use godot::{
    classes::{INode, Image, ImageTexture, Node, Texture2D},
    prelude::*,
};
use std::sync::Arc;

#[derive(Clone, Copy)]
enum Source {
    Idle,
    Receiver,
    Host,
    Demo(f64),
}

#[derive(GodotClass)]
#[class(base = Node)]
pub(crate) struct KyberSession {
    base: Base<Node>,
    data: Option<DataHub>,
    session: Option<Session>,
    websocket: bool,
    reconnect_attempt: i32,
    stream_request: Option<StreamOptions>,
    frames: Arc<Mailbox>,
    texture: Option<Gd<ImageTexture>>,
    latest_image: Option<Gd<Image>>,
    #[var(no_set)]
    connection_state: i32,
    #[var(no_set)]
    data_state: i32,
    #[var(no_set)]
    stream_state: i32,
    #[var(no_set)]
    bitrate: i64,
    file: Option<Gd<KyberMediaSender>>,
    #[export(enum = (Auto = 0, Software = 1, HardwareRequired = 2))]
    acceleration: i32,
    #[export]
    gpu_transfer: bool,
    source: Source,
    state: i32,
    message: GString,
    error: GString,
    count: i64,
    serial: i64,
    displays: Vec<Display>,
}

#[godot_api]
impl INode for KyberSession {
    fn init(base: Base<Node>) -> Self {
        Self {
            base,
            data: None,
            session: None,
            websocket: false,
            reconnect_attempt: 0,
            stream_request: None,
            frames: Arc::default(),
            texture: None,
            latest_image: None,
            connection_state: Self::DISCONNECTED,
            data_state: Self::DATA_CLOSED,
            stream_state: Self::IDLE,
            bitrate: 0,
            file: None,
            acceleration: 0,
            gpu_transfer: true,
            source: Source::Idle,
            state: 0,
            message: "Disconnected".into(),
            error: GString::new(),
            count: 0,
            serial: 0,
            displays: vec![],
        }
    }
    fn process(&mut self, delta: f64) {
        match self.source {
            Source::Idle => return,
            Source::Receiver => self.refresh(),
            Source::Host => self.process_host(),
            Source::Demo(ref mut time) => {
                *time += delta;
                self.frames.put(demo_frame(*time));
            }
        }
        if matches!(self.source, Source::Demo(_)) || self.stream_state == Self::STREAMING {
            self.upload();
        }
    }
    fn exit_tree(&mut self) {
        self.close();
    }
}

impl KyberSession {
    fn process_host(&mut self) {
        let events = self
            .session
            .as_ref()
            .map(Session::events)
            .unwrap_or_default();
        for event in events {
            match event.kind.as_str() {
                "gamepad_rumble" if self.input_active() => {
                    self.notify(
                        "gamepad_rumble_received",
                        &[
                            event.device.to_variant(),
                            (f64::from(event.weak) / 65535.0).to_variant(),
                            (f64::from(event.strong) / 65535.0).to_variant(),
                            (if event.duration_ms < 0 {
                                5.0
                            } else {
                                f64::from(event.duration_ms) / 1000.0
                            })
                            .to_variant(),
                        ],
                    );
                }
                "clipboard_text" if self.clipboard_active() => {
                    self.notify(
                        "clipboard_text_received",
                        &[GString::from(&event.message).to_variant()],
                    );
                }
                "clipboard_available" if self.clipboard_active() => {
                    self.notify("clipboard_available", &[]);
                }
                "clipboard_unavailable" if self.clipboard_active() => {
                    self.notify("clipboard_unavailable", &[]);
                }
                "registered" | "unregistered" => self.notify("data_streams_changed", &[]),
                "connected" => {
                    self.displays = event.displays;
                    self.notify("displays_changed", &[]);
                    self.set_connection(Self::CONNECTED);
                    self.notify("connected", &[]);
                    self.open_data();
                }
                "displays" => {
                    self.displays = event.displays;
                    self.notify("displays_changed", &[]);
                }
                "transport_interrupted" | "reconnecting" => {
                    self.set_data(Self::DATA_CLOSED);
                    self.set_stream(Self::IDLE);
                    self.set_connection(Self::RECONNECTING);
                    if event.kind == "reconnecting" {
                        self.reconnect_attempt = event.attempt;
                        self.notify(
                            "reconnecting",
                            &[event.attempt.to_variant(), event.max_attempts.to_variant()],
                        );
                        self.publish(
                            Self::RECONNECTING,
                            format!(
                                "Kyber SDK reconnecting: {}/{}",
                                event.attempt, event.max_attempts
                            )
                            .as_str()
                            .into(),
                        );
                    } else {
                        self.publish(Self::RECONNECTING, "Reconnecting".into());
                    }
                }
                "reconnected" => {
                    self.set_connection(Self::CONNECTED);
                    if !event.should_restart_streaming {
                        self.stream_request = None;
                    }
                    self.open_data();
                }
                "data_ready" if self.data_state == Self::DATA_OPENING => {
                    self.set_data(Self::DATA_READY);
                    self.publish(Self::CONNECTED, "Data ready".into());
                    self.notify("data_ready", &[]);
                    if let Some(options) = self.stream_request
                        && let Err(reason) = self.start(options)
                    {
                        self.fail(reason);
                    }
                }
                "streaming" if self.stream_state == Self::STARTING => {
                    self.set_stream(Self::STREAMING);
                    self.publish(Self::STREAMING, "Receiving".into());
                    self.notify("stream_started", &[]);
                }
                "stream_stopped" => {
                    self.stream_request = None;
                    self.set_data(Self::DATA_CLOSED);
                    self.set_stream(Self::IDLE);
                    self.texture = None;
                    self.latest_image = None;
                    self.open_data();
                }
                "bitrate" if self.stream_request.is_some() => {
                    self.bitrate = i64::from(event.bitrate);
                    self.stream_request.as_mut().unwrap().bitrate = event.bitrate;
                    self.notify("bitrate_changed", &[self.bitrate.to_variant()]);
                }
                "error" => self.fail(event.message),
                _ => {}
            }
            if self.session.is_none() {
                return;
            }
        }
        if let Some(hub) = &mut self.data {
            for response in hub.poll() {
                match response {
                    Response::Registered(name) => {
                        self.notify("data_stream_registered", &[name.to_variant()])
                    }
                    Response::Unregistered(name) => {
                        self.notify("data_stream_unregistered", &[name.to_variant()])
                    }
                    Response::List(names) => {
                        let names: PackedStringArray = names.iter().map(GString::from).collect();
                        self.notify("data_streams_listed", &[names.to_variant()]);
                    }
                    Response::Error(name, reason) => self.notify(
                        "data_stream_error",
                        &[name.to_variant(), reason.to_variant()],
                    ),
                }
            }
        }
    }

    fn upload(&mut self) {
        let upload_start = std::time::Instant::now();
        if let Some((frame, pts)) = self.frames.take_timed() {
            let bytes = PackedByteArray::from(frame.rgba.as_slice());
            if let Some(image) = Image::create_from_data(
                frame.width as i32,
                frame.height as i32,
                false,
                godot::classes::image::Format::RGBA8,
                &bytes,
            ) {
                match &mut self.texture {
                    Some(texture)
                        if texture.get_width() == frame.width as i32
                            && texture.get_height() == frame.height as i32 =>
                    {
                        texture.update(&image)
                    }
                    Some(texture) => texture.set_image(&image),
                    None => self.texture = ImageTexture::create_from_image(&image),
                }
                self.latest_image = Some(image);
                self.count += 1;
                self.serial += 1;
                if let Some(pts) = pts {
                    self.frames.uploaded(pts);
                }
                self.frames.presented(upload_start.elapsed());
                self.notify("frame_received", &[]);
            }
        }
    }
}

fn demo_frame(time: f64) -> Frame {
    let width = 320;
    let height = 180;
    let shift = (time * 60.0) as u32;
    let mut rgba = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        for x in 0..width {
            rgba.extend_from_slice(&[
                ((x + shift) % 256) as u8,
                (y * 255 / height) as u8,
                160,
                255,
            ]);
        }
    }
    Frame {
        #[cfg(windows)]
        gpu: None,
        width,
        height,
        rgba,
    }
}

#[godot_api]
impl KyberSession {
    pub(crate) fn audio_frames(&self) -> Option<std::sync::Arc<crate::frame::Mailbox>> {
        match self.source {
            Source::Receiver => self.file.as_ref().map(|f| f.bind().mailbox()),
            Source::Host | Source::Demo(_) => Some(self.frames.clone()),
            _ => None,
        }
    }
    pub(crate) fn pause_audio(&mut self, paused: bool) {
        if let Some(file) = &mut self.file {
            file.bind_mut().pause_audio(paused);
        }
    }
    #[signal]
    fn data_streams_changed();
    #[signal]
    fn data_stream_registered(stream_name: GString);
    #[signal]
    fn data_stream_unregistered(stream_name: GString);
    #[signal]
    fn data_streams_listed(names: PackedStringArray);
    #[signal]
    fn data_stream_error(stream_name: GString, reason: GString);
    #[func]
    fn register_data_stream(&mut self, name: GString) -> bool {
        self.request(Request::Register(name.to_string()))
    }
    #[func]
    fn unregister_data_stream(&mut self, name: GString) -> bool {
        self.request(Request::Unregister(name.to_string()))
    }
    #[func]
    fn list_data_streams(&mut self) -> bool {
        self.request(Request::List)
    }
    #[func]
    fn open_data_stream(&mut self, name: GString) -> Option<Gd<KyberDataStream>> {
        match self.hub().and_then(|hub| hub.open(name.to_string())) {
            Ok(stream) => Some(stream),
            Err(reason) => {
                self.reject(&reason);
                None
            }
        }
    }
    fn request(&mut self, request: Request) -> bool {
        match self.hub().and_then(|hub| hub.request(request)) {
            Ok(()) => true,
            Err(reason) => self.reject(&reason),
        }
    }
    fn hub(&mut self) -> Result<&mut DataHub, String> {
        if self.data_state != Self::DATA_READY {
            return Err("Wait for data_ready".into());
        }
        if self.data.is_none() {
            self.data = Some(DataHub::new(
                self.session.as_ref().ok_or("Session closed")?,
            )?);
        }
        Ok(self.data.as_mut().unwrap())
    }
    #[func]
    fn create_video_stream(&self) -> Gd<crate::video_stream::KyberVideoStream> {
        crate::video_stream::KyberVideoStream::for_session(self.to_gd())
    }
    #[func]
    fn create_audio_stream(&self) -> Gd<crate::audio_stream::KyberAudioStream> {
        crate::audio_stream::KyberAudioStream::for_session(self.audio_frames())
    }
    #[func]
    fn get_media_capabilities(&self) -> VarDictionary {
        crate::media_capabilities::get()
    }
    #[constant]
    const RECONNECTING: i32 = 8;
    #[func]
    fn get_reconnect_attempts(&self) -> i32 {
        self.reconnect_attempt
    }
    #[constant]
    const DATA_CLOSED: i32 = 0;
    #[constant]
    const DATA_OPENING: i32 = 1;
    #[constant]
    const DATA_READY: i32 = 2;
    #[constant]
    const IDLE: i32 = 0;
    #[constant]
    const STOPPING: i32 = 9;
    #[signal]
    fn connection_state_changed(state: i32);
    #[signal]
    fn data_state_changed(state: i32);
    #[signal]
    fn stream_state_changed(state: i32);
    #[signal]
    fn data_ready();
    #[signal]
    fn stream_started();
    #[signal]
    fn stream_stopped();
    #[signal]
    fn bitrate_changed(bitrate: i64);
    #[signal]
    fn reconnecting(attempt: i32, limit: i32);
    #[signal]
    fn connection_failed(reason: GString);
    #[func]
    pub(crate) fn latest_image(&self) -> Option<Gd<godot::classes::Image>> {
        match self.source {
            Source::Receiver => self.file.as_ref()?.bind().latest_image(),
            Source::Host | Source::Demo(_) => self.latest_image.clone(),
            _ => None,
        }
    }
    #[constant]
    const DISCONNECTED: i32 = 0;
    #[constant]
    const CONNECTING: i32 = 1;
    #[constant]
    const CONNECTED: i32 = 2;
    #[constant]
    const STARTING: i32 = 3;
    #[constant]
    const STREAMING: i32 = 4;
    #[constant]
    const FAILED: i32 = 5;
    #[constant]
    const DEMO: i32 = 6;
    #[constant]
    const FINISHED: i32 = 7;

    #[signal]
    fn state_changed(state: i32);
    #[signal]
    fn status_changed(message: GString);
    #[signal]
    fn error_occurred(message: GString);
    #[signal]
    fn displays_changed();
    #[signal]
    fn frame_received();
    #[signal]
    fn connected();
    #[signal]
    fn disconnected();

    #[func]
    fn start_receiver(&mut self, host: GString, port: i32, code: GString) -> bool {
        if !self.available() {
            return false;
        }
        self.close();
        self.source = Source::Receiver;
        if self.file.is_none() {
            // Keep file transport and GPU presentation out of host-only scenes.
            let mut file = KyberMediaSender::new_alloc();
            file.bind_mut().video_player_audio = true;
            self.base_mut()
                .add_child_ex(&file)
                .internal(godot::classes::node::InternalMode::BACK)
                .done();
            self.file = Some(file);
        }
        let ok = {
            let mut file = self.file.as_mut().unwrap().bind_mut();
            file.gpu_transfer = self.gpu_transfer;
            file.acceleration = self.acceleration;
            file.start_receiver(host, port, code)
        };
        self.refresh();
        ok
    }
    #[func]
    fn open(&mut self, connection: Gd<KyberConnectionConfig>, password: GString) -> bool {
        if !self.available() {
            return false;
        }
        self.close();
        self.source = Source::Host;
        let result = connection
            .bind()
            .snapshot(password)
            .and_then(|(config, websocket)| {
                self.websocket = websocket;
                Session::connect(config, self.frames.clone())
            });
        match result {
            Ok(session) => {
                self.session = Some(session);
                self.set_connection(Self::CONNECTING);
                self.publish(Self::CONNECTING, "Connecting".into());
                true
            }
            Err(reason) => {
                self.fail(reason);
                false
            }
        }
    }
    #[func]
    fn start_stream(&mut self, stream: Gd<KyberStreamConfig>) -> bool {
        if self.data_state != Self::DATA_READY || self.stream_state != Self::IDLE {
            return self.reject("Wait for data_ready and an idle stream");
        }
        let options = stream.bind().snapshot(&self.displays);
        match options.and_then(|options| self.start(options)) {
            Ok(()) => true,
            Err(reason) => self.reject(&reason),
        }
    }
    #[func]
    fn stop_stream(&mut self) -> bool {
        if !matches!(self.stream_state, Self::STARTING | Self::STREAMING) {
            return self.reject("No active Kyber stream");
        }
        if let Err(reason) = self.command(Command::Stop) {
            return self.reject(&reason);
        }
        self.stream_request = None;
        self.set_stream(Self::STOPPING);
        self.set_data(Self::DATA_CLOSED);
        self.publish(Self::STOPPING, "Stopping stream".into());
        true
    }
    #[func]
    fn set_bitrate(&mut self, value: i64) -> bool {
        if self.stream_state != Self::STREAMING {
            return self.reject("Start streaming before changing bitrate");
        }
        match config::bitrate(value).and_then(|value| self.command(Command::Bitrate(value))) {
            Ok(()) => true,
            Err(reason) => self.reject(&reason),
        }
    }
    #[func]
    fn start_demo(&mut self) -> bool {
        if !self.available() {
            return false;
        }
        self.close();
        self.source = Source::Demo(0.0);
        self.publish(Self::DEMO, "Local demo".into());
        true
    }
    #[func]
    pub(crate) fn close(&mut self) {
        self.reset();
        self.set_connection(Self::DISCONNECTED);
        self.error = GString::new();
        self.publish(Self::DISCONNECTED, "Disconnected".into());
    }
    fn reset(&mut self) {
        self.set_data(Self::DATA_CLOSED);
        self.set_stream(Self::IDLE);
        self.session = None;
        self.stream_request = None;
        self.reconnect_attempt = 0;
        self.frames
            .closed
            .store(true, std::sync::atomic::Ordering::Release);
        self.frames = Arc::default();
        self.texture = None;
        self.latest_image = None;
        if let Some(file) = &mut self.file {
            file.bind_mut().stop();
        }
        self.source = Source::Idle;
        self.count = 0;
        self.error = GString::new();
        if !self.displays.is_empty() {
            self.displays.clear();
            self.notify("displays_changed", &[]);
        }
    }
    #[func]
    pub(crate) fn get_state(&self) -> i32 {
        self.state
    }
    #[func]
    pub(crate) fn get_status(&self) -> GString {
        self.message.clone()
    }
    #[func]
    pub(crate) fn get_last_error(&self) -> GString {
        self.error.clone()
    }
    #[func]
    pub(crate) fn get_frame_count(&self) -> i64 {
        self.count
    }
    #[func]
    pub(crate) fn is_active(&self) -> bool {
        !matches!(
            self.state,
            Self::DISCONNECTED | Self::FINISHED | Self::FAILED
        )
    }
    #[func]
    pub(crate) fn get_displays(&self) -> Array<VarDictionary> {
        self.displays
            .iter()
            .map(|d| {
                let mut value = VarDictionary::new();
                value.set("id", d.id as i64);
                value.set("width", d.width);
                value.set("height", d.height);
                value
            })
            .collect()
    }

    #[func]
    pub(crate) fn get_texture(&self) -> Option<Gd<Texture2D>> {
        match self.source {
            Source::Receiver => self.file.as_ref()?.bind().get_texture(),
            Source::Host | Source::Demo(_) => self.texture.clone().map(|t| t.upcast()),
            _ => None,
        }
    }
    #[func]
    fn get_statistics(&self) -> VarDictionary {
        let mut result = VarDictionary::new();
        result.set(
            "performance",
            &match self.source {
                Source::Receiver => self
                    .file
                    .as_ref()
                    .map(|v| v.bind().get_performance_statistics()),
                Source::Host | Source::Demo(_) => Some(self.frames.statistics()),
                _ => None,
            }
            .unwrap_or_default(),
        );
        result.set("bitrate", self.bitrate);
        result.set("received_frames", self.count);
        result.set(
            "dropped_frames",
            match self.source {
                Source::Receiver => self
                    .file
                    .as_ref()
                    .map(|v| v.bind().get_dropped_frames())
                    .unwrap_or(0),
                Source::Host | Source::Demo(_) => self.frames.dropped() as i64,
                _ => 0,
            },
        );
        if let Some(texture) = self.get_texture() {
            result.set("width", texture.get_width());
            result.set("height", texture.get_height());
        } else {
            result.set("width", 0);
            result.set("height", 0);
        }
        result
    }
    #[func]
    fn get_capabilities(&self) -> VarDictionary {
        let mut result = VarDictionary::new();
        result.set("input", self.input_active());
        result.set(
            "display_selection",
            self.data_state == Self::DATA_READY && self.stream_state == Self::IDLE,
        );
        result.set("mouse_wheel", self.input_active());
        result.set("gamepad", self.input_active());
        result.set("system_clipboard", self.is_system_clipboard_supported());
        result.set(
            "clipboard_requested",
            self.stream_request.is_some_and(|s| s.clipboard),
        );
        result.set("seek", false);
        result.set("godot_audio", true);
        result.set("native_audio_request", true);
        result
    }
    /// Translates supported Godot keyboard and mouse events to Kyber input.
    #[func]
    pub(crate) fn send_input_event(&self, event: Gd<godot::classes::InputEvent>) -> bool {
        input_event::translate(event)
            .is_some_and(|(kind, a, b, pressed)| self.send_input(kind, a, b, pressed))
    }

    /// Scancodes use USB HID keyboard usage IDs, not Godot keycodes.
    #[func]
    pub(crate) fn send_key(&self, scancode: i32, pressed: bool) -> bool {
        (0..=u16::MAX as i32).contains(&scancode) && self.send_input(0, scancode, 0, pressed)
    }

    #[func]
    pub(crate) fn send_mouse_motion(&self, dx: i32, dy: i32) -> bool {
        i16::try_from(dx).is_ok() && i16::try_from(dy).is_ok() && self.send_input(1, dx, dy, false)
    }

    /// Buttons: 0=left, 1=right, 2=middle.
    #[func]
    pub(crate) fn send_mouse_button(&self, button: i32, pressed: bool) -> bool {
        (0..=2).contains(&button) && self.send_input(2, button, 0, pressed)
    }

    #[signal]
    fn clipboard_text_received(text: GString);
    #[signal]
    fn gamepad_rumble_received(device: i32, weak: f64, strong: f64, duration: f64);
    #[signal]
    fn clipboard_available();
    #[signal]
    fn clipboard_unavailable();
    #[func]
    pub(crate) fn send_clipboard_text(&self, text: GString) -> bool {
        self.clipboard_active()
            && self
                .session
                .as_ref()
                .is_some_and(|s| s.clipboard(0, &text.to_string()))
    }
    #[func]
    pub(crate) fn request_clipboard_text(&self) -> bool {
        self.clipboard_active() && self.session.as_ref().is_some_and(|s| s.clipboard(1, ""))
    }
    #[func]
    pub(crate) fn is_system_clipboard_supported(&self) -> bool {
        godot::classes::DisplayServer::singleton()
            .has_feature(godot::classes::display_server::Feature::CLIPBOARD)
    }
    #[func]
    pub(crate) fn send_system_clipboard(&self) -> bool {
        if !self.clipboard_active() || !self.is_system_clipboard_supported() {
            return false;
        }
        self.send_clipboard_text(godot::classes::DisplayServer::singleton().clipboard_get())
    }
    #[func]
    pub(crate) fn apply_clipboard_text(&self, text: GString) -> bool {
        if !self.is_system_clipboard_supported() || text.to_string().len() > 60 * 1024 {
            return false;
        }
        godot::classes::DisplayServer::singleton().clipboard_set(&text);
        true
    }

    #[func]
    pub(crate) fn send_gamepad_button(&self, device: i32, button: i32, pressed: bool) -> bool {
        input_event::gamepad_button(device, button, pressed)
            .is_some_and(|(k, a, b, p)| self.send_input(k, a, b, p))
    }
    #[func]
    pub(crate) fn send_gamepad_axis(&self, device: i32, axis: i32, value: f32) -> bool {
        input_event::gamepad_axis(device, axis, value)
            .is_some_and(|(k, a, b, p)| self.send_input(k, a, b, p))
    }
    #[func]
    pub(crate) fn send_gamepad_connection(&self, device: i32, connected: bool) -> bool {
        (0..32).contains(&device) && self.send_input(6, device, 0, connected)
    }

    fn send_input(&self, kind: u32, a: i32, b: i32, pressed: bool) -> bool {
        self.input_active()
            && self
                .session
                .as_ref()
                .is_some_and(|s| s.input(kind, a, b, pressed))
    }

    #[func]
    pub(crate) fn send_mouse_wheel(&self, dx: f32, dy: f32) -> bool {
        input_event::wheel(dx, dy)
            .is_some_and(|(kind, a, b, pressed)| self.send_input(kind, a, b, pressed))
    }
}
impl KyberSession {
    fn input_active(&self) -> bool {
        self.stream_state == Self::STREAMING && self.stream_request.is_some_and(|s| s.input)
    }
    fn clipboard_active(&self) -> bool {
        self.input_active() && self.stream_request.is_some_and(|s| s.clipboard)
    }
    fn command(&self, command: Command) -> Result<(), String> {
        self.session
            .as_ref()
            .ok_or("No active Kyber session")?
            .command(command)
    }
    fn open_data(&mut self) {
        self.set_data(Self::DATA_OPENING);
        self.publish(Self::CONNECTED, "Opening data plane".into());
        if let Err(reason) = self.command(Command::OpenData {
            websocket: self.websocket,
        }) {
            self.fail(reason);
        }
    }
    fn start(&mut self, options: StreamOptions) -> Result<(), String> {
        self.command(Command::Start(options))?;
        self.frames.select_display(options.display);
        self.stream_request = Some(options);
        self.error = GString::new();
        self.set_stream(Self::STARTING);
        self.publish(Self::STARTING, "Starting stream".into());
        Ok(())
    }
    fn set_connection(&mut self, value: i32) {
        if self.connection_state != value {
            self.connection_state = value;
            self.notify("connection_state_changed", &[value.to_variant()]);
        }
    }
    fn set_data(&mut self, value: i32) {
        if self.data_state != value {
            if value == Self::DATA_CLOSED {
                self.data = None;
            }
            self.data_state = value;
            self.notify("data_state_changed", &[value.to_variant()]);
        }
    }
    fn set_stream(&mut self, value: i32) {
        if self.stream_state != value {
            self.stream_state = value;
            self.notify("stream_state_changed", &[value.to_variant()]);
            if value == Self::IDLE {
                self.bitrate = 0;
                self.frames.clear_media();
                self.notify("stream_stopped", &[]);
            }
        }
    }
    fn reject(&mut self, message: &str) -> bool {
        self.error = message.into();
        self.notify("error_occurred", &[self.error.to_variant()]);
        false
    }
    fn fail(&mut self, message: String) {
        self.reset();
        self.set_connection(Self::FAILED);
        self.reject(&message);
        self.notify("connection_failed", &[self.error.to_variant()]);
        self.publish(Self::FAILED, self.error.clone());
    }
    pub(crate) fn serial(&self) -> i64 {
        self.serial
    }
    fn available(&mut self) -> bool {
        if self.base().is_inside_tree() {
            return true;
        }
        self.error = "Add KyberSession to the scene tree before connecting".into();
        self.notify("error_occurred", &[self.error.to_variant()]);
        self.publish(Self::FAILED, self.error.clone());
        false
    }
    fn notify(&mut self, signal: &str, arguments: &[Variant]) {
        // Deferred delivery lets callbacks safely query or control this session.
        let mut args = vec![signal.to_variant()];
        args.extend_from_slice(arguments);
        self.base_mut().call_deferred("emit_signal", &args);
    }
    fn publish(&mut self, state: i32, message: GString) {
        if self.state != state {
            self.state = state;
            self.notify("state_changed", &[state.to_variant()]);
            if state == Self::DISCONNECTED {
                self.notify("disconnected", &[]);
            }
        }
        if self.message != message {
            self.message = message.clone();
            self.notify("status_changed", &[message.to_variant()]);
        }
    }
    fn refresh(&mut self) {
        let (state, message, error, count) = {
            let v = self.file.as_ref().unwrap().bind();
            let state = if v.has_failed() {
                Self::FAILED
            } else if !v.is_active() {
                Self::FINISHED
            } else if v.get_frame_count() > 0 {
                Self::STREAMING
            } else {
                Self::CONNECTING
            };
            (
                state,
                v.get_status(),
                if v.has_failed() {
                    v.get_status()
                } else {
                    GString::new()
                },
                v.get_frame_count(),
            )
        };
        if self.error != error {
            self.error = error.clone();
            if !error.is_empty() {
                self.notify("error_occurred", &[error.to_variant()]);
            }
        }
        self.publish(
            state,
            if state == Self::FAILED {
                error
            } else {
                message
            },
        );
        if count != self.count {
            self.count = count;
            self.serial += 1;
            self.notify("frame_received", &[]);
        }
    }
}
