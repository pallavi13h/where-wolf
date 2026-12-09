use std::{process::Stdio, time::Duration};

use axum::body::Bytes;
use reqwest::{Client, Response, Url, multipart};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};
use tokio::{
    process::Command,
    sync::mpsc,
    time::{Instant, sleep, timeout, timeout_at},
};

use crate::{
    App,
    config::{Mode, Speaker, Telegram},
    detection::{Delivery, Event, FrameKey, Photo, Record},
    gallery::{MAX_JPEG, is_jpeg},
};

const BOT_RESPONSE_LIMIT: usize = 16 * 1024;
pub const PHOTO_QUEUE: usize = 8;
pub const ALERT_QUEUE: usize = 4;

pub struct Job {
    pub event: Record,
    pub deadline: Instant,
}

pub struct TelegramJob {
    pub job: Job,
    pub photo: Option<Bytes>,
}

#[derive(Clone, Copy)]
pub enum Worker {
    Telegram,
    Speaker,
}

pub async fn photos(app: App, client: Client, origin: Url, mut receiver: mpsc::Receiver<Job>) {
    while let Some(job) = receiver.recv().await {
        let frame = job.event.lock().unwrap().frame.clone();
        let mut photo = timeout(crate::IO_TIMEOUT, fetch_photo(&client, &origin, &frame))
            .await
            .ok()
            .flatten();
        if let Some(jpeg) = &photo
            && app.gallery.store(&job.event, jpeg).await.is_err()
        {
            app.storage_error();
            photo = None;
        }
        if photo.is_none() {
            app.photo_error();
            job.event.lock().unwrap().photo = Photo::Unavailable;
        }
        app.publish(&job.event);
        app.publish_gallery().await;
        let record = job.event.clone();
        app.queue_telegram(job, photo);
        if record.lock().unwrap().telegram == Delivery::QueueFull {
            let id = record.lock().unwrap().id;
            if app.gallery.update(id).await.is_err() {
                app.storage_error();
            }
        }
    }
}

async fn read_bounded(mut response: Response, max: usize) -> Option<Bytes> {
    if response
        .content_length()
        .is_some_and(|size| size > max as u64)
    {
        return None;
    }
    let mut buffer = Vec::new();
    while let Some(chunk) = response.chunk().await.ok()? {
        if chunk.len() > max - buffer.len() {
            return None;
        }
        buffer.extend_from_slice(&chunk);
    }
    Some(Bytes::from(buffer.into_boxed_slice()))
}

async fn fetch_photo(client: &Client, origin: &Url, frame: &FrameKey) -> Option<Bytes> {
    // Construct the path from the registered camera origin and the validated session UUID and slot.
    let url = origin
        .join(&format!("/frames/{}/{}", frame.session_id, frame.slot))
        .ok()?;
    let response = client.get(url).send().await.ok()?.error_for_status().ok()?;
    if response
        .headers()
        .get(reqwest::header::CONTENT_TYPE)?
        .to_str()
        .ok()?
        != "image/jpeg"
    {
        return None;
    }
    let jpeg = read_bounded(response, MAX_JPEG).await?;
    is_jpeg(&jpeg).then_some(jpeg)
}

struct Cooldown {
    duration: Duration,
    until: Option<Instant>,
}

impl Cooldown {
    fn new(duration: Duration) -> Self {
        Self {
            duration,
            until: None,
        }
    }

    fn start(&mut self, now: Instant, deadline: Instant) -> Result<(), Delivery> {
        if now >= deadline {
            return Err(Delivery::Expired);
        }
        if self.until.is_some_and(|until| now < until) {
            return Err(Delivery::Cooldown);
        }
        self.until = Some(now + self.duration);
        Ok(())
    }
}

pub async fn telegram(
    app: App,
    client: Client,
    config: Telegram,
    mut jobs: mpsc::Receiver<TelegramJob>,
) {
    let mut cooldown = Cooldown::new(config.cooldown);
    while let Some(TelegramJob { job, photo }) = jobs.recv().await {
        let outcome = match cooldown.start(Instant::now(), job.deadline) {
            Err(outcome) => outcome,
            Ok(()) if config.endpoint.is_none() => Delivery::Mocked,
            Ok(()) => {
                let event = job.event.lock().unwrap().clone();
                send_telegram(&app, &client, &config, &event, photo, job.deadline).await
            }
        };
        app.finish(Worker::Telegram, &job.event, outcome).await;
    }
}

#[derive(serde::Deserialize)]
struct BotResponse {
    ok: bool,
    error_code: Option<u16>,
    parameters: Option<BotParameters>,
}

#[derive(serde::Deserialize)]
struct BotParameters {
    retry_after: Option<u64>,
}

async fn send_telegram(
    app: &App,
    client: &Client,
    config: &Telegram,
    event: &Event,
    mut photo: Option<Bytes>,
    deadline: Instant,
) -> Delivery {
    let timestamp = OffsetDateTime::from_unix_timestamp_nanos(
        i128::from(event.frame.captured_at_unix_ms) * 1_000_000,
    )
    .ok()
    .and_then(|date| date.format(&Rfc3339).ok())
    .unwrap_or_else(|| format!("{} ms UTC epoch", event.frame.captured_at_unix_ms));
    let caption = format!(
        "{} detected by {} at {} (confidence {:.1}%)",
        event.detection.class_name,
        event.frame.camera_id,
        timestamp,
        event.detection.confidence * 100.0
    );
    let endpoint = config.endpoint.as_ref().unwrap();
    for attempt in 0..config.attempts {
        if Instant::now() >= deadline {
            return Delivery::Expired;
        }
        let method = if photo.is_some() {
            "sendPhoto"
        } else {
            "sendMessage"
        };
        let Ok(url) = endpoint.join(method) else {
            return Delivery::Failed;
        };
        let mut form = multipart::Form::new().text("chat_id", config.chat.clone());
        if let Some(jpeg) = &photo {
            let part = multipart::Part::stream_with_length(jpeg.clone(), jpeg.len() as u64)
                .file_name("event.jpg")
                .mime_str("image/jpeg")
                .expect("static JPEG MIME type");
            form = form.part("photo", part).text("caption", caption.clone());
        } else {
            form = form.text("text", caption.clone());
        }
        app.attempt(Worker::Telegram);
        let reply = timeout_at(deadline, async {
            let response = client
                .post(url)
                .timeout(config.timeout)
                .multipart(form)
                .send()
                .await?;
            let status = response.status();
            let body = read_bounded(response, BOT_RESPONSE_LIMIT)
                .await
                .and_then(|bytes| serde_json::from_slice::<BotResponse>(&bytes).ok());
            Ok::<_, reqwest::Error>((status, body))
        })
        .await;
        let mut backoff = Duration::from_secs(1 + u64::from(attempt));
        match reply {
            Err(_) => return Delivery::Expired,
            Ok(Ok((status, body))) => {
                if status.is_success() && body.as_ref().is_some_and(|body| body.ok) {
                    if config.mode == Mode::Mock {
                        return Delivery::Mocked;
                    }
                    return if photo.is_some() {
                        Delivery::PhotoSent
                    } else {
                        Delivery::TextSent
                    };
                }
                let code = body
                    .as_ref()
                    .and_then(|body| body.error_code)
                    .unwrap_or(status.as_u16());
                if code == 400 && photo.is_some() && body.as_ref().is_some_and(|body| !body.ok) {
                    photo = None;
                    continue;
                }
                if code == 429 {
                    if let Some(seconds) = body.and_then(|body| body.parameters?.retry_after) {
                        backoff = backoff.max(Duration::from_secs(seconds));
                    }
                } else if code < 500 && !status.is_server_error() {
                    return Delivery::Failed;
                }
            }
            Ok(Err(_)) => {}
        }
        if attempt + 1 == config.attempts {
            break;
        }
        if backoff >= deadline.saturating_duration_since(Instant::now()) {
            return Delivery::Expired;
        }
        sleep(backoff).await;
    }
    Delivery::Failed
}

pub async fn speaker(app: App, config: Speaker, mut jobs: mpsc::Receiver<Job>) {
    let mut cooldown = Cooldown::new(config.cooldown);
    while let Some(job) = jobs.recv().await {
        let result = match cooldown.start(Instant::now(), job.deadline) {
            Err(outcome) => outcome,
            Ok(()) if config.mode == Mode::Mock => Delivery::Mocked,
            Ok(()) => {
                app.attempt(Worker::Speaker);
                play(&config, job.deadline).await
            }
        };
        app.finish(Worker::Speaker, &job.event, result).await;
    }
}

async fn play(config: &Speaker, deadline: Instant) -> Delivery {
    let mut child = match Command::new("aplay")
        .arg("--quiet")
        .arg(format!("--device={}", config.device))
        .arg("--")
        .arg(&config.wav)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
    {
        Ok(child) => child,
        Err(_) => return Delivery::Failed,
    };
    match timeout_at(deadline.min(Instant::now() + config.timeout), child.wait()).await {
        Ok(Ok(status)) if status.success() => Delivery::Played,
        Ok(_) => Delivery::Failed,
        Err(_) => {
            let _ = child.kill().await;
            Delivery::TimedOut
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cooldown_uses_monotonic_time_and_distinguishes_expired_jobs() {
        let now = Instant::now();
        let deadline = now + Duration::from_secs(90);
        let mut cooldown = Cooldown::new(Duration::from_secs(60));
        assert_eq!(cooldown.start(now, deadline), Ok(()));
        assert_eq!(
            cooldown.start(now + Duration::from_secs(59), deadline),
            Err(Delivery::Cooldown)
        );
        assert_eq!(
            cooldown.start(now + Duration::from_secs(60), deadline),
            Ok(())
        );
        assert_eq!(cooldown.start(deadline, deadline), Err(Delivery::Expired));
    }
}
