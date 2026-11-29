use std::{
    collections::HashMap,
    fs::File,
    io::{self, BufReader, Read},
    path::{Path, PathBuf},
    sync::Arc,
};

use bytes::Bytes;
use tokio::sync::mpsc;
use tokio_util::io::StreamReader;
use zip::{CompressionMethod, ZipArchive, ZipReadOptions, read::ZipArchiveMetadata};

use super::types::{MinimumFileObject, VersionFile};

pub(super) struct ZipIndex {
    metadata: Arc<ZipArchiveMetadata>,
    entries: HashMap<String, (usize, u64)>,
}

impl ZipIndex {
    pub(super) fn open(path: &Path) -> anyhow::Result<Self> {
        let metadata = ZipArchive::new(BufReader::new(File::open(path)?))?.metadata();
        anyhow::ensure!(
            !metadata.has_duplicate_names(),
            "ZIP contains duplicate entries"
        );
        let mut entries = HashMap::new();
        for index in 0..metadata.len() {
            let entry = metadata.entry(index)?;
            // Keep libarchive as the compatibility reader for uncommon codecs.
            if entry.is_file()
                // is_file() excludes directories and symlinks, but not other
                // non-regular Unix types. Leave those to the strict reader.
                && entry.unix_mode().is_none_or(|mode| matches!(mode & 0o170000, 0 | 0o100000))
                && !entry.encrypted()
                && matches!(
                    entry.compression(),
                    CompressionMethod::Stored | CompressionMethod::Deflated
                )
            {
                entries.insert(entry.name()?.into_owned(), (index, entry.size()));
            }
        }
        Ok(Self { metadata, entries })
    }

    pub(super) fn reader(
        &self,
        path: PathBuf,
        file: &VersionFile,
        end: u64,
    ) -> Option<Box<dyn MinimumFileObject>> {
        let &(index, size) = self.entries.get(&file.relative_filename)?;
        if end > size {
            return None;
        }
        let metadata = self.metadata.clone();
        let (sender, mut receiver) = mpsc::channel::<io::Result<Bytes>>(2);
        // The bounded channel applies backpressure to the blocking ZIP reader.
        // Dropping a download reader stops the producer on its next write.
        let mut producer = Some(move || {
            let result = (|| -> io::Result<()> {
                if sender.is_closed() {
                    return Ok(());
                }
                let mut input = BufReader::new(File::open(path)?);
                let mut entry = metadata
                    .entry(index)?
                    .with_reader(&mut input, ZipReadOptions::new())?
                    .take(end);
                let mut buffer = vec![0; 64 * 1024];
                loop {
                    let count = entry.read(&mut buffer)?;
                    if count == 0
                        || sender
                            .blocking_send(Ok(Bytes::copy_from_slice(&buffer[..count])))
                            .is_err()
                    {
                        return Ok(());
                    }
                }
            })();
            if let Err(error) = result {
                let _ = sender.blocking_send(Err(error));
            }
        });
        Some(Box::new(StreamReader::new(futures::stream::poll_fn(
            move |cx| {
                // Torrential creates readers for the whole chunk up front. Don't
                // start workers for entries that aren't being consumed yet.
                if let Some(producer) = producer.take() {
                    tokio::task::spawn_blocking(producer);
                }
                receiver.poll_recv(cx)
            },
        ))))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Cursor, Write};
    use tokio::io::AsyncReadExt;

    #[tokio::test]
    async fn stored_and_deflated_entries_have_indexed_readers() {
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let entries = [
            ("CUSA03173/eboot.bin", CompressionMethod::Stored),
            ("CUSA03173/data/file.bin", CompressionMethod::Deflated),
        ];
        let payload = b"fixture bytes";
        for (name, method) in entries {
            zip.start_file(
                name,
                zip::write::SimpleFileOptions::default().compression_method(method),
            )
            .unwrap();
            zip.write_all(payload).unwrap();
        }
        let path = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        std::fs::write(&path, zip.finish().unwrap().into_inner()).unwrap();
        let index = ZipIndex::open(&path).unwrap();
        for (name, _) in entries {
            let file = VersionFile {
                relative_filename: name.into(),
                size: 0,
                permission: 0,
            };
            let mut reader = index
                .reader(path.clone(), &file, payload.len() as u64)
                .expect("common ZIP entries must not fall back to header scanning");
            let mut bytes = Vec::new();
            reader.read_to_end(&mut bytes).await.unwrap();
            assert_eq!(bytes, payload);
        }
        std::fs::remove_file(&path).unwrap();
    }
}
