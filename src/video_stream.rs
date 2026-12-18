// SPDX-FileCopyrightText: 2026 KOGA Mitsuhiro
// SPDX-License-Identifier: MIT

//! Standard Godot video resources for live Kyber reception.
use crate::{frame::Mailbox, session::KyberSession};
use godot::{
    classes::{
        CanvasTexture, IVideoStream, IVideoStreamPlayback, Texture2D, VideoStream,
        VideoStreamPlayback,
    },
    prelude::*,
};
use std::{cell::RefCell, rc::Rc, sync::Arc};

#[derive(Default)]
struct PlaybackStatus {
    error: String,
    frames: i64,
}

#[derive(GodotClass)]
#[class(tool, base = VideoStream)]
pub(crate) struct KyberVideoStream {
    base: Base<VideoStream>,
    #[export]
    audio_enabled: bool,
    status: Rc<RefCell<PlaybackStatus>>,
    shared_session: Option<Gd<KyberSession>>,
}

#[godot_api]
impl IVideoStream for KyberVideoStream {
    fn init(base: Base<VideoStream>) -> Self {
        Self {
            base,
            audio_enabled: true,
            status: Rc::default(),
            shared_session: None,
        }
    }
    fn instantiate_playback(&mut self) -> Option<Gd<VideoStreamPlayback>> {
        self.status = Rc::default();
        if self
            .shared_session
            .as_ref()
            .is_some_and(|s| !s.is_instance_valid())
        {
            self.status.borrow_mut().error = "Shared KyberSession was freed".into();
            return None;
        }
        let mut playback = KyberVideoStreamPlayback::new_gd();
        {
            let mut instance = playback.bind_mut();
            instance.audio_enabled = self.audio_enabled;
            instance.status = self.status.clone();
            instance.shared_session = self.shared_session.clone();
        }
        Some(playback.upcast())
    }
}

#[godot_api]
impl KyberVideoStream {
    pub fn for_session(session: Gd<KyberSession>) -> Gd<Self> {
        let mut stream = Self::new_gd();
        stream.bind_mut().shared_session = Some(session);
        stream
    }
    #[func]
    fn get_session(&self) -> Option<Gd<KyberSession>> {
        self.shared_session
            .as_ref()
            .filter(|s| s.is_instance_valid())
            .cloned()
    }
    #[func]
    fn get_last_error(&self) -> GString {
        self.status.borrow().error.as_str().into()
    }
    #[func]
    fn get_frame_count(&self) -> i64 {
        self.status.borrow().frames
    }
}

#[derive(GodotClass)]
#[class(tool, base = VideoStreamPlayback)]
struct KyberVideoStreamPlayback {
    base: Base<VideoStreamPlayback>,
    audio_enabled: bool,
    status: Rc<RefCell<PlaybackStatus>>,
    texture: Gd<CanvasTexture>,
    shared_session: Option<Gd<KyberSession>>,
    last_serial: i64,
    playing: bool,
    paused: bool,
    position: f64,
    audio: Option<crate::audio::VideoOutput>,
    audio_owner: Option<Arc<Mailbox>>,
}

#[godot_api]
impl IVideoStreamPlayback for KyberVideoStreamPlayback {
    fn init(base: Base<VideoStreamPlayback>) -> Self {
        Self {
            base,
            audio_enabled: true,
            status: Rc::default(),
            texture: CanvasTexture::new_gd(),
            shared_session: None,
            last_serial: -1,
            playing: false,
            paused: false,
            position: 0.0,
            audio: None,
            audio_owner: None,
        }
    }
    fn stop(&mut self) {
        if let Some(mailbox) = self.audio_owner.take() {
            mailbox
                .audio
                .claimed
                .store(false, std::sync::atomic::Ordering::Release);
        }
        self.audio = None;
        self.playing = false;
        self.paused = false;
        self.position = 0.0;
    }
    fn play(&mut self) {
        self.stop();
        *self.status.borrow_mut() = PlaybackStatus::default();
        self.last_serial = -1;
        if let Some(session) = &self.shared_session {
            if session.is_instance_valid() {
                self.playing = session.bind().is_active();
                self.status.borrow_mut().error = session.bind().get_last_error().to_string();
            } else {
                self.status.borrow_mut().error = "Shared KyberSession was freed".into();
            }
            return;
        }
        self.status.borrow_mut().error = "Use KyberSession.create_video_stream()".into();
    }
    fn is_playing(&self) -> bool {
        self.playing
    }
    fn set_paused(&mut self, paused: bool) {
        self.paused = paused;
        if self.audio_owner.is_some()
            && let Some(session) = self
                .shared_session
                .as_mut()
                .filter(|s| s.is_instance_valid())
        {
            session.bind_mut().pause_audio(paused);
        }
    }
    fn is_paused(&self) -> bool {
        self.paused
    }
    fn get_length(&self) -> f64 {
        0.0
    }
    fn get_playback_position(&self) -> f64 {
        self.position
    }
    fn seek(&mut self, _time: f64) {
        self.status.borrow_mut().error = "Live Kyber streams do not support seeking".into();
    }
    fn set_audio_track(&mut self, _idx: i32) {}
    fn get_texture(&self) -> Option<Gd<Texture2D>> {
        Some(self.texture.clone().upcast())
    }
    fn get_channels(&self) -> i32 {
        2
    }
    fn get_mix_rate(&self) -> i32 {
        48000
    }
    fn update(&mut self, delta: f64) {
        if !self.playing || self.paused {
            return;
        }
        self.position += delta.max(0.0);
        let Some(session) = self
            .shared_session
            .as_ref()
            .filter(|s| s.is_instance_valid())
            .cloned()
        else {
            self.status.borrow_mut().error = "Shared KyberSession was freed".into();
            self.stop();
            return;
        };
        let mailbox = session.bind().audio_frames();
        if self.audio_enabled
            && let Some(mailbox) = mailbox
            && mailbox
                .audio
                .received
                .load(std::sync::atomic::Ordering::Relaxed)
                > 0
        {
            if self
                .audio_owner
                .as_ref()
                .is_some_and(|owned| !Arc::ptr_eq(owned, &mailbox))
            {
                if let Some(owned) = self.audio_owner.take() {
                    owned
                        .audio
                        .claimed
                        .store(false, std::sync::atomic::Ordering::Release);
                }
                self.audio = None;
            }
            if self.audio_owner.is_none() {
                if mailbox
                    .audio
                    .claimed
                    .swap(true, std::sync::atomic::Ordering::AcqRel)
                {
                    self.status.borrow_mut().error = "Audio session already has a consumer; disable audio_enabled for texture sharing".into();
                    self.playing = false;
                    return;
                }
                self.audio_owner = Some(mailbox.clone());
            }
            let mut audio = self.audio.take().unwrap_or_default();
            audio.pump(&mailbox.audio, delta, |samples| {
                self.base_mut()
                    .mix_audio_ex((samples.len() / 2) as i32)
                    .buffer(&PackedFloat32Array::from(samples))
                    .done()
                    .max(0) as usize
            });
            self.audio = Some(audio);
        }
        let (serial, image, error, active) = {
            let session = session.bind();
            (
                session.serial(),
                session.get_texture(),
                session.get_last_error().to_string(),
                session.is_active(),
            )
        };
        if serial != self.last_serial
            && let Some(image) = image
        {
            let mut texture = self.texture.clone();
            // Texture notifications can query playback synchronously.
            let _base = self.base_mut();
            texture.set_diffuse_texture(&image);
            texture.emit_changed();
            drop(_base);
            self.last_serial = serial;
            self.status.borrow_mut().frames += 1;
        }
        self.status.borrow_mut().error = error;
        if !active {
            self.stop();
        }
    }
}

impl Drop for KyberVideoStreamPlayback {
    fn drop(&mut self) {
        if let Some(mailbox) = self.audio_owner.take() {
            mailbox
                .audio
                .claimed
                .store(false, std::sync::atomic::Ordering::Release);
        }
    }
}
