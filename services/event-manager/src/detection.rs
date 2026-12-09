use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
    time::Duration,
};

use serde::{Deserialize, Serialize};
use tokio::time::Instant;
use uuid::Uuid;

pub const VERSION: u8 = 1;
pub const MAX_MESSAGE: usize = 64 * 1024;
const MAX_DETECTIONS: usize = 300;
const MAX_RECENT: usize = 64;
const MAX_SEEN_SLOTS: usize = 256;
const WINDOW_SECONDS: u64 = 300;
const FUTURE_SKEW_MS: u64 = 2000;

#[derive(Debug, Deserialize)]
pub struct Wire {
    pub version: u8,
    #[serde(flatten)]
    pub outcome: Outcome,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "kind", content = "frame", rename_all = "snake_case")]
pub enum Outcome {
    Success {
        #[serde(flatten)]
        key: FrameKey,
        prediction: Prediction,
    },
    Failed {
        #[serde(flatten)]
        key: FrameKey,
        failure: FrameFailure,
    },
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FrameFailure {
    Capture,
    Inference,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct FrameKey {
    pub camera_id: String,
    pub session_id: Uuid,
    pub slot: u64,
    pub captured_at_unix_ms: u64,
}

#[derive(Debug, Deserialize)]
pub struct Prediction {
    model: String,
    backend: String,
    image_width: u16,
    image_height: u16,
    detection_count: usize,
    detections: Vec<Detection>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Detection {
    pub class_id: u8,
    pub class_name: String,
    pub confidence: f64,
    pub bounding_box: Bounds,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Bounds {
    x1: f64,
    y1: f64,
    x2: f64,
    y2: f64,
}

impl Prediction {
    fn valid(&self) -> bool {
        self.model == "YOLO26n"
            && self.backend == "rust-ncnn"
            && (self.image_width, self.image_height) == (800, 600)
            && self.detection_count == self.detections.len()
            && self.detection_count <= MAX_DETECTIONS
            && self.detections.iter().all(|detection| {
                let Bounds { x1, y1, x2, y2 } = detection.bounding_box;
                ["Wolf", "Dog", "Fox"].get(usize::from(detection.class_id))
                    == Some(&detection.class_name.as_str())
                    && (0.0..=1.0).contains(&detection.confidence)
                    && (0.0..=x2).contains(&x1)
                    && x2 <= 800.0
                    && (0.0..=y2).contains(&y1)
                    && y2 <= 600.0
            })
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Delivery {
    Disabled,
    Pending,
    Mocked,
    PhotoSent,
    TextSent,
    Played,
    Failed,
    TimedOut,
    Cooldown,
    Expired,
    QueueFull,
    Interrupted,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Photo {
    Pending,
    Available,
    Unavailable,
    QueueFull,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Event {
    pub id: Uuid,
    #[serde(flatten)]
    pub frame: FrameKey,
    pub detection: Detection,
    pub photo: Photo,
    pub telegram: Delivery,
    pub speaker: Delivery,
}

pub type Record = Arc<Mutex<Event>>;

#[derive(Clone)]
pub struct Rules {
    pub camera_id: String,
    pub target: String,
    pub threshold: f64,
    pub consecutive: u32,
    pub max_age_ms: u64,
    pub telegram: bool,
    pub speaker: bool,
}

#[derive(Default, Serialize)]
pub struct Counters {
    pub invalid: u64,
    duplicate: u64,
    out_of_order: u64,
    expired: u64,
    missing_slots: u64,
    successful: u64,
    capture_errors: u64,
    inference_errors: u64,
    confirmed: u64,
    positive: u64,
    pub photo_queue_dropped: u64,
}

#[derive(Default, Serialize)]
struct Bucket {
    second: u64,
    positive: u64,
    confirmed: u64,
}

#[derive(Serialize)]
pub struct Stats {
    pub window_seconds: u64,
    pub positive_frames: u64,
    pub confirmed_events: u64,
}

pub struct Detector {
    rules: Rules,
    start: Instant,
    latest: Option<FrameKey>,
    seen_slots: VecDeque<u64>,
    prior_sessions: VecDeque<(Uuid, Instant)>,
    last_frame: Option<Instant>,
    run: u32,
    buckets: VecDeque<Bucket>,
    recent: VecDeque<Record>,
    pub counters: Counters,
}

impl Detector {
    pub fn new(rules: Rules, recent: Vec<Record>) -> Self {
        let latest = recent.iter().rev().find_map(|record| {
            let event = record.lock().unwrap();
            (event.frame.camera_id == rules.camera_id
                && event.detection.class_name == rules.target
                && event.detection.confidence >= rules.threshold)
                .then(|| event.frame.clone())
        });
        let run = latest.as_ref().map_or(0, |_| rules.consecutive);
        let seen_slots = latest.iter().map(|frame| frame.slot).collect();
        Self {
            rules,
            start: Instant::now(),
            latest,
            seen_slots,
            prior_sessions: VecDeque::new(),
            last_frame: None,
            run,
            buckets: VecDeque::new(),
            recent: recent.into(),
            counters: Counters::default(),
        }
    }

    pub fn recent(&self) -> Vec<Event> {
        self.recent
            .iter()
            .rev()
            .map(|event| event.lock().unwrap().clone())
            .collect()
    }

    fn prune(&mut self, now: Instant) -> u64 {
        let second = now.duration_since(self.start).as_secs();
        while self
            .buckets
            .front()
            .is_some_and(|bucket| second - bucket.second >= WINDOW_SECONDS)
        {
            self.buckets.pop_front();
        }
        second
    }

    pub fn stats(&mut self, now: Instant) -> Stats {
        self.prune(now);
        Stats {
            window_seconds: WINDOW_SECONDS,
            positive_frames: self.buckets.iter().map(|b| b.positive).sum(),
            confirmed_events: self.buckets.iter().map(|b| b.confirmed).sum(),
        }
    }

    fn remember_slot(&mut self, slot: u64) {
        if self.seen_slots.len() == MAX_SEEN_SLOTS {
            self.seen_slots.pop_front();
        }
        self.seen_slots.push_back(slot);
    }

    pub fn ingest(&mut self, message: Wire, wall_ms: u64, now: Instant) -> Option<Record> {
        let key = match &message.outcome {
            Outcome::Success { key, .. } | Outcome::Failed { key, .. } => key,
        };
        if message.version != VERSION
            || key.camera_id != self.rules.camera_id
            || key.session_id.is_nil()
            || key.captured_at_unix_ms == 0
            || key.captured_at_unix_ms > wall_ms.saturating_add(FUTURE_SKEW_MS)
            || matches!(&message.outcome, Outcome::Success { prediction, .. } if !prediction.valid())
        {
            self.counters.invalid += 1;
            return None;
        }
        self.prior_sessions.retain(|(_, since)| {
            now.duration_since(*since).as_millis()
                <= u128::from(self.rules.max_age_ms + FUTURE_SKEW_MS)
        });
        if let Some(previous) = &self.latest {
            if previous.session_id == key.session_id {
                if key.slot == previous.slot || self.seen_slots.contains(&key.slot) {
                    self.counters.duplicate += 1;
                    return None;
                }
                if key.slot < previous.slot {
                    self.counters.out_of_order += 1;
                    self.run = 0;
                    self.remember_slot(key.slot);
                    return None;
                }
                let gap = key.slot - previous.slot - 1;
                if gap > 0 {
                    self.counters.missing_slots = self.counters.missing_slots.saturating_add(gap);
                    self.run = 0;
                }
            } else {
                if key.captured_at_unix_ms < previous.captured_at_unix_ms
                    || self
                        .prior_sessions
                        .iter()
                        .any(|(id, _)| *id == key.session_id)
                {
                    self.counters.out_of_order += 1;
                    return None;
                }
                if self.prior_sessions.len() == 32 {
                    self.prior_sessions.pop_front();
                }
                self.prior_sessions.push_back((previous.session_id, now));
                self.seen_slots.clear();
                self.run = 0;
            }
        }
        let delay = Duration::from_millis(self.rules.max_age_ms);
        if self
            .last_frame
            .is_some_and(|previous| now.duration_since(previous) >= delay)
            || self.latest.as_ref().is_some_and(|previous| {
                key.captured_at_unix_ms
                    .saturating_sub(previous.captured_at_unix_ms)
                    >= self.rules.max_age_ms
                    || key.captured_at_unix_ms < previous.captured_at_unix_ms
            })
        {
            self.run = 0;
        }
        self.latest = Some(key.clone());
        self.remember_slot(key.slot);
        self.last_frame = Some(now);
        if wall_ms.saturating_sub(key.captured_at_unix_ms) > self.rules.max_age_ms {
            self.counters.expired += 1;
            self.run = 0;
            return None;
        }
        let detection = match message.outcome {
            Outcome::Failed { failure, .. } => {
                match failure {
                    FrameFailure::Capture => self.counters.capture_errors += 1,
                    FrameFailure::Inference => self.counters.inference_errors += 1,
                }
                self.run = 0;
                return None;
            }
            Outcome::Success { prediction, .. } => {
                self.counters.successful += 1;
                prediction
                    .detections
                    .into_iter()
                    .filter(|item| {
                        item.class_name == self.rules.target
                            && item.confidence >= self.rules.threshold
                    })
                    .max_by(|one, other| one.confidence.total_cmp(&other.confidence))
            }
        };
        let Some(detection) = detection else {
            self.run = 0;
            return None;
        };
        self.run = self.run.saturating_add(1);
        let second = self.prune(now);
        if self.buckets.back().is_none_or(|b| b.second != second) {
            self.buckets.push_back(Bucket {
                second,
                ..Bucket::default()
            });
        }
        let bucket = self.buckets.back_mut().unwrap();
        bucket.positive += 1;
        self.counters.positive += 1;
        if self.run != self.rules.consecutive {
            return None;
        }
        bucket.confirmed += 1;
        self.counters.confirmed += 1;
        let record = Arc::new(Mutex::new(Event {
            id: Uuid::new_v4(),
            frame: self.latest.clone().unwrap(),
            detection,
            photo: Photo::Pending,
            telegram: if self.rules.telegram {
                Delivery::Pending
            } else {
                Delivery::Disabled
            },
            speaker: if self.rules.speaker {
                Delivery::Pending
            } else {
                Delivery::Disabled
            },
        }));
        if self.recent.len() == MAX_RECENT {
            self.recent.pop_front();
        }
        self.recent.push_back(record.clone());
        Some(record)
    }
}
