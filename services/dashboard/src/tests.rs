use std::sync::atomic::{AtomicUsize, Ordering};

use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio::{sync::Notify, task::JoinHandle, time::sleep};
use tokio_tungstenite::{connect_async, tungstenite::Message as ClientMessage};

use super::*;
use crate::metrics::HostSample;

async fn serve(router: Router) -> (String, JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let task = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    (format!("http://{address}"), task)
}

fn web(app: App, event_origin: Url) -> Web {
    // Keep an independent sender alive for the lifetime of these test routers.
    // A receiver created from a closed sender would shut down the viewer immediately.
    let (keepalive, stopping) = watch::channel(false);
    tokio::spawn(async move { keepalive.closed().await });
    Web {
        app,
        client: client().unwrap(),
        event_origin,
        viewers: Arc::new(Semaphore::new(8)),
        downloads: Arc::new(Semaphore::new(8)),
        photo_upstream: Arc::new(Semaphore::new(4)),
        stopping,
    }
}

fn snapshot(app: &App) -> Value {
    serde_json::from_str(&app.subscribe().0).unwrap()
}

fn photo_fixture(id: Uuid) -> Value {
    json!({"id": id, "camera_id":"camera-1", "captured_at_unix_ms":123,
        "detection":{"class_name":"Wolf", "confidence":0.86},
        "telegram":"disabled", "speaker":"disabled"})
}

async fn until(mut condition: impl FnMut() -> bool) {
    timeout(Duration::from_secs(5), async {
        while !condition() {
            sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn websocket_sends_one_snapshot_then_incremental_samples_and_resumes() {
    let app = App::new("mock", "Wolf".into());
    app.sample(1000, HostSample::default());
    let (address, task) = serve(router(web(
        app.clone(),
        Url::parse("http://unused").unwrap(),
    )))
    .await;
    let url = format!("{}/ws", address.replacen("http:", "ws:", 1));
    let mut socket = connect_async(&url).await.unwrap().0;
    let packet = socket.next().await.unwrap().unwrap();
    let initial: Value = serde_json::from_str(packet.to_text().unwrap()).unwrap();
    assert_eq!(initial["type"], "snapshot");
    assert_eq!(initial["history"].as_array().unwrap().len(), 1);
    app.sample(
        2000,
        HostSample {
            cpu_percent: Some(50.0),
            ..HostSample::default()
        },
    );
    let packet = socket.next().await.unwrap().unwrap();
    let update: Value = serde_json::from_str(packet.to_text().unwrap()).unwrap();
    assert_eq!(update["type"], "sample");
    assert_eq!(update["sample"]["host"]["cpu_percent"], 50.0);
    assert!(update.get("history").is_none());
    socket.send(ClientMessage::Close(None)).await.unwrap();
    let mut socket = connect_async(&url).await.unwrap().0;
    let packet = socket.next().await.unwrap().unwrap();
    let after: Value = serde_json::from_str(packet.to_text().unwrap()).unwrap();
    assert_eq!(after["history"].as_array().unwrap().len(), 2);
    task.abort();
}

#[tokio::test]
async fn event_feed_disconnects_without_dropping_the_gallery_and_reconnects() {
    let notify = Arc::new(Notify::new());
    let count = Arc::new(AtomicUsize::new(0));
    let id = Uuid::from_u128(1);
    let (address, task) = serve(Router::new().route(
        "/ws/events",
        get({
            let notify = notify.clone();
            let count = count.clone();
            move |ws: WebSocketUpgrade| {
                let notify = notify.clone();
                let count = count.clone();
                async move {
                    ws.on_upgrade(move |mut socket| async move {
                        let connection = count.fetch_add(1, Ordering::Relaxed);
                        let packet = json!({"version":1,"type":"snapshot",
                        "health":{"status":"healthy","camera_connected":1},
                        "stats":{"positive_frames":connection + 1,"confirmed_events":1},
                        "notifications":{"telegram":{"mode":"disabled","last_outcome":null},
                                         "speaker":{"mode":"disabled","last_outcome":null}},
                        "photos":[photo_fixture(id)]});
                        socket
                            .send(Message::Text(packet.to_string().into()))
                            .await
                            .unwrap();
                        if connection == 0 {
                            notify.notified().await;
                            let _ = socket.send(Message::Close(None)).await;
                        } else {
                            let _ = socket.recv().await;
                        }
                    })
                }
            }
        }),
    ))
    .await;
    let app = App::new("mock", "Wolf".into());
    let link = tokio::spawn(upstream::events(
        app.clone(),
        Url::parse(&format!(
            "{}/ws/events",
            address.replacen("http:", "ws:", 1)
        ))
        .unwrap(),
    ));
    until(|| snapshot(&app)["detection"]["positive_frames"] == 1).await;
    notify.notify_one();
    until(|| snapshot(&app)["link"] == "disconnected").await;
    let disconnected = snapshot(&app);
    assert_eq!(disconnected["photos"][0]["id"], id.to_string());
    assert!(disconnected["detection"].is_null());
    until(|| snapshot(&app)["detection"]["positive_frames"] == 2).await;
    assert_eq!(snapshot(&app)["link"], "live");
    link.abort();
    task.abort();
}

#[tokio::test]
async fn photo_proxy_only_fetches_retained_ids_and_preserves_original_bytes() {
    let id = Uuid::from_u128(42);
    let calls = Arc::new(AtomicUsize::new(0));
    let jpeg: &[u8] = &[0xff, 0xd8, 0, 0xff, 0xd9];
    let (origin, upstream) = serve(Router::new().route(
        "/photos/{id}",
        get({
            let calls = calls.clone();
            move |Path(photo): Path<Uuid>| {
                let calls = calls.clone();
                async move {
                    assert_eq!(id, photo);
                    calls.fetch_add(1, Ordering::Relaxed);
                    ([(header::CONTENT_TYPE, "image/jpeg")], jpeg)
                }
            }
        }),
    ))
    .await;
    let app = App::new("mock", "Wolf".into());
    app.feed(state::FeedPacket::Gallery {
        photos: vec![serde_json::from_value(photo_fixture(id)).unwrap()],
    });
    let (dashboard, task) = serve(router(web(app, Url::parse(&origin).unwrap()))).await;
    let client = client().unwrap();
    let missing = client
        .get(format!("{dashboard}/api/photos/{}", Uuid::nil()))
        .send()
        .await
        .unwrap();
    assert_eq!(missing.status(), StatusCode::NOT_FOUND);
    assert_eq!(calls.load(Ordering::Relaxed), 0);
    let response = client
        .get(format!("{dashboard}/api/photos/{id}"))
        .send()
        .await
        .unwrap();
    assert_eq!(response.headers()[header::CONTENT_TYPE], "image/jpeg");
    assert!(
        response.headers()[header::CACHE_CONTROL]
            .to_str()
            .unwrap()
            .contains("immutable")
    );
    assert_eq!(response.bytes().await.unwrap(), jpeg);
    assert_eq!(calls.load(Ordering::Relaxed), 1);
    task.abort();
    upstream.abort();
}

#[tokio::test]
async fn queues_five_gallery_downloads_against_the_four_request_upstream_limit() {
    let gate = Arc::new(Semaphore::new(4));
    let (origin, upstream) = serve(Router::new().route(
        "/photos/{id}",
        get(move || {
            let gate = gate.clone();
            async move {
                let Ok(_permit) = gate.try_acquire_owned() else {
                    return StatusCode::SERVICE_UNAVAILABLE.into_response();
                };
                sleep(Duration::from_millis(40)).await;
                (
                    [(header::CONTENT_TYPE, "image/jpeg")],
                    Bytes::from_static(&[0xff, 0xd8, 0xff, 0xd9]),
                )
                    .into_response()
            }
        }),
    ))
    .await;
    let app = App::new("mock", "Wolf".into());
    let ids = (1..=5).map(Uuid::from_u128).collect::<Vec<_>>();
    let photos = ids
        .iter()
        .map(|id| serde_json::from_value(photo_fixture(*id)).unwrap())
        .collect();
    app.feed(state::FeedPacket::Gallery { photos });
    let (dashboard, task) = serve(router(web(app, Url::parse(&origin).unwrap()))).await;
    let client = client().unwrap();
    let mut requests = tokio::task::JoinSet::new();
    for id in ids {
        let url = format!("{dashboard}/api/photos/{id}");
        let client = client.clone();
        requests.spawn(async move { client.get(url).send().await.unwrap().status() });
    }
    while let Some(response) = requests.join_next().await {
        assert_eq!(response.unwrap(), StatusCode::OK);
    }
    task.abort();
    upstream.abort();
}

#[tokio::test]
async fn health_checks_distinguish_camera_healthy_from_inference_starting() {
    let (origin, task) = serve(
        Router::new()
            .route(
                "/camera",
                get(|| async { Json(json!({"status":"healthy","mode":"mock"})) }),
            )
            .route(
                "/inference",
                get(|| async {
                    (
                        StatusCode::SERVICE_UNAVAILABLE,
                        Json(json!({"status":"unhealthy","model_loaded":false})),
                    )
                }),
            ),
    )
    .await;
    let app = App::new("mock", "Wolf".into());
    let health = tokio::spawn(upstream::check_health(
        app.clone(),
        client().unwrap(),
        Url::parse(&format!("{origin}/camera")).unwrap(),
        Url::parse(&format!("{origin}/inference")).unwrap(),
    ));
    until(|| snapshot(&app)["health"]["camera"]["state"] == "healthy").await;
    let snapshot = snapshot(&app);
    assert_eq!(snapshot["health"]["camera"]["detail"], "Mock camera input");
    assert_eq!(
        snapshot["health"]["inference"]["detail"],
        "Awaiting model readiness"
    );
    health.abort();
    task.abort();
}

#[test]
fn rejects_websocket_browser_origins_from_another_host() {
    let mut headers = HeaderMap::new();
    headers.insert(header::HOST, "127.0.0.1:8080".parse().unwrap());
    headers.insert(header::ORIGIN, "http://127.0.0.1:8080".parse().unwrap());
    assert!(same_origin(&headers));
    headers.insert(
        header::ORIGIN,
        "http://elsewhere.test:8080".parse().unwrap(),
    );
    assert!(!same_origin(&headers));
}
