use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use reqwest::{Client, Url};
use serde::Deserialize;
use tokio::time::{Instant, MissedTickBehavior, interval, sleep, timeout};
use tokio_tungstenite::{
    connect_async_with_config,
    tungstenite::{Message, protocol::WebSocketConfig},
};

use crate::{
    App,
    state::{Envelope, FeedPacket, Link, Service, ServiceState},
};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(3);
const FEED_TIMEOUT: Duration = Duration::from_secs(6);

pub async fn events(app: App, url: Url) {
    let options = WebSocketConfig::default()
        .read_buffer_size(4096)
        .write_buffer_size(0)
        .max_message_size(Some(128 * 1024))
        .max_frame_size(Some(128 * 1024));
    let mut backoff = 1u64;
    loop {
        let connection = timeout(
            CONNECT_TIMEOUT,
            connect_async_with_config(url.as_str(), Some(options), true),
        )
        .await;
        if let Ok(Ok((mut socket, _))) = connection {
            let mut last_packet = Instant::now();
            let mut received_snapshot = false;
            loop {
                let remaining = FEED_TIMEOUT.saturating_sub(last_packet.elapsed());
                if remaining.is_zero() {
                    app.link(Link::Stale);
                    break;
                }
                match timeout(remaining, socket.next()).await {
                    Ok(Some(Ok(Message::Text(text)))) => {
                        let Ok(envelope) = serde_json::from_str::<Envelope>(&text) else {
                            continue;
                        };
                        if envelope.version != 1 {
                            continue;
                        }
                        if matches!(envelope.packet, FeedPacket::Snapshot { .. }) {
                            received_snapshot = true;
                        }
                        if !received_snapshot {
                            continue;
                        }
                        last_packet = Instant::now();
                        backoff = 1;
                        app.feed(envelope.packet);
                    }
                    Ok(Some(Ok(Message::Ping(payload)))) => {
                        if !matches!(
                            timeout(CONNECT_TIMEOUT, socket.send(Message::Pong(payload))).await,
                            Ok(Ok(()))
                        ) {
                            app.link(Link::Disconnected);
                            break;
                        }
                    }
                    Ok(Some(Ok(Message::Pong(_)))) => {}
                    Err(_) => {
                        app.link(Link::Stale);
                        break;
                    }
                    _ => {
                        app.link(Link::Disconnected);
                        break;
                    }
                }
            }
        } else {
            app.link(Link::Disconnected);
        }
        sleep(Duration::from_secs(backoff)).await;
        backoff = (backoff * 2).min(8);
    }
}

#[derive(Deserialize)]
struct HealthBody {
    status: String,
    mode: Option<String>,
    model_loaded: Option<bool>,
}

async fn probe(client: &Client, url: Url, camera: bool) -> Service {
    let response = match client.get(url).send().await {
        Ok(response) => response,
        Err(_) => {
            return Service {
                state: ServiceState::Disconnected,
                detail: "Health endpoint did not respond",
            };
        }
    };
    let success = response.status().is_success();
    let body = crate::bounded_body(response, 16 * 1024)
        .await
        .and_then(|bytes| serde_json::from_slice::<HealthBody>(&bytes).ok());
    let Some(body) = body else {
        return Service {
            state: ServiceState::Unavailable,
            detail: "Invalid health response",
        };
    };
    match (camera, success, body.status.as_str(), body.model_loaded) {
        (true, true, "healthy", _) => Service {
            state: ServiceState::Healthy,
            detail: if body.mode.as_deref() == Some("mock") {
                "Mock camera input"
            } else {
                "Capturing frames"
            },
        },
        (true, _, "starting", _) => Service {
            state: ServiceState::Starting,
            detail: "Waiting for a successful frame",
        },
        (true, _, "stale", _) => Service {
            state: ServiceState::Unavailable,
            detail: "Last successful frame is stale",
        },
        (false, true, "healthy", Some(true)) => Service {
            state: ServiceState::Healthy,
            detail: "Model loaded",
        },
        (false, _, _, Some(false)) => Service {
            state: ServiceState::Starting,
            detail: "Awaiting model readiness",
        },
        _ => Service {
            state: ServiceState::Unhealthy,
            detail: "Health check reported a fault",
        },
    }
}

pub async fn check_health(app: App, client: Client, camera: Url, inference: Url) {
    let mut ticks = interval(Duration::from_secs(10));
    ticks.set_missed_tick_behavior(MissedTickBehavior::Skip);
    loop {
        ticks.tick().await;
        let (camera, inference) = tokio::join!(
            probe(&client, camera.clone(), true),
            probe(&client, inference.clone(), false)
        );
        app.health(camera, inference);
    }
}
