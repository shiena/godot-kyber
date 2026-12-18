// SPDX-FileCopyrightText: 2026 KOGA Mitsuhiro
// SPDX-License-Identifier: MIT

//! Direct SDK streams. Only owned bytes and channel handles cross threads.
use godot::prelude::*;
use std::collections::BTreeMap;
use tokio::{runtime::Runtime, sync::mpsc, task::JoinHandle};

#[cfg(feature = "native-sdk")]
type Connector = kyclient::streams::DirectConnector;
#[cfg(feature = "mock-sdk")]
type Connector = std::sync::Arc<std::sync::Mutex<std::collections::BTreeSet<String>>>;

const QUEUE: usize = 16;
const MAX_STREAMS: usize = 16;
const MAX_PACKET: usize = 65536;

pub enum Request {
    Register(String),
    Unregister(String),
    List,
}
pub enum Response {
    Registered(String),
    Unregistered(String),
    List(Vec<String>),
    Error(String, String),
}

fn valid_name(name: &str) -> bool {
    let component = |part: &str| {
        !part.is_empty()
            && !matches!(part, "." | "..")
            && part
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
    };
    name.len() <= 255
        && name
            .split_once('/')
            .is_some_and(|(group, key)| component(group) && component(key))
}

pub struct DataHub {
    streams: BTreeMap<String, Gd<KyberDataStream>>,
    requests: mpsc::Sender<Request>,
    responses: mpsc::Receiver<Response>,
    connector: Connector,
    runtime: Runtime,
}

impl DataHub {
    pub fn new(_session: &crate::backend::Session) -> Result<Self, String> {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .thread_name("kyber-data")
            .enable_all()
            .build()
            .map_err(|e| e.to_string())?;
        #[cfg(feature = "native-sdk")]
        let connector = _session.connector();
        #[cfg(feature = "mock-sdk")]
        let connector = Connector::default();
        let (requests, mut rx) = mpsc::channel(QUEUE);
        let (tx, responses) = mpsc::channel(QUEUE);
        let admin = connector.clone();
        runtime.spawn(async move {
            while let Some(request) = rx.recv().await {
                let response = execute(&admin, request).await;
                if tx.send(response).await.is_err() {
                    break;
                }
            }
        });
        Ok(Self {
            streams: BTreeMap::new(),
            requests,
            responses,
            connector,
            runtime,
        })
    }

    pub fn request(&self, request: Request) -> Result<(), String> {
        if let Request::Register(name) | Request::Unregister(name) = &request
            && !valid_name(name)
        {
            return Err("Expected a group/name stream path".into());
        }
        self.requests
            .try_send(request)
            .map_err(|_| "Data request queue unavailable".into())
    }

    pub fn open(&mut self, name: String) -> Result<Gd<KyberDataStream>, String> {
        if !valid_name(&name) {
            return Err("Expected a group/name stream path".into());
        }
        self.streams.retain(|_, s| s.bind().task.is_some());
        if self.streams.contains_key(&name) || self.streams.len() >= MAX_STREAMS {
            return Err("Stream already open or limit reached".into());
        }
        let (tx, rx) = mpsc::channel(QUEUE);
        let (events, inbox) = mpsc::channel(QUEUE);
        let connector = self.connector.clone();
        let path = name.clone();
        let task = self.runtime.spawn(async move {
            let result = transfer(connector, path, rx, &events).await;
            let _ = events.send(Event::End(result.err())).await;
        });
        let stream = Gd::from_init_fn(|base| KyberDataStream {
            base,
            stream_name: GString::from(&name),
            state: KyberDataStream::OPENING,
            task: Some(task),
            tx,
            inbox,
            error: GString::new(),
        });
        self.streams.insert(name, stream.clone());
        Ok(stream)
    }

    pub fn poll(&mut self) -> Vec<Response> {
        self.streams.retain(|_, s| {
            let mut stream = s.bind_mut();
            stream.poll();
            stream.task.is_some()
        });
        (0..QUEUE)
            .map_while(|_| self.responses.try_recv().ok())
            .collect()
    }
}

impl Drop for DataHub {
    fn drop(&mut self) {
        for stream in self.streams.values_mut() {
            stream.bind_mut().close();
        }
    }
}

#[cfg(feature = "native-sdk")]
async fn execute(connector: &Connector, request: Request) -> Response {
    match request {
        Request::Register(name) => match connector.register(&name).await {
            Ok(()) => Response::Registered(name),
            Err(e) => Response::Error(name, e.to_string()),
        },
        Request::Unregister(name) => match connector.unregister(&name).await {
            Ok(()) => Response::Unregistered(name),
            Err(e) => Response::Error(name, e.to_string()),
        },
        Request::List => match connector.list_streams().await {
            Ok(names) => Response::List(names),
            Err(e) => Response::Error(String::new(), e.to_string()),
        },
    }
}

#[cfg(feature = "mock-sdk")]
async fn execute(connector: &Connector, request: Request) -> Response {
    let mut names = connector.lock().unwrap();
    match request {
        Request::Register(name) => {
            if name == "fixture/denied" {
                return Response::Error(name, "Permission denied".into());
            }
            names.insert(name.clone());
            Response::Registered(name)
        }
        Request::Unregister(name) => {
            names.remove(&name);
            Response::Unregistered(name)
        }
        Request::List => Response::List(names.iter().cloned().collect()),
    }
}

enum Event {
    Open,
    Packet(Vec<u8>),
    End(Option<String>),
}

#[cfg(feature = "native-sdk")]
async fn protocol(connector: Connector, name: String) -> Result<kymux_types::DataProtocol, String> {
    let endpoint = connector.connect(name).await.map_err(|e| e.to_string())?;
    endpoint.ready().await.map_err(|e| e.0)
}

#[cfg(feature = "mock-sdk")]
async fn protocol(connector: Connector, name: String) -> Result<kymux_types::DataProtocol, String> {
    if !connector.lock().unwrap().contains(&name) {
        return Err("Stream not registered".into());
    }
    // Exercise SDK framing in both directions, including partial reads and writes.
    let (reader, writer) = tokio::io::duplex(1024);
    Ok(kymux_types::ipc::create_bi_protocol(reader, writer))
}

async fn transfer(
    connector: Connector,
    name: String,
    mut rx: mpsc::Receiver<Vec<u8>>,
    events: &mpsc::Sender<Event>,
) -> Result<(), String> {
    let (mut send, mut recv) = protocol(connector, name).await?;
    events
        .send(Event::Open)
        .await
        .map_err(|_| "Stream closed")?;
    // Never cancel an in-progress framed read when a packet is sent.
    let upload = async {
        while let Some(bytes) = rx.recv().await {
            send.send(kymux_types::DataPacket {
                payload: bytes.into(),
            })
            .await
            .map_err(|e| e.0)?;
        }
        Ok(())
    };
    let download = async {
        while let Some(packet) = recv.recv().await.map_err(|e| e.0)? {
            if packet.payload.len() > MAX_PACKET {
                return Err("Incoming packet too large".into());
            }
            if events
                .send(Event::Packet(packet.payload.to_vec()))
                .await
                .is_err()
            {
                break;
            }
        }
        Ok(())
    };
    tokio::select! { result = upload => result, result = download => result }
}

#[derive(GodotClass)]
#[class(base=RefCounted,no_init)]
pub(crate) struct KyberDataStream {
    base: Base<RefCounted>,
    #[var(no_set)]
    stream_name: GString,
    #[var(no_set)]
    state: i32,
    task: Option<JoinHandle<()>>,
    tx: mpsc::Sender<Vec<u8>>,
    inbox: mpsc::Receiver<Event>,
    error: GString,
}

#[godot_api]
impl KyberDataStream {
    #[constant]
    const OPENING: i32 = 0;
    #[constant]
    const OPEN: i32 = 1;
    #[constant]
    const CLOSED: i32 = 2;
    #[constant]
    const MAX_PACKET_SIZE: i32 = MAX_PACKET as i32;
    #[signal]
    fn opened();
    #[signal]
    fn packet_received(packet: PackedByteArray);
    #[signal]
    fn error_occurred(message: GString);
    #[signal]
    fn closed();

    #[func]
    fn get_last_error(&self) -> GString {
        self.error.clone()
    }

    #[func]
    fn send_packet(&self, packet: PackedByteArray) -> bool {
        self.state == Self::OPEN
            && packet.len() <= MAX_PACKET
            && self.tx.try_send(packet.as_slice().to_vec()).is_ok()
    }
    #[func]
    fn close(&mut self) {
        if let Some(task) = self.task.take() {
            task.abort();
            self.inbox.close();
            self.state = Self::CLOSED;
            self.base_mut()
                .call_deferred("emit_signal", &["closed".to_variant()]);
        }
    }
}

impl KyberDataStream {
    fn poll(&mut self) {
        if self.task.is_none() {
            return;
        }
        for _ in 0..QUEUE {
            let event = match self.inbox.try_recv() {
                Ok(e) => e,
                Err(mpsc::error::TryRecvError::Empty) => break,
                Err(_) => Event::End(Some("Data worker stopped".into())),
            };
            match event {
                Event::Open => {
                    self.state = Self::OPEN;
                    self.base_mut()
                        .call_deferred("emit_signal", &["opened".to_variant()]);
                }
                Event::Packet(bytes) => {
                    self.base_mut().call_deferred(
                        "emit_signal",
                        &[
                            "packet_received".to_variant(),
                            PackedByteArray::from(bytes.as_slice()).to_variant(),
                        ],
                    );
                }
                Event::End(error) => {
                    if let Some(message) = error {
                        self.error = GString::from(&message);
                        self.base_mut().call_deferred(
                            "emit_signal",
                            &["error_occurred".to_variant(), message.to_variant()],
                        );
                    }
                    self.close();
                    break;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn sdk_rejects_oversized_packet_headers_before_reading_the_payload() {
        use kymux_types::{DataPacket, Serializable};
        let header = (MAX_PACKET as u32 + 1).to_be_bytes();
        let error = DataPacket::read(&mut &header[..]).await.unwrap_err();
        assert_eq!(error.kind(), std::io::ErrorKind::InvalidData);
    }

    #[test]
    fn stream_paths_have_two_safe_components() {
        assert!(valid_name("game/telemetry-1.0"));
        for name in ["game", "", "game/", "/a", "../b", "a/b/c", "a/b?", "a/.."] {
            assert!(!valid_name(name));
        }
    }
}
