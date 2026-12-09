use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::broadcast;
use uuid::Uuid;

use crate::metrics::HostSample;

const HISTORY_LIMIT: usize = 300;
const WINDOW_MS: u64 = 300_000;
const GALLERY_LIMIT: usize = 5;

#[derive(Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Link {
    Starting,
    Live,
    Stale,
    Disconnected,
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ServiceState {
    Starting,
    Healthy,
    Unhealthy,
    Disconnected,
    Unavailable,
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Service {
    pub state: ServiceState,
    pub detail: &'static str,
}

impl Service {
    fn starting() -> Self {
        Self {
            state: ServiceState::Starting,
            detail: "Waiting for a health check",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Health {
    pub camera: Service,
    pub inference: Service,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
pub struct DetectionTotals {
    pub positive_frames: u64,
    pub confirmed_events: u64,
}

#[derive(Clone, Deserialize, Serialize, PartialEq)]
pub struct WorkerStatus {
    pub mode: String,
    pub last_outcome: Option<String>,
}

#[derive(Clone, Deserialize, Serialize, PartialEq)]
pub struct Notifications {
    pub telegram: WorkerStatus,
    pub speaker: WorkerStatus,
}

#[derive(Clone, Deserialize, Serialize)]
pub struct Detection {
    pub class_name: String,
    pub confidence: f64,
}

#[derive(Clone, Deserialize, Serialize)]
pub struct Photo {
    pub id: Uuid,
    pub camera_id: String,
    pub captured_at_unix_ms: u64,
    pub detection: Detection,
    pub telegram: String,
    pub speaker: String,
}

#[derive(Deserialize)]
pub struct EventHealth {
    pub status: String,
    pub camera_connected: u64,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum FeedPacket {
    Snapshot {
        health: EventHealth,
        stats: DetectionTotals,
        notifications: Notifications,
        photos: Vec<Photo>,
    },
    Stats {
        health: EventHealth,
        stats: DetectionTotals,
        notifications: Notifications,
    },
    Gallery {
        photos: Vec<Photo>,
    },
    Event {
        event: Photo,
    },
}

#[derive(Deserialize)]
pub struct Envelope {
    pub version: u8,
    #[serde(flatten)]
    pub packet: FeedPacket,
}

#[derive(Serialize)]
struct Sample {
    timestamp_ms: u64,
    host: HostSample,
    detection: Option<DetectionTotals>,
}

struct Data {
    history: VecDeque<Sample>,
    gallery: Vec<Photo>,
    detection: Option<DetectionTotals>,
    link: Link,
    event_manager: Option<Service>,
    notifications: Option<Notifications>,
    health: Health,
}

#[derive(Clone)]
pub struct App {
    data: Arc<Mutex<Data>>,
    updates: broadcast::Sender<Arc<str>>,
    pub metrics_source: &'static str,
    alert_class: String,
}

impl App {
    pub fn new(metrics_source: &'static str, alert_class: String) -> Self {
        let (updates, _) = broadcast::channel(24);
        Self {
            data: Arc::new(Mutex::new(Data {
                history: VecDeque::with_capacity(HISTORY_LIMIT),
                gallery: Vec::new(),
                detection: None,
                link: Link::Starting,
                event_manager: None,
                notifications: None,
                health: Health {
                    camera: Service::starting(),
                    inference: Service::starting(),
                },
            })),
            updates,
            metrics_source,
            alert_class,
        }
    }

    fn send(&self, packet: Value) {
        let _ = self.updates.send(packet.to_string().into());
    }

    pub fn subscribe(&self) -> (String, broadcast::Receiver<Arc<str>>) {
        let state = self.data.lock().unwrap();
        let snapshot = json!({"type": "snapshot", "metrics_source": self.metrics_source, "alert_class": self.alert_class,
            "history": state.history, "photos": state.gallery, "health": state.health, "link": state.link,
            "event_manager": state.event_manager, "notifications": state.notifications,
            "detection": state.detection,
        }).to_string();
        (snapshot, self.updates.subscribe())
    }

    pub fn sample(&self, timestamp_ms: u64, host: HostSample) {
        let mut state = self.data.lock().unwrap();
        while state.history.len() >= HISTORY_LIMIT
            || state
                .history
                .front()
                .is_some_and(|sample| timestamp_ms.saturating_sub(sample.timestamp_ms) >= WINDOW_MS)
        {
            state.history.pop_front();
        }
        let sample = Sample {
            timestamp_ms,
            host,
            detection: state.detection,
        };
        if self.updates.receiver_count() > 0 {
            self.send(json!({"type": "sample", "sample": sample}));
        }
        state.history.push_back(sample);
    }

    pub fn health(&self, camera: Service, inference: Service) {
        let mut state = self.data.lock().unwrap();
        let health = Health { camera, inference };
        if state.health != health {
            state.health = health;
            self.send(json!({"type": "health", "health": health}));
        }
    }

    pub fn link(&self, link: Link) {
        let mut state = self.data.lock().unwrap();
        if state.link != link {
            state.link = link;
            state.detection = None;
            self.send(json!({"type": "link", "link": link}));
        }
    }

    pub fn feed(&self, packet: FeedPacket) {
        let mut state = self.data.lock().unwrap();
        match packet {
            FeedPacket::Snapshot {
                health,
                stats,
                notifications,
                photos,
            } => {
                self.feed_status(&mut state, health, stats, notifications);
                self.replace_gallery(&mut state, photos);
            }
            FeedPacket::Stats {
                health,
                stats,
                notifications,
            } => {
                self.feed_status(&mut state, health, stats, notifications);
            }
            FeedPacket::Gallery { photos } => self.replace_gallery(&mut state, photos),
            FeedPacket::Event { event } => {
                if let Some(photo) = state.gallery.iter_mut().find(|photo| photo.id == event.id)
                    && (photo.telegram != event.telegram || photo.speaker != event.speaker)
                {
                    photo.telegram = event.telegram;
                    photo.speaker = event.speaker;
                    self.send(json!({"type": "photo_status", "id": photo.id,
                        "telegram": photo.telegram, "speaker": photo.speaker}));
                }
            }
        }
    }

    fn feed_status(
        &self,
        state: &mut Data,
        health: EventHealth,
        stats: DetectionTotals,
        notifications: Notifications,
    ) {
        state.detection = Some(stats);
        let event_manager = if health.status != "healthy" {
            Service {
                state: ServiceState::Unhealthy,
                detail: "Manager reported a fault",
            }
        } else if health.camera_connected == 0 {
            Service {
                state: ServiceState::Starting,
                detail: "Waiting for the camera feed",
            }
        } else {
            Service {
                state: ServiceState::Healthy,
                detail: "Camera feed connected",
            }
        };
        if state.link != Link::Live
            || state.event_manager != Some(event_manager)
            || state.notifications.as_ref() != Some(&notifications)
        {
            state.link = Link::Live;
            state.event_manager = Some(event_manager);
            state.notifications = Some(notifications);
            self.send(json!({"type": "feed_health", "link": state.link, "event_manager": state.event_manager,
                "notifications": state.notifications}));
        }
    }

    fn replace_gallery(&self, state: &mut Data, mut photos: Vec<Photo>) {
        photos.retain(|entry| entry.detection.class_name == "Wolf");
        photos.sort_by_key(|photo| std::cmp::Reverse(photo.captured_at_unix_ms));
        state.gallery.clear();
        for photo in photos {
            if !state.gallery.iter().any(|entry| entry.id == photo.id) {
                state.gallery.push(photo);
                if state.gallery.len() == GALLERY_LIMIT {
                    break;
                }
            }
        }
        self.send(json!({"type": "gallery", "photos": state.gallery}));
    }

    pub fn has_photo(&self, id: Uuid) -> bool {
        self.data
            .lock()
            .unwrap()
            .gallery
            .iter()
            .any(|photo| photo.id == id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_only_the_recent_five_minutes_and_caps_the_number_of_points() {
        let app = App::new("mock", "Wolf".into());
        for t in 0..360 {
            app.sample(t * 1000, HostSample::default());
        }
        let state = app.data.lock().unwrap();
        assert_eq!(state.history.len(), 300);
        assert_eq!(state.history.front().unwrap().timestamp_ms, 60_000);
        drop(state);
        app.sample(700_000, HostSample::default());
        assert_eq!(app.data.lock().unwrap().history.len(), 1);
        for t in 1..=310 {
            app.sample(700_000 + t * 10, HostSample::default());
        }
        assert_eq!(app.data.lock().unwrap().history.len(), 300);
    }

    #[test]
    fn caps_gallery_and_retains_it_when_detection_feed_disconnects() {
        let app = App::new("mock", "Wolf".into());
        let photos = (1..=7)
            .map(|id| Photo {
                id: Uuid::from_u128(id),
                camera_id: "camera-1".into(),
                captured_at_unix_ms: id as u64,
                detection: Detection {
                    class_name: "Wolf".into(),
                    confidence: 0.9,
                },
                telegram: "disabled".into(),
                speaker: "disabled".into(),
            })
            .collect();
        app.feed(FeedPacket::Gallery { photos });
        app.link(Link::Disconnected);
        app.sample(500_000, HostSample::default());
        let state = app.data.lock().unwrap();
        assert_eq!(state.gallery.len(), 5);
        assert_eq!(state.gallery[0].id, Uuid::from_u128(7));
        assert!(state.history[0].detection.is_none());
    }
}
