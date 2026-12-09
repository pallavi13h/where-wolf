use std::{
    io,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

use axum::body::Bytes;
use tokio::{
    fs,
    io::{AsyncReadExt, AsyncWriteExt},
    sync::Mutex as AsyncMutex,
};
use uuid::Uuid;

use crate::detection::{Delivery, Event, Photo, Record};

pub const MAX_JPEG: usize = 1024 * 1024;
const MAX_GALLERY: usize = 5;
const MAX_MANIFEST: usize = 64 * 1024;

pub struct Gallery {
    directory: PathBuf,
    entries: AsyncMutex<Vec<Record>>,
}

fn photo_path(directory: &Path, id: Uuid) -> PathBuf {
    directory.join(format!("{id}.jpg"))
}

pub fn is_jpeg(bytes: &[u8]) -> bool {
    bytes.len() <= MAX_JPEG && bytes.starts_with(&[0xff, 0xd8]) && bytes.ends_with(&[0xff, 0xd9])
}

async fn bounded_read(path: PathBuf, max: usize) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    fs::File::open(path)
        .await?
        .take(max as u64 + 1)
        .read_to_end(&mut bytes)
        .await?;
    if bytes.len() > max {
        return Err(io::Error::other("gallery file exceeded size limit"));
    }
    Ok(bytes)
}

impl Gallery {
    pub async fn open(directory: PathBuf) -> io::Result<(Self, Vec<Record>)> {
        fs::create_dir_all(&directory).await?;
        let mut records: Vec<Record> = Vec::new();
        match bounded_read(directory.join("catalog.json"), MAX_MANIFEST).await {
            Ok(data) => {
                let events: Vec<Event> = serde_json::from_slice(&data)?;
                for mut event in events.into_iter().rev().take(MAX_GALLERY).rev() {
                    let path = photo_path(&directory, event.id);
                    if !fs::metadata(path)
                        .await
                        .is_ok_and(|info| info.is_file() && info.len() <= MAX_JPEG as u64)
                    {
                        continue;
                    }
                    event.photo = Photo::Available;
                    if event.telegram == Delivery::Pending {
                        event.telegram = Delivery::Interrupted;
                    }
                    if event.speaker == Delivery::Pending {
                        event.speaker = Delivery::Interrupted;
                    }
                    records.push(Arc::new(Mutex::new(event)));
                }
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
        let gallery = Self {
            directory,
            entries: AsyncMutex::new(records.clone()),
        };
        gallery.write_catalog(&records).await?;
        gallery.clean_orphans(&records).await?;
        Ok((gallery, records))
    }

    async fn clean_orphans(&self, retained: &[Record]) -> io::Result<()> {
        let mut files = fs::read_dir(&self.directory).await?;
        while let Some(file) = files.next_entry().await? {
            let path = file.path();
            if path
                .file_stem()
                .and_then(|part| part.to_str())
                .and_then(|part| Uuid::parse_str(part).ok())
                .is_some_and(|id| {
                    path.extension().is_some_and(|ext| ext == "jpg")
                        && !retained.iter().any(|entry| entry.lock().unwrap().id == id)
                })
                || file.file_name() == "photo.tmp"
            {
                fs::remove_file(path).await?;
            }
        }
        Ok(())
    }

    async fn write_catalog(&self, entries: &[Record]) -> io::Result<()> {
        let events: Vec<_> = entries
            .iter()
            .map(|record| record.lock().unwrap().clone())
            .collect();
        let bytes = serde_json::to_vec(&events)?;
        let temporary = self.directory.join("catalog.tmp");
        let mut file = fs::File::create(&temporary).await?;
        file.write_all(&bytes).await?;
        file.sync_all().await?;
        drop(file);
        fs::rename(temporary, self.directory.join("catalog.json")).await?;
        #[cfg(unix)]
        if let Ok(directory) = fs::File::open(&self.directory).await
            && let Err(error) = directory.sync_all().await
        {
            eprintln!("gallery directory sync failed: {}", error.kind());
        }
        Ok(())
    }

    pub async fn store(&self, record: &Record, jpeg: &Bytes) -> io::Result<()> {
        let mut entries = self.entries.lock().await;
        // A previous failed cleanup may have left an extra file. Clear it before staging a new one.
        self.clean_orphans(&entries).await?;
        let id = record.lock().unwrap().id;
        let temporary = self.directory.join("photo.tmp");
        let path = photo_path(&self.directory, id);
        let mut file = fs::File::create(&temporary).await?;
        file.write_all(jpeg).await?;
        file.sync_all().await?;
        drop(file);
        fs::rename(temporary, &path).await?;
        let mut next = entries.clone();
        let evicted = (next.len() == MAX_GALLERY).then(|| next.remove(0));
        record.lock().unwrap().photo = Photo::Available;
        next.push(record.clone());
        if let Err(error) = self.write_catalog(&next).await {
            record.lock().unwrap().photo = Photo::Unavailable;
            let _ = fs::remove_file(path).await;
            return Err(error);
        }
        *entries = next;
        if let Some(old) = evicted {
            let id = old.lock().unwrap().id;
            if let Err(error) = fs::remove_file(photo_path(&self.directory, id)).await {
                eprintln!("gallery eviction cleanup failed: {}", error.kind());
            }
        }
        Ok(())
    }

    pub async fn update(&self, id: Uuid) -> io::Result<()> {
        let entries = self.entries.lock().await;
        if entries.iter().any(|entry| entry.lock().unwrap().id == id) {
            self.write_catalog(&entries).await?;
        }
        Ok(())
    }

    pub async fn entries(&self) -> Vec<Event> {
        self.entries
            .lock()
            .await
            .iter()
            .rev()
            .map(|entry| entry.lock().unwrap().clone())
            .collect()
    }

    pub async fn photo(&self, id: Uuid) -> Option<Bytes> {
        let entries = self.entries.lock().await;
        if !entries.iter().any(|entry| entry.lock().unwrap().id == id) {
            return None;
        }
        let contents = bounded_read(photo_path(&self.directory, id), MAX_JPEG)
            .await
            .ok()?;
        is_jpeg(&contents).then(|| contents.into())
    }
}
