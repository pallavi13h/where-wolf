use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering::Relaxed},
    },
    time::Duration,
};

use futures_util::{SinkExt, StreamExt};
use reqwest::Url;
use serde::Serialize;
use serde_json::{Value, json};
use tokio::{
    sync::mpsc,
    task::JoinHandle,
    time::{Instant, interval, sleep, timeout},
};
use tokio_tungstenite::{
    connect_async_with_config,
    tungstenite::{Message, protocol::WebSocketConfig},
};

use crate::{
    state::{Failure, FrameResult},
    unix_ms,
};

const QUEUE_SIZE: usize = 16;
const IO_TIMEOUT: Duration = Duration::from_secs(3);

pub enum Event {
    Success(Arc<FrameResult>),
    Failed {
        camera_id: String,
        session_id: String,
        slot: u64,
        captured_at_unix_ms: u64,
        failure: Failure,
    },
}

impl Event {
    fn timestamp(&self) -> u64 {
        match self {
            Self::Success(frame) => frame.captured_at_unix_ms,
            Self::Failed {
                captured_at_unix_ms,
                ..
            } => *captured_at_unix_ms,
        }
    }

    fn encode(&self) -> String {
        #[derive(Serialize)]
        struct Envelope<T> {
            version: u8,
            kind: &'static str,
            frame: T,
        }
        match self {
            Self::Success(frame) => serde_json::to_string(&Envelope {
                version: 1,
                kind: "success",
                frame: frame.as_ref(),
            }),
            Self::Failed {
                camera_id,
                session_id,
                slot,
                captured_at_unix_ms,
                failure,
            } => serde_json::to_string(&Envelope {
                version: 1,
                kind: "failed",
                frame: json!({
                    "camera_id": camera_id, "session_id": session_id, "slot": slot,
                    "captured_at_unix_ms": captured_at_unix_ms, "failure": failure
                }),
            }),
        }
        .expect("serializable frame event")
    }
}

#[derive(Default)]
pub struct PublisherMetrics {
    configured: AtomicBool,
    connected: AtomicBool,
    sent: AtomicU64,
    dropped: AtomicU64,
    expired: AtomicU64,
    connections: AtomicU64,
    connection_errors: AtomicU64,
}

impl PublisherMetrics {
    pub fn snapshot(&self) -> Value {
        json!({
            "configured": self.configured.load(Relaxed), "connected": self.connected.load(Relaxed),
            "sent": self.sent.load(Relaxed), "queue_dropped": self.dropped.load(Relaxed),
            "expired": self.expired.load(Relaxed), "connections": self.connections.load(Relaxed),
            "connection_errors": self.connection_errors.load(Relaxed)
        })
    }
}

pub struct Publisher {
    sender: mpsc::Sender<Event>,
    metrics: Arc<PublisherMetrics>,
}

impl Publisher {
    pub fn offer(&self, event: Event) {
        if self.sender.try_send(event).is_err() {
            self.metrics.dropped.fetch_add(1, Relaxed);
        }
    }
}

pub fn start(
    url: Url,
    max_age_ms: u64,
    metrics: Arc<PublisherMetrics>,
) -> (Publisher, JoinHandle<()>) {
    let (sender, receiver) = mpsc::channel(QUEUE_SIZE);
    metrics.configured.store(true, Relaxed);
    let task = tokio::spawn(publish(url, max_age_ms, receiver, metrics.clone()));
    (Publisher { sender, metrics }, task)
}

async fn publish(
    url: Url,
    max_age_ms: u64,
    mut receiver: mpsc::Receiver<Event>,
    metrics: Arc<PublisherMetrics>,
) {
    let config = WebSocketConfig::default()
        .read_buffer_size(4096)
        .write_buffer_size(0)
        .max_message_size(Some(4096))
        .max_frame_size(Some(4096));
    let mut pending: Option<Event> = None;
    loop {
        if receiver.is_closed() {
            return;
        }
        let result = timeout(
            IO_TIMEOUT,
            connect_async_with_config(url.as_str(), Some(config), true),
        )
        .await;
        if let Ok(Ok((mut socket, _))) = result {
            metrics.connected.store(true, Relaxed);
            metrics.connections.fetch_add(1, Relaxed);
            let mut heartbeat = interval(Duration::from_secs(10));
            let mut last_input = Instant::now();
            loop {
                if let Some(event) = pending.take() {
                    if unix_ms().saturating_sub(event.timestamp()) > max_age_ms {
                        metrics.expired.fetch_add(1, Relaxed);
                    } else if matches!(
                        timeout(
                            IO_TIMEOUT,
                            socket.send(Message::Text(event.encode().into()))
                        )
                        .await,
                        Ok(Ok(()))
                    ) {
                        metrics.sent.fetch_add(1, Relaxed);
                    } else {
                        pending = Some(event);
                        break;
                    }
                }
                tokio::select! {
                    message = socket.next() => match message {
                        Some(Ok(Message::Close(_))) | Some(Err(_)) | None => break,
                        Some(Ok(_)) => last_input = Instant::now(),
                    },
                    event = receiver.recv() => {
                        if event.is_none() { return; }
                        pending = event;
                    },
                    _ = heartbeat.tick() => {
                        if last_input.elapsed() >= Duration::from_secs(30)
                            || !matches!(timeout(IO_TIMEOUT, socket.send(Message::Ping(Default::default()))).await, Ok(Ok(()))) {
                            break;
                        }
                    }
                }
            }
            metrics.connected.store(false, Relaxed);
        }
        metrics.connection_errors.fetch_add(1, Relaxed);
        sleep(Duration::from_secs(1)).await;
    }
}
