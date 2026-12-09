use super::*;
use axum::{body::Bytes, extract::Multipart, routing::post};
use futures_util::{SinkExt, StreamExt};
use tokio::{net::TcpStream, time::sleep};
use tokio_tungstenite::{
    MaybeTlsStream, WebSocketStream, connect_async, tungstenite::Message as ClientMessage,
};

struct TestDir(std::path::PathBuf);
impl TestDir {
    fn new() -> Self {
        Self(env::temp_dir().join(format!("where-wolf-{}", Uuid::new_v4())))
    }
}
impl Drop for TestDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn rules() -> detection::Rules {
    detection::Rules {
        camera_id: "camera-1".into(),
        target: "Wolf".into(),
        threshold: 0.6,
        consecutive: 3,
        max_age_ms: 10_000,
        speaker: true,
        telegram: true,
    }
}

fn wire(session: Uuid, slot: u64, wall: u64, confidence: Option<f64>, failed: bool) -> Value {
    let mut frame = json!({"camera_id":"camera-1", "session_id":session, "slot":slot,
        "captured_at_unix_ms":wall, "frame_path":"/untrusted",
    });
    if failed {
        frame["failure"] = json!("inference");
        return json!({"version": VERSION, "kind": "failed", "frame":frame});
    }
    let detections: Vec<_> = confidence
        .map(|confidence| {
            json!({"class_id":0, "class_name":"Wolf",
        "confidence":confidence,"bounding_box":{"x1":20,"y1":20,"x2":100,"y2":150}})
        })
        .into_iter()
        .collect();
    frame["prediction"] = json!({"model":"YOLO26n","backend":"rust-ncnn","image_width":800,
        "image_height":600,"detection_count":detections.len(), "detections":detections});
    json!({"version":VERSION,"kind":"success","frame":frame})
}

#[test]
fn confirms_once_and_resets_on_gaps_failures_expiry_and_session_changes() {
    let mut detector = Detector::new(rules(), vec![]);
    let now = Instant::now();
    let session = Uuid::new_v4();
    let wall = 20_000;
    let mut push = |session, slot, timestamp, confidence, failed| {
        detector.ingest(
            serde_json::from_value(wire(session, slot, timestamp, confidence, failed)).unwrap(),
            wall,
            now,
        )
    };
    for (slot, confidence) in [
        (0, 0.95),
        (0, 0.95),
        (1, 0.59),
        (2, 0.95),
        (4, 0.95),
        (5, 0.95),
    ] {
        assert!(push(session, slot, wall, Some(confidence), false).is_none());
    }
    assert!(push(session, 6, wall, Some(0.6), false).is_some());
    assert!(push(session, 7, wall, Some(0.95), false).is_none());
    assert!(push(session, 8, wall, None, true).is_none());
    assert!(push(session, 9, wall, Some(0.95), false).is_none());
    assert!(push(session, 10, wall - 12_000, Some(0.95), false).is_none());
    assert!(push(session, 11, wall, Some(0.95), false).is_none());
    assert!(push(session, 10, wall, Some(0.95), false).is_none());
    assert!(push(session, 3, wall, Some(0.95), false).is_none());
    assert!(push(session, 12, wall, Some(0.95), false).is_none());
    let next = Uuid::new_v4();
    assert!(push(next, 0, wall, Some(0.95), false).is_none());
    assert!(push(session, 13, wall, Some(0.95), false).is_none());
    assert!(push(next, 1, wall, Some(0.95), false).is_none());
    assert!(push(next, 2, wall, Some(0.95), false).is_some());
    assert!(push(next, 3, wall, None, false).is_none());
    let counters = serde_json::to_value(&detector.counters).unwrap();
    for (field, count) in [
        ("duplicate", 2),
        ("missing_slots", 1),
        ("expired", 1),
        ("out_of_order", 2),
        ("inference_errors", 1),
    ] {
        assert_eq!(counters[field], count, "{field}");
    }
    assert_eq!(detector.stats(now).confirmed_events, 2);
    assert!(
        detector
            .stats(now + Duration::from_secs(299))
            .positive_frames
            > 0
    );
    assert_eq!(
        detector
            .stats(now + Duration::from_secs(300))
            .positive_frames,
        0
    );
}

type Socket = WebSocketStream<MaybeTlsStream<TcpStream>>;

async fn serve(router: Router) -> (String, JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let task = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    (url, task)
}

async fn connect(http: &str, path: &str) -> Socket {
    connect_async(format!("{}{path}", http.replacen("http:", "ws:", 1)))
        .await
        .unwrap()
        .0
}

async fn send_frame(socket: &mut Socket, session: Uuid, slot: u64, positive: bool) {
    socket
        .send(ClientMessage::Text(
            wire(session, slot, unix_ms(), positive.then_some(0.9), false)
                .to_string()
                .into(),
        ))
        .await
        .unwrap();
}

fn config(directory: &TestDir, origin: &str, endpoint: Option<&str>, speaker: Mode) -> Config {
    Config {
        rules: rules(),
        photo_origin: reqwest::Url::parse(origin).unwrap(),
        gallery: directory.0.clone(),
        alert_age: Duration::from_secs(15),
        telegram: config::Telegram {
            mode: Mode::Mock,
            endpoint: endpoint.map(|url| reqwest::Url::parse(url).unwrap()),
            chat: "mock-chat".into(),
            cooldown: Duration::from_secs(60),
            timeout: Duration::from_secs(2),
            attempts: 2,
        },
        speaker: config::Speaker {
            mode: speaker,
            device: "not-an-alsa-device".into(),
            wav: directory.0.join("missing.wav"),
            cooldown: Duration::from_secs(60),
            timeout: Duration::from_secs(2),
        },
    }
}

async fn until(mut condition: impl AsyncFnMut() -> bool) {
    timeout(Duration::from_secs(8), async {
        while !condition().await {
            sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("timed out waiting for service state");
}

fn jpeg(slot: u64) -> Bytes {
    Bytes::from(vec![0xff, 0xd8, slot as u8, 0xff, 0xd9])
}

#[derive(Default)]
struct MockCalls {
    photos: Vec<(Uuid, u64)>,
    telegram: Vec<(String, Option<Bytes>)>,
}

#[tokio::test]
async fn websocket_reconnect_confirmation_exact_photo_telegram_and_gallery_restart() {
    let directory = TestDir::new();
    let calls = Arc::new(Mutex::new(MockCalls::default()));
    let (mock, mock_task) = serve(Router::new()
        .route("/frames/{session}/{slot}", get(|State(calls): State<Arc<Mutex<MockCalls>>>,
            Path((session, slot)): Path<(Uuid, u64)>| async move {
            calls.lock().unwrap().photos.push((session, slot));
            ([(header::CONTENT_TYPE, "image/jpeg")], jpeg(slot))
        }))
        .route("/sendPhoto", post(|State(calls): State<Arc<Mutex<MockCalls>>>, mut payload: Multipart| async move {
            let mut caption = None;
            let mut photo = None;
            while let Some(field) = payload.next_field().await.unwrap() {
                match field.name() {
                    Some("caption") => caption = Some(field.text().await.unwrap()),
                    Some("photo") => {
                        assert_eq!(field.content_type(), Some("image/jpeg"));
                        photo = Some(field.bytes().await.unwrap());
                    }
                    Some("chat_id") => assert_eq!(field.text().await.unwrap(), "mock-chat"),
                    _ => panic!("unexpected field"),
                }
            }
            calls.lock().unwrap().telegram.push((caption.unwrap(), photo));
            Json(json!({"ok":true}))
        })).with_state(calls.clone())).await;
    let (stop, _) = watch::channel(false);
    let (app, tasks) = application(
        config(&directory, &mock, Some(&(mock.clone() + "/")), Mode::Mock),
        stop.subscribe(),
    )
    .await
    .unwrap();
    let (endpoint, http_task) = serve(router(app.clone())).await;
    let mut feed = connect(&endpoint, "/ws/events").await;
    let first = feed.next().await.unwrap().unwrap();
    let first: Value = serde_json::from_str(first.to_text().unwrap()).unwrap();
    assert_eq!(first["type"], "snapshot");
    let session = Uuid::new_v4();
    let mut input = connect(&endpoint, "/ws/camera").await;
    send_frame(&mut input, session, 0, true).await;
    send_frame(&mut input, session, 1, true).await;
    until(async || app.stats().positive_frames == 2).await;
    assert!(calls.lock().unwrap().photos.is_empty());
    input.close(None).await.unwrap();
    let mut input = connect(&endpoint, "/ws/camera").await;
    send_frame(&mut input, session, 2, true).await;
    until(async || {
        app.gallery.entries().await.first().is_some_and(|event| {
            event.telegram == Delivery::Mocked && event.speaker == Delivery::Mocked
        })
    })
    .await;
    let first_event = app.gallery.entries().await.pop().unwrap();
    {
        let calls = calls.lock().unwrap();
        assert_eq!(calls.photos, [(session, 2)]);
        assert_eq!(calls.telegram[0].1.as_ref().unwrap(), &jpeg(2));
        assert!(calls.telegram[0].0.contains("camera-1") && calls.telegram[0].0.contains("90.0%"));
    }
    let event_message = timeout(Duration::from_secs(3), async {
        loop {
            let message = feed.next().await.unwrap().unwrap();
            let packet: Value = serde_json::from_str(message.to_text().unwrap()).unwrap();
            if packet["type"] == "event" {
                break packet;
            }
        }
    })
    .await
    .unwrap();
    assert_eq!(event_message["event"]["id"], first_event.id.to_string());
    assert_eq!(first_event.speaker, Delivery::Mocked);
    assert_eq!(app.health()["camera_connections"], 2);
    for n in 1..7 {
        let start = 4 * n - 1;
        send_frame(&mut input, session, start, false).await;
        for offset in 1..=3 {
            send_frame(&mut input, session, start + offset, true).await;
        }
        until(async || {
            app.gallery.entries().await.first().is_some_and(|event| {
                event.frame.slot == start + 3
                    && event.telegram == Delivery::Cooldown
                    && event.speaker == Delivery::Cooldown
            })
        })
        .await;
    }
    assert_eq!(app.stats().confirmed_events, 7);
    assert_eq!(app.stats().positive_frames, 21);
    assert_eq!(app.gallery.entries().await.len(), 5);
    assert_eq!(app.gallery.entries().await[0].frame.slot, 26);
    assert!(app.gallery.photo(first_event.id).await.is_none());
    assert_eq!(calls.lock().unwrap().telegram.len(), 1);
    assert_eq!(calls.lock().unwrap().photos.len(), 7);
    let last = app.gallery.entries().await.remove(0);
    let response = client(IO_TIMEOUT)
        .unwrap()
        .get(format!("{endpoint}/photos/{}", last.id))
        .send()
        .await
        .unwrap();
    assert_eq!(response.bytes().await.unwrap(), jpeg(26));
    until(async || {
        tokio::fs::read(directory.0.join("catalog.json"))
            .await
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Vec<detection::Event>>(&bytes).ok())
            .is_some_and(|entries| {
                entries.last().is_some_and(|event| {
                    event.id == last.id
                        && event.telegram == Delivery::Cooldown
                        && event.speaker == Delivery::Cooldown
                })
            })
    })
    .await;
    http_task.abort();
    mock_task.abort();
    for task in tasks {
        task.abort();
        let _ = task.await;
    }
    let (reload, entries) = Gallery::open(directory.0.clone()).await.unwrap();
    assert_eq!(entries.len(), 5);
    assert_eq!(reload.photo(last.id).await.unwrap(), jpeg(26));
    assert_eq!(reload.entries().await[0].telegram, Delivery::Cooldown);
    let mut restarted = Detector::new(rules(), entries);
    let now = Instant::now();
    let timestamp = unix_ms();
    for slot in 26..=30 {
        let frame =
            serde_json::from_value(wire(session, slot, timestamp, Some(0.9), false)).unwrap();
        assert!(restarted.ingest(frame, timestamp, now).is_none());
    }
}

#[tokio::test]
async fn telegram_failure_and_backpressure_leave_speaker_and_detection_running() {
    let directory = TestDir::new();
    let attempts = Arc::new(AtomicU64::default());
    let (mock, mock_task) = serve(
        Router::new()
            .route(
                "/frames/{session}/{slot}",
                get(|| async { StatusCode::NOT_FOUND }),
            )
            .route(
                "/sendMessage",
                post(
                    |State(attempts): State<Arc<AtomicU64>>, mut body: Multipart| async move {
                        assert!(body.next_field().await.unwrap().is_some());
                        attempts.fetch_add(1, Relaxed);
                        (
                            StatusCode::SERVICE_UNAVAILABLE,
                            Json(json!({"ok":false,"error_code":503})),
                        )
                    },
                ),
            )
            .with_state(attempts.clone()),
    )
    .await;
    let (stop, _) = watch::channel(false);
    let mut options = config(&directory, &mock, Some(&(mock.clone() + "/")), Mode::Mock);
    options.rules.consecutive = 1;
    let (app, tasks) = application(options, stop.subscribe()).await.unwrap();
    let session = Uuid::new_v4();
    for i in 0..44 {
        app.ingest(
            serde_json::from_value(wire(
                session,
                i,
                unix_ms(),
                (i % 2 == 0).then_some(0.95),
                false,
            ))
            .unwrap(),
        );
    }
    assert_eq!(app.stats().confirmed_events, 22);
    assert_eq!(app.health()["counters"]["photo_queue_dropped"], 14);
    assert_eq!(app.notifications()["speaker"]["queue_dropped"], 18);
    assert!(
        app.notifications()["telegram"]["queue_dropped"]
            .as_u64()
            .unwrap()
            > 0
    );
    until(async || app.notifications()["telegram"]["failures"] == 1).await;
    assert_eq!(attempts.load(Relaxed), 2);
    assert!(
        app.recent()
            .iter()
            .any(|event| event.speaker == Delivery::Mocked)
    );
    assert!(
        app.recent()
            .iter()
            .any(|event| event.photo == Photo::Unavailable)
    );
    assert_eq!(app.stats().positive_frames, 22);
    mock_task.abort();
    for task in tasks {
        task.abort();
        let _ = task.await;
    }
}

#[tokio::test]
async fn unavailable_speaker_does_not_stop_telegram_or_photos() {
    let directory = TestDir::new();
    let (mock, mock_task) = serve(Router::new().route(
        "/frames/{session}/{slot}",
        get(|| async { ([(header::CONTENT_TYPE, "image/jpeg")], jpeg(2)) }),
    ))
    .await;
    let (stop, _) = watch::channel(false);
    let (app, tasks) = application(
        config(&directory, &mock, None, Mode::Enabled),
        stop.subscribe(),
    )
    .await
    .unwrap();
    let session = Uuid::new_v4();
    for i in 0..3 {
        app.ingest(serde_json::from_value(wire(session, i, unix_ms(), Some(0.95), false)).unwrap());
    }
    until(async || {
        app.recent()[0].speaker == Delivery::Failed && app.recent()[0].telegram == Delivery::Mocked
    })
    .await;
    assert_eq!(app.gallery.entries().await.len(), 1);
    assert_eq!(app.notifications()["speaker"]["failures"], 1);
    mock_task.abort();
    for task in tasks {
        task.abort();
        let _ = task.await;
    }
}
