use std::{io, path::Path, process::Stdio, time::Duration};

use axum::body::Bytes;
use tokio::{
    io::{AsyncBufRead, AsyncBufReadExt, AsyncReadExt, BufReader},
    process::Command,
    sync::watch,
    time::{Instant, sleep, timeout},
};

use crate::{HEIGHT, WIDTH, unix_ms};

pub const MAX_JPEG: usize = 1024 * 1024;
const BUILTIN: &[u8] = include_bytes!("../fixtures/mock.jpg");
const CAPTURE_WAIT: Duration = Duration::from_secs(3);
const MAX_CAPTURE_AGE: Duration = Duration::from_secs(1);
const CAMERA_WARMUP: Duration = Duration::from_secs(2);
const PIPE_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Clone, Debug)]
pub struct Capture {
    pub jpeg: Bytes,
    pub received: Instant,
    pub captured_at_unix_ms: u64,
}

impl Capture {
    fn new(jpeg: Bytes) -> Self {
        Self {
            jpeg,
            received: Instant::now(),
            captured_at_unix_ms: unix_ms(),
        }
    }
}

pub enum Camera {
    Mock(Bytes),
    Pi(watch::Receiver<Option<Capture>>),
}

impl Camera {
    pub async fn mock(path: Option<&Path>) -> io::Result<Self> {
        let Some(path) = path else {
            return Ok(Self::Mock(Bytes::from_static(BUILTIN)));
        };
        let file = tokio::fs::File::open(path).await?;
        let mut reader = BufReader::new(file);
        let jpeg = read_jpeg(&mut reader).await?;
        if !reader.fill_buf().await?.is_empty() {
            return Err(invalid("mock fixture must contain one JPEG"));
        }
        Ok(Self::Mock(jpeg))
    }

    pub async fn next(&mut self) -> io::Result<Capture> {
        match self {
            Self::Mock(jpeg) => Ok(Capture::new(jpeg.clone())),
            Self::Pi(receiver) => timeout(CAPTURE_WAIT, async {
                loop {
                    receiver.changed().await.map_err(io::Error::other)?;
                    if let Some(frame) = receiver
                        .borrow_and_update()
                        .as_ref()
                        .filter(|frame| frame.received.elapsed() < MAX_CAPTURE_AGE)
                        .cloned()
                    {
                        return Ok(frame);
                    }
                }
            })
            .await
            .map_err(io::Error::other)?,
        }
    }
}

pub async fn supervise(sender: watch::Sender<Option<Capture>>, program: String) {
    let mut previous_error = None;
    loop {
        let error = run_camera(&sender, &program).await;
        if sender.is_closed() {
            return;
        }
        sender.send_replace(None);
        let message = error.err().map(|error| error.to_string());
        if message != previous_error {
            eprintln!(
                "Camera helper stopped: {}",
                message.as_deref().unwrap_or("end of stream")
            );
            previous_error = message;
        }
        tokio::select! {
            _ = sender.closed() => return,
            _ = sleep(Duration::from_secs(1)) => {}
        }
    }
}

async fn run_camera(sender: &watch::Sender<Option<Capture>>, program: &str) -> io::Result<()> {
    let width = WIDTH.to_string();
    let height = HEIGHT.to_string();
    let mut child = Command::new(program)
        .args([
            "--nopreview",
            "--timeout",
            "0",
            "--width",
            &width,
            "--height",
            &height,
            "--framerate",
            "2",
            "--codec",
            "mjpeg",
            "--quality",
            "85",
            "--flush",
            "--output",
            "-",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .kill_on_drop(true)
        .spawn()?;
    let mut pipe = BufReader::new(child.stdout.take().expect("piped camera stdout"));
    let started = Instant::now();
    let result = loop {
        let frame = tokio::select! {
            _ = sender.closed() => break Ok(()),
            frame = timeout(PIPE_TIMEOUT, read_jpeg(&mut pipe)) => frame,
        };
        match frame {
            Ok(Ok(jpeg)) if started.elapsed() >= CAMERA_WARMUP => {
                sender.send_replace(Some(Capture::new(jpeg)));
            }
            Ok(Ok(_)) => {}
            Ok(Err(error)) => break Err(error),
            Err(_) => {
                break Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "camera JPEG pipe stalled",
                ));
            }
        }
    };
    drop(pipe);
    child.kill().await?;
    result
}

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

// rpicam-vid writes concatenated JPEGs. Length-delimited segments can contain
// marker bytes (including a thumbnail), so only scan entropy data for markers.
async fn read_jpeg(reader: &mut (impl AsyncBufRead + Unpin)) -> io::Result<Bytes> {
    if reader.read_u16().await? != 0xffd8 {
        return Err(invalid("JPEG start marker missing"));
    }
    let mut jpeg = vec![0xff, 0xd8];
    let mut scan = false;
    let mut dimensions = None;
    let mut has_scan = false;
    loop {
        let marker = if scan {
            loop {
                let chunk = reader.fill_buf().await?;
                if chunk.is_empty() {
                    return Err(io::ErrorKind::UnexpectedEof.into());
                }
                let marker = chunk.iter().position(|byte| *byte == 0xff);
                let count = marker.map_or(chunk.len(), |index| index + 1);
                extend(&mut jpeg, &chunk[..count])?;
                reader.consume(count);
                if marker.is_some() {
                    break marker_code(reader, &mut jpeg).await?;
                }
            }
        } else {
            if reader.read_u8().await? != 0xff {
                return Err(invalid("expected JPEG segment"));
            }
            extend(&mut jpeg, &[0xff])?;
            marker_code(reader, &mut jpeg).await?
        };
        match marker {
            0 if scan => continue,           // Byte stuffing in entropy data.
            0xd0..=0xd7 if scan => continue, // Restart markers.
            0xd9 if has_scan && dimensions == Some((WIDTH, HEIGHT)) => {
                return Ok(Bytes::from(jpeg.into_boxed_slice()));
            }
            0 | 1 | 0xd0..=0xd9 => return Err(invalid("unexpected JPEG marker")),
            _ => {}
        }
        let length = reader.read_u16().await?;
        if length < 2 || usize::from(length) > MAX_JPEG - jpeg.len() {
            return Err(invalid("invalid JPEG segment size"));
        }
        extend(&mut jpeg, &length.to_be_bytes())?;
        let start = jpeg.len();
        jpeg.resize(start + usize::from(length - 2), 0);
        let segment = &mut jpeg[start..];
        reader.read_exact(segment).await?;
        if matches!(marker, 0xc0..=0xc3 | 0xc5..=0xc7 | 0xc9..=0xcb | 0xcd..=0xcf) {
            if segment.len() < 6 {
                return Err(invalid("invalid JPEG frame header"));
            }
            let width = u16::from_be_bytes([segment[3], segment[4]]);
            let height = u16::from_be_bytes([segment[1], segment[2]]);
            if (width, height) != (WIDTH, HEIGHT) {
                return Err(invalid("camera JPEG must be 800 x 600"));
            }
            dimensions = Some((width, height));
        }
        scan = marker == 0xda;
        has_scan |= scan;
    }
}

async fn marker_code(
    reader: &mut (impl AsyncBufRead + Unpin),
    jpeg: &mut Vec<u8>,
) -> io::Result<u8> {
    loop {
        let byte = reader.read_u8().await?;
        extend(jpeg, &[byte])?;
        if byte != 0xff {
            return Ok(byte);
        }
    }
}

fn extend(jpeg: &mut Vec<u8>, bytes: &[u8]) -> io::Result<()> {
    if bytes.len() > MAX_JPEG - jpeg.len() {
        return Err(invalid("camera JPEG exceeded the size limit"));
    }
    jpeg.extend_from_slice(bytes);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "linux")]
    #[tokio::test]
    async fn restarts_exited_helper_and_reaps_running_helper_on_shutdown() {
        use std::{fs, os::unix::fs::PermissionsExt};

        let directory = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        fs::create_dir(&directory).unwrap();
        let script = directory.join("camera-helper");
        fs::write(directory.join("fixture.jpg"), BUILTIN).unwrap();
        fs::write(
            &script,
            r#"#!/bin/sh
cd "$(dirname "$0")" || exit 1
if [ ! -e started ]; then
    touch started
    exit 1
fi
echo $$ > pid
sleep 2.2
cat fixture.jpg
exec sleep 30
"#,
        )
        .unwrap();
        fs::set_permissions(&script, fs::Permissions::from_mode(0o700)).unwrap();
        let (sender, mut receiver) = watch::channel(None);
        let helper = tokio::spawn(supervise(sender, script.to_string_lossy().into_owned()));
        let jpeg = timeout(Duration::from_secs(8), receiver.wait_for(Option::is_some))
            .await
            .unwrap()
            .unwrap()
            .as_ref()
            .unwrap()
            .jpeg
            .clone();
        assert_eq!(jpeg, BUILTIN);
        let pid = fs::read_to_string(directory.join("pid")).unwrap();
        let proc_entry = format!("/proc/{}", pid.trim());
        assert!(Path::new(&proc_entry).exists());
        drop(receiver);
        timeout(Duration::from_secs(2), helper)
            .await
            .unwrap()
            .unwrap();
        assert!(!Path::new(&proc_entry).exists());
        fs::remove_dir_all(directory).unwrap();
    }

    #[tokio::test]
    async fn uses_only_the_latest_unconsumed_camera_frame() {
        let (sender, receiver) = watch::channel(None);
        let mut camera = Camera::Pi(receiver);
        sender.send_replace(Some(Capture::new(Bytes::from_static(b"old"))));
        sender.send_replace(Some(Capture::new(Bytes::from_static(b"latest"))));
        assert_eq!(camera.next().await.unwrap().jpeg, "latest");
        assert!(
            timeout(Duration::from_millis(20), camera.next())
                .await
                .is_err()
        );
        sender.send_replace(Some(Capture::new(Bytes::from_static(b"new"))));
        assert_eq!(camera.next().await.unwrap().jpeg, "new");
    }

    #[tokio::test]
    async fn parses_concatenated_jpegs_and_ignores_embedded_markers() {
        let mut jpeg = vec![0xff, 0xd8, 0xff, 0xe1, 0, 6, 0xff, 0xd8, 0xff, 0xd9];
        jpeg.extend_from_slice(&BUILTIN[2..]);
        let stream = [jpeg.as_slice(), BUILTIN].concat();
        let mut reader = BufReader::with_capacity(3, stream.as_slice());
        assert_eq!(read_jpeg(&mut reader).await.unwrap(), jpeg);
        assert_eq!(read_jpeg(&mut reader).await.unwrap(), BUILTIN);
        assert!(read_jpeg(&mut reader).await.is_err());
    }

    #[tokio::test]
    async fn rejects_truncated_wrong_dimension_and_oversized_jpegs() {
        let mut wrong_size = BUILTIN.to_vec();
        let sof = wrong_size
            .windows(2)
            .position(|bytes| bytes == [0xff, 0xc0])
            .unwrap();
        wrong_size[sof + 8] ^= 1;
        let oversized = [
            &BUILTIN[..BUILTIN.len() - 2],
            &vec![0; MAX_JPEG],
            &[0xff, 0xd9],
        ]
        .concat();
        for bytes in [&BUILTIN[..BUILTIN.len() - 2], &wrong_size, &oversized] {
            assert!(read_jpeg(&mut BufReader::new(bytes)).await.is_err());
        }
    }
}
