use std::sync::atomic::{AtomicUsize, Ordering};

use axum::{
    Json, Router,
    extract::{Multipart, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
    routing::post,
};
use serde_json::{Value, json};
use tokio::{
    task::JoinHandle,
    time::{sleep, timeout},
};

use super::*;

const JPEG: &[u8] = include_bytes!("../fixtures/mock.jpg");

async fn serve(router: Router) -> (String, JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let task = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    (url, task)
}

async fn fixture(State(calls): State<Arc<AtomicUsize>>, mut multipart: Multipart) -> Response {
    let part = multipart.next_field().await.unwrap().unwrap();
    assert_eq!(part.name(), Some("file"));
    assert_eq!(part.file_name(), Some("frame.jpg"));
    assert_eq!(part.content_type(), Some("image/jpeg"));
    assert_eq!(part.bytes().await.unwrap(), JPEG);
    assert!(multipart.next_field().await.unwrap().is_none());
    match calls.fetch_add(1, Ordering::SeqCst) {
        0 => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
        1 => sleep(Duration::from_millis(1100)).await,
        _ => {}
    }
    Json(json!({
        "model": "YOLO26n", "backend": "rust-ncnn",
        "image_width": 800, "image_height": 600,
        "detection_count": 1, "inference_time_ms": 8.0, "total_latency_ms": 11.0,
        "detections": [{
            "class_id": 0, "class_name": "Wolf", "confidence": 0.86,
            "bounding_box": {"x1": 10.0, "y1": 50.0, "x2": 190.0, "y2": 475.0}
        }]
    }))
    .into_response()
}

async fn read_json(response: reqwest::Response) -> Value {
    serde_json::from_slice(&response.bytes().await.unwrap()).unwrap()
}

#[tokio::test]
async fn mock_pipeline_recovers_skips_slots_and_serves_original_jpeg() {
    let (inference, inference_task) = serve(
        Router::new()
            .route("/predict", post(fixture))
            .with_state(Arc::new(AtomicUsize::new(0))),
    )
    .await;
    let state = CameraState::new("mock", "test-camera".into(), Duration::from_secs(3));
    let (camera, camera_task) = serve(state::router(state.clone())).await;
    let http = client(Duration::from_secs(3)).unwrap();
    let startup = http.get(format!("{camera}/health")).send().await.unwrap();
    assert_eq!(startup.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(read_json(startup).await["status"], "starting");
    let pipe = tokio::spawn(run(
        Camera::mock(None).await.unwrap(),
        http.clone(),
        Url::parse(&format!("{inference}/predict")).unwrap(),
        state,
        None,
    ));
    let metrics = timeout(Duration::from_secs(5), async {
        loop {
            let response = http.get(format!("{camera}/metrics")).send().await.unwrap();
            let metrics = read_json(response).await;
            if metrics["successful_frames"].as_u64().unwrap() >= 2 {
                break metrics;
            }
            sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(metrics["status"], "healthy");
    assert_eq!(metrics["failed_frames"], 1);
    assert_eq!(metrics["prediction_requests"]["failed"], 1);
    assert_eq!(metrics["capture_errors"], 0);
    assert!(metrics["skipped_slots"].as_u64().unwrap() >= 1);
    let response = http.get(format!("{camera}/latest")).send().await.unwrap();
    let latest = read_json(response).await;
    assert_eq!(latest["camera_id"], "test-camera");
    assert_eq!(latest["prediction"]["detections"][0]["class_name"], "Wolf");
    let frame_path = latest["frame_path"].as_str().unwrap();
    let downloaded = http
        .get(format!("{camera}{frame_path}"))
        .send()
        .await
        .unwrap();
    assert_eq!(downloaded.headers()[header::CONTENT_TYPE], "image/jpeg");
    assert_eq!(downloaded.headers()[header::CACHE_CONTROL], "no-store");
    assert_eq!(downloaded.bytes().await.unwrap(), JPEG);
    for path in ["/frames/invalid-session/0", "/stream"] {
        assert_eq!(
            http.get(format!("{camera}{path}"))
                .send()
                .await
                .unwrap()
                .status(),
            StatusCode::NOT_FOUND
        );
    }
    pipe.abort();
    camera_task.abort();
    inference_task.abort();
}

#[tokio::test]
async fn rejects_large_malformed_and_timed_out_inference_responses() {
    let (url, task) = serve(
        Router::new()
            .route(
                "/oversized",
                post(|| async { vec![0_u8; 2 * 1024 * 1024 + 1] }),
            )
            .route("/malformed", post(|| async { "{}" }))
            .route(
                "/slow",
                post(|| async {
                    sleep(Duration::from_secs(2)).await;
                    "{}"
                }),
            ),
    )
    .await;
    let http = client(Duration::from_millis(350)).unwrap();
    use inference::PredictError::{InvalidPrediction, ResponseTooLarge, Timeout};
    for (path, error) in [
        ("oversized", ResponseTooLarge),
        ("malformed", InvalidPrediction),
        ("slow", Timeout),
    ] {
        let endpoint = Url::parse(&format!("{url}/{path}")).unwrap();
        let result =
            inference::predict(&http, &endpoint, axum::body::Bytes::from_static(JPEG)).await;
        assert_eq!(result.unwrap_err(), error);
    }
    task.abort();
}
