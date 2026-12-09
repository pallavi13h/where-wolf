use std::{env, fs::File, io::Read, path::PathBuf, time::Duration};

use reqwest::Url;
use serde::Serialize;

use crate::{AppResult, detection::Rules};

#[derive(Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    Disabled,
    Mock,
    Enabled,
}

pub struct Telegram {
    pub mode: Mode,
    pub endpoint: Option<Url>,
    pub chat: String,
    pub cooldown: Duration,
    pub timeout: Duration,
    pub attempts: u32,
}

pub struct Speaker {
    pub mode: Mode,
    pub device: String,
    pub wav: PathBuf,
    pub cooldown: Duration,
    pub timeout: Duration,
}

pub struct Config {
    pub rules: Rules,
    pub photo_origin: Url,
    pub gallery: PathBuf,
    pub telegram: Telegram,
    pub speaker: Speaker,
    pub alert_age: Duration,
}

pub fn value(name: &str, default: &str) -> AppResult<String> {
    match env::var(name) {
        Ok(value) => Ok(value),
        Err(env::VarError::NotPresent) => Ok(default.into()),
        Err(_) => Err(format!("{name} must be UTF-8").into()),
    }
}

fn number(name: &str, default: u64, min: u64, max: u64) -> AppResult<u64> {
    value(name, &default.to_string())?
        .parse::<u64>()
        .ok()
        .filter(|number| (min..=max).contains(number))
        .ok_or_else(|| format!("{name} must be an integer between {min} and {max}").into())
}

fn seconds(name: &str, default: u64, min: u64, max: u64) -> AppResult<Duration> {
    Ok(Duration::from_secs(number(name, default, min, max)?))
}

fn mode(name: &str) -> AppResult<Mode> {
    match value(name, "disabled")?.as_str() {
        "disabled" => Ok(Mode::Disabled),
        "mock" => Ok(Mode::Mock),
        "enabled" => Ok(Mode::Enabled),
        _ => Err(format!("{name} must be disabled, mock or enabled").into()),
    }
}

fn secret(name: &str) -> AppResult<String> {
    let path_name = format!("{name}_FILE");
    let path = value(&path_name, "")?;
    let raw = if path.is_empty() {
        value(name, "")?
    } else {
        let mut string = String::new();
        File::open(path)
            .and_then(|file| file.take(1025).read_to_string(&mut string))
            .map_err(|_| format!("could not read {path_name}"))?;
        string
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 256 {
        return Err(format!("{name} is missing or invalid").into());
    }
    Ok(trimmed.into())
}

fn internal_http(raw: &str, name: &str) -> AppResult<Url> {
    Url::parse(raw)
        .ok()
        .filter(|url| {
            url.scheme() == "http"
                && url.host().is_some()
                && url.username().is_empty()
                && url.password().is_none()
                && url.query().is_none()
                && url.fragment().is_none()
        })
        .ok_or_else(|| format!("{name} must be an HTTP URL without credentials").into())
}

impl Config {
    pub fn from_env() -> AppResult<Self> {
        let telegram_mode = mode("TELEGRAM_MODE")?;
        let speaker_mode = mode("SPEAKER_MODE")?;
        let (endpoint, chat) = match telegram_mode {
            Mode::Enabled => {
                let token = secret("TELEGRAM_BOT_TOKEN")?;
                if !token
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || b":_-".contains(&byte))
                {
                    return Err("invalid TELEGRAM_BOT_TOKEN".into());
                }
                (
                    Some(
                        Url::parse(&format!("https://api.telegram.org/bot{token}/"))
                            .map_err(|_| "invalid Telegram endpoint")?,
                    ),
                    secret("TELEGRAM_CHAT_ID")?,
                )
            }
            Mode::Mock => {
                let url = value("TELEGRAM_MOCK_URL", "")?;
                let endpoint = if url.is_empty() {
                    None
                } else {
                    Some(internal_http(
                        &format!("{}/", url.trim_end_matches('/')),
                        "TELEGRAM_MOCK_URL",
                    )?)
                };
                (endpoint, "mock-chat".into())
            }
            Mode::Disabled => (None, String::new()),
        };
        let camera_id = value("CAMERA_ID", "camera-1")?;
        if camera_id.is_empty() || camera_id.len() > 64 || camera_id.chars().any(char::is_control) {
            return Err("invalid CAMERA_ID".into());
        }
        let target = value("ALERT_CLASS", "Wolf")?;
        if !["Wolf", "Dog", "Fox"].contains(&target.as_str()) {
            return Err("invalid ALERT_CLASS".into());
        }
        let threshold = value("ALERT_MIN_CONFIDENCE", "0.60")?
            .parse::<f64>()
            .ok()
            .filter(|threshold| (0.0..=1.0).contains(threshold))
            .ok_or("invalid ALERT_MIN_CONFIDENCE")?;
        Ok(Self {
            rules: Rules {
                camera_id,
                target,
                threshold,
                consecutive: number("ALERT_CONSECUTIVE_FRAMES", 3, 1, 120)? as u32,
                max_age_ms: number("FRAME_MAX_AGE_SECONDS", 10, 1, 120)? * 1000,
                telegram: telegram_mode != Mode::Disabled,
                speaker: speaker_mode != Mode::Disabled,
            },
            photo_origin: internal_http(
                &value("CAMERA_PHOTO_ORIGIN", "http://camera:8002")?,
                "CAMERA_PHOTO_ORIGIN",
            )?,
            gallery: value("EVENT_GALLERY_DIR", "/data/gallery")?.into(),
            alert_age: seconds("ALERT_MAX_AGE_SECONDS", 60, 1, 300)?,
            telegram: Telegram {
                mode: telegram_mode,
                endpoint,
                chat,
                cooldown: seconds("TELEGRAM_COOLDOWN_SECONDS", 60, 0, 3600)?,
                timeout: seconds("TELEGRAM_TIMEOUT_SECONDS", 5, 1, 60)?,
                attempts: number("TELEGRAM_MAX_ATTEMPTS", 3, 1, 10)? as u32,
            },
            speaker: Speaker {
                mode: speaker_mode,
                device: value("SPEAKER_ALSA_DEVICE", "default")?,
                wav: value("SPEAKER_WAV_FILE", "/audio/alert.wav")?.into(),
                cooldown: seconds("SPEAKER_COOLDOWN_SECONDS", 60, 0, 3600)?,
                timeout: seconds("SPEAKER_TIMEOUT_SECONDS", 10, 1, 120)?,
            },
        })
    }
}
