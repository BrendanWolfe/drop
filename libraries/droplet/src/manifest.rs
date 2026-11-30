use std::{collections::HashMap, ops::Not, path::Path};

use anyhow::anyhow;
use async_trait::async_trait;
pub use droplet_types::{ChunkData, FileEntry, Manifest, ARCHIVE_MANIFEST_VERSION};
use futures::StreamExt;
use hex::ToHex as _;
use humansize::{format_size, BINARY};
use sha2::{Digest as _, Sha256};
use tokio::io::AsyncWriteExt;
use tokio::io::{AsyncReadExt as _, AsyncWrite};
use tokio::sync::Semaphore;

pub const CHUNK_SIZE: u64 = 1024 * 1024 * 64;
pub const MAX_FILE_COUNT: usize = 512;

use crate::versions::{
    create_backend_constructor, is_zip_file,
    types::{VersionBackend, VersionFile},
};

mod zip_scan;

#[async_trait]
pub trait ManifestWriterFactory: Send + Sync {
    type Writer: AsyncWrite + Unpin;
    async fn create(&self, id: String) -> anyhow::Result<Self::Writer>;
    async fn close(&self, writer: Self::Writer) -> anyhow::Result<()>;
}

pub async fn generate_manifest_rusty<P, LogFn, ProgFn, Writer>(
    dir: P,
    progress_sfn: ProgFn,
    log_sfn: LogFn,
    factory: Option<&dyn ManifestWriterFactory<Writer = Writer>>,
    semaphore: Option<&Semaphore>,
) -> anyhow::Result<Manifest>
where
    P: AsRef<Path>,
    LogFn: Fn(String) + Clone,
    ProgFn: Fn(f32),
    Writer: AsyncWrite + Unpin,
{
    generate_selected_manifest(dir, &[], progress_sfn, log_sfn, factory, semaphore).await
}

pub async fn generate_selected_manifest<P, LogFn, ProgFn, Writer>(
    dir: P,
    selected_files: &[String],
    progress_sfn: ProgFn,
    log_sfn: LogFn,
    factory: Option<&dyn ManifestWriterFactory<Writer = Writer>>,
    semaphore: Option<&Semaphore>,
) -> anyhow::Result<Manifest>
where
    P: AsRef<Path>,
    LogFn: Fn(String) + Clone,
    ProgFn: Fn(f32),
    Writer: AsyncWrite + Unpin,
{
    let dir = dir.as_ref();
    if is_zip_file(dir) {
        return zip_scan::generate(
            dir,
            selected_files,
            progress_sfn,
            log_sfn,
            factory,
            semaphore,
        )
        .await;
    }
    let backend = create_backend_constructor(dir).ok_or(anyhow!(
        "Could not create backend for path. Is this structure supported?"
    ))?()?;
    generate_backend_manifest(
        backend.as_ref(),
        selected_files,
        progress_sfn,
        log_sfn,
        factory,
        semaphore,
    )
    .await
}

async fn generate_backend_manifest<LogFn, ProgFn, Writer>(
    backend: &(dyn VersionBackend + Send + Sync),
    selected_files: &[String],
    progress_sfn: ProgFn,
    log_sfn: LogFn,
    factory: Option<&dyn ManifestWriterFactory<Writer = Writer>>,
    semaphore: Option<&Semaphore>,
) -> anyhow::Result<Manifest>
where
    LogFn: Fn(String) + Clone,
    ProgFn: Fn(f32),
    Writer: AsyncWrite + Unpin,
{
    let mut files = if selected_files.is_empty() {
        backend.list_files().await?
    } else if backend.require_whole_files() {
        let selected: std::collections::HashSet<_> = selected_files.iter().collect();
        let files: Vec<_> = backend
            .list_files()
            .await?
            .into_iter()
            .filter(|file| selected.contains(&file.relative_filename))
            .collect();
        anyhow::ensure!(
            files.len() == selected.len(),
            "One or more archive entries are missing or duplicated"
        );
        files
    } else {
        let mut files = Vec::with_capacity(selected_files.len());
        for name in selected_files {
            files.push(backend.peek_file(name.clone()).await?);
        }
        files
    };
    files.sort_by_key(|b| std::cmp::Reverse(b.size));

    log_sfn("organising files into chunks...".to_string());

    let chunks = organise_files(files, backend.require_whole_files());

    log_sfn(format!(
        "organized into {} chunks, generating checksums...",
        chunks.len()
    ));
    let manifest = read_chunks_and_generate_manifest(
        backend,
        chunks,
        progress_sfn,
        &log_sfn,
        factory,
        semaphore,
    )
    .await?;

    finish_manifest(manifest)
}

fn finish_manifest(manifest: HashMap<String, ChunkData>) -> anyhow::Result<Manifest> {
    let mut key = [0u8; 16];
    getrandom::fill(&mut key).map_err(|err| anyhow!("failed to generate key: {:?}", err))?;

    let total_manifest_length = manifest
        .values()
        .map(|value| value.files.iter().map(|f| f.length as u64).sum::<u64>())
        .sum::<u64>();

    Ok(Manifest {
        version: "2".to_string(),
        chunks: manifest,
        size: total_manifest_length,
        key,
        archive: None,
    })
}

/// Hash compressed bytes in order. Header inspection is one pass, not one pass
/// per file. Nothing is extracted or cached on the server.
pub async fn generate_archive_manifest<P, LogFn, ProgFn>(
    path: P,
    progress: ProgFn,
    log: LogFn,
) -> anyhow::Result<Manifest>
where
    P: AsRef<Path>,
    LogFn: Fn(String) + Clone,
    ProgFn: Fn(f32),
{
    use crate::versions::raw_archive_backend::RawArchiveBackend;
    use droplet_types::{ArchiveMetadata, ARCHIVE_MANIFEST_VERSION};

    let path = path.as_ref();
    let backend = RawArchiveBackend::new(path.to_path_buf())?;
    log("Inspecting archive headers...".to_string());
    let archive_path = path.to_path_buf();
    let install_size =
        tokio::task::spawn_blocking(move || inspect_archive(&archive_path)).await??;
    log("Hashing compressed archive bytes (no server extraction)...".to_string());
    let semaphore = Semaphore::new(1);
    let mut manifest = generate_backend_manifest(
        &backend,
        &[],
        progress,
        log,
        None::<&dyn ManifestWriterFactory<Writer = tokio::io::SimplexStream>>,
        Some(&semaphore),
    )
    .await?;
    manifest.version = ARCHIVE_MANIFEST_VERSION.to_string();
    manifest.archive = Some(ArchiveMetadata { install_size });
    Ok(manifest)
}

fn inspect_archive(path: &Path) -> anyhow::Result<u64> {
    use libarchive_drop::{
        archive::{Entry, FileType, ReadCompression, ReadFormat},
        reader::{Builder, Reader},
    };
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("")
        .to_lowercase();
    anyhow::ensure!(
        [".rar", ".zip", ".7z", ".tar", ".tar.gz", ".tgz", ".tar.bz2", ".tar.xz"]
            .iter()
            .any(|ext| name.ends_with(ext)),
        "Archive download mode supports single-file RAR, ZIP, 7z and tar archives"
    );
    // Multipart RARs cannot be installed from a single downloaded payload.
    if name.ends_with(".rar") {
        anyhow::ensure!(
            !path.with_extension("r00").exists() && !path.with_extension("R00").exists(),
            "Multipart RAR archives are not supported; use a single-file archive"
        );
        if let Some((_, part)) = name.rsplit_once(".part") {
            anyhow::ensure!(
                !part
                    .trim_end_matches(".rar")
                    .chars()
                    .all(|c| c.is_ascii_digit()),
                "Multipart RAR archives are not supported; use a single-file archive"
            );
        }
    }
    let mut builder = Builder::new();
    builder.support_format(ReadFormat::All)?;
    builder.support_compression(ReadCompression::All)?;
    let mut archive = builder.open_file(path)?;
    let mut install_size = 0u64;
    let mut count = 0usize;
    let mut entries = 0usize;
    let mut files = std::collections::HashSet::new();
    while let Some(entry) = archive.next_header_checked()? {
        entries += 1;
        anyhow::ensure!(entries <= 1_000_000, "Archive contains too many entries");
        anyhow::ensure!(
            !entry.is_encrypted(),
            "Password-protected archives are not supported"
        );
        let name = entry.pathname_checked()?;
        if matches!(name, "." | "./") && matches!(entry.filetype(), FileType::Directory) {
            continue;
        }
        let relative = droplet_types::archive_relative_path(name)?;
        anyhow::ensure!(!entry.has_hardlink(), "Archive links are not supported");
        match entry.filetype() {
            FileType::Directory => continue,
            FileType::RegularFile => (),
            _ => anyhow::bail!("Archive links and special files are not supported"),
        }
        anyhow::ensure!(
            files.insert(relative),
            "Archive contains duplicate file paths"
        );
        install_size = install_size
            .checked_add(u64::try_from(entry.size())?)
            .ok_or_else(|| anyhow!("Archive is too large"))?;
        count += 1;
        anyhow::ensure!(count <= 1_000_000, "Archive contains too many files");
    }
    anyhow::ensure!(count > 0, "Archive contains no files");
    Ok(install_size)
}

fn organise_files(
    files: Vec<VersionFile>,
    require_whole_files: bool,
) -> Vec<Vec<(VersionFile, u64, u64)>> {
    let mut chunks = Vec::new();
    let mut current_chunk = Vec::new();

    for version_file in files {
        if current_chunk.len() >= MAX_FILE_COUNT {
            // Pop current chunk
            chunks.push(std::mem::take(&mut current_chunk));
            println!("Chunks: {}", chunks.len());
        }
        let current_chunk_size = current_chunk
            .iter()
            .map(|(_, _, length)| *length)
            .sum::<u64>();
        let version_file_size = version_file.size;

        if require_whole_files {
            // If the current chunk is larger than chunk size, there's no point adding
            // it to the current_chunk. Just push it by itself
            if version_file_size >= CHUNK_SIZE {
                chunks.push(vec![(version_file, 0, version_file_size)]);
                println!("Chunks: {}", chunks.len());
                continue;
            }

            current_chunk.push((version_file, 0, version_file_size));
            if current_chunk_size + version_file_size >= CHUNK_SIZE {
                // Pop current chunk
                chunks.push(std::mem::take(&mut current_chunk));
                println!("Chunks: {}", chunks.len());
            }
        } else {
            // Enough space for it to be put in immediately
            if version_file_size + current_chunk_size < CHUNK_SIZE {
                current_chunk.push((version_file, 0, version_file_size));
                continue;
            }

            let bytes_free_in_existing_chunk = CHUNK_SIZE - current_chunk_size;
            current_chunk.push((version_file.clone(), 0, bytes_free_in_existing_chunk));
            chunks.push(std::mem::take(&mut current_chunk));

            // Loop over remaining data and create sufficient chunks to use it
            let mut offset = bytes_free_in_existing_chunk;
            while offset < version_file_size {
                let length = CHUNK_SIZE.min(version_file_size - offset);
                if length == CHUNK_SIZE {
                    chunks.push(vec![(version_file.clone(), offset, length)]);
                    println!("Chunks: {}", chunks.len());
                } else {
                    current_chunk.push((version_file.clone(), offset, length));
                    println!("Chunks: {}", chunks.len());
                }
                offset += length;
            }
        }
    }
    if current_chunk.is_empty().not() {
        chunks.push(current_chunk);
        println!("Pushed final chunk: {}", chunks.len());
    }
    println!("Chunks: {}", chunks.len());
    chunks
}

async fn read_chunks_and_generate_manifest<LogFn, ProgFn, Writer>(
    backend: &(dyn VersionBackend + Send + Sync),
    chunks: Vec<Vec<(VersionFile, u64, u64)>>,
    progress_sfn: ProgFn,
    log_sfn: &LogFn,
    factory: Option<&dyn ManifestWriterFactory<Writer = Writer>>,
    semaphore: Option<&Semaphore>,
) -> anyhow::Result<HashMap<String, ChunkData>>
where
    LogFn: Fn(String),
    ProgFn: Fn(f32),
    Writer: AsyncWrite + Unpin,
{
    let total_chunk_count = chunks.len();

    let futures = chunks.into_iter().enumerate().map(|(index, chunk)| {
        // To make the borrow checker happy
        async move {
            // The chunk size does not dictate the buffer size. Bound memory per
            // concurrent reader even for manifests with thousands of entries.
            let mut read_buf = vec![0; 1024 * 1024];

            let uuid = uuid::Uuid::new_v4().to_string();
            let mut hasher = Sha256::new();

            let mut iv = [0u8; 16];
            getrandom::fill(&mut iv).map_err(|err| anyhow!("failed to generate IV: {:?}", err))?;
            let mut chunk_data = ChunkData {
                files: Vec::new(),
                checksum: String::new(),
                iv,
            };
            let mut chunk_length = 0u64;
            let mut writer = match factory {
                Some(factory) => Some(factory.create(uuid.clone()).await?),
                None => None,
            };
            for (file, start, length) in chunk {
                let permit = if let Some(semaphore) = &semaphore {
                    Some(semaphore.acquire().await?)
                } else {
                    None
                };
                chunk_data.files.push(
                    read_and_generate_chunk_file_data(
                        backend,
                        &file,
                        start,
                        length,
                        &mut hasher,
                        &mut read_buf,
                        &mut writer,
                    )
                    .await?,
                );
                chunk_length += length;
                drop(permit);
            }
            if let Some(factory) = factory {
                factory.close(writer.expect("Failed to get writer")).await?;
            }
            let hash: String = hasher.finalize().encode_hex();
            chunk_data.checksum = hash;

            log_sfn(format!(
                "created chunk of size {} ({}b) from {} files (index {})",
                format_size(chunk_length, BINARY),
                chunk_length,
                chunk_data.files.len(),
                index
            ));

            Ok::<_, anyhow::Error>((uuid, chunk_data))
        }
    });
    let mut stream = futures::stream::iter(futures)
        .buffer_unordered(semaphore.map(|s| s.available_permits().max(1)).unwrap_or(4))
        .enumerate();
    let mut results = HashMap::new();
    let mut current_progress = 0f32;
    while let Some((_, res)) = stream.next().await {
        let (id, data) = res?;
        current_progress += 1.0;
        progress_sfn((current_progress / total_chunk_count as f32) * 100.0f32);
        results.insert(id, data);
    }
    Ok(results)
}
async fn read_and_generate_chunk_file_data<Writer>(
    backend: &(dyn VersionBackend + Sync + Send),
    file: &VersionFile,
    start: u64,
    length: u64,
    hasher: &mut Sha256,
    read_buf: &mut [u8],
    writer: &mut Option<Writer>,
) -> anyhow::Result<FileEntry>
where
    Writer: AsyncWrite + Unpin,
{
    let mut reader = backend.reader(file, start, start + length).await?;
    let mut read_total = 0u64;

    while read_total < length {
        let remaining = length - read_total;
        let buffer_len = remaining.min(read_buf.len() as u64) as usize;
        let amount = reader.read(&mut read_buf[..buffer_len]).await?;

        if amount == 0 {
            return Err(anyhow!(
                "unexpected EOF reading {}: expected {} bytes starting at offset {}, got {}",
                file.relative_filename,
                length,
                start,
                read_total
            ));
        }
        if let Some(writer) = writer.as_mut() {
            writer.write_all(&read_buf[0..amount]).await?;
        }
        hasher.update(&read_buf[0..amount]);
        read_total += amount as u64;
    }

    Ok(FileEntry {
        filename: file.relative_filename.clone(),
        start: start.try_into().unwrap(),
        length: length.try_into().unwrap(),
        permissions: file.permission,
    })
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use super::*;
    use crate::versions::types::MinimumFileObject;

    struct MockBackend {
        data: Vec<u8>,
    }

    #[async_trait]
    impl VersionBackend for MockBackend {
        fn require_whole_files(&self) -> bool {
            false
        }

        async fn list_files(&self) -> anyhow::Result<Vec<VersionFile>> {
            Ok(Vec::new())
        }

        async fn peek_file(&self, _sub_path: String) -> anyhow::Result<VersionFile> {
            Err(anyhow::anyhow!("not implemented"))
        }

        async fn reader(
            &self,
            _file: &VersionFile,
            start: u64,
            _end: u64,
        ) -> anyhow::Result<Box<dyn MinimumFileObject>> {
            let start = (start as usize).min(self.data.len());
            Ok(Box::new(Cursor::new(self.data[start..].to_vec())))
        }
    }

    fn version_file(size: u64) -> VersionFile {
        VersionFile {
            relative_filename: "file.bin".to_string(),
            permission: 0o644,
            size,
        }
    }

    #[tokio::test]
    async fn rejects_truncated_input() {
        let backend = MockBackend {
            data: b"abc".to_vec(),
        };
        let file = version_file(5);
        let mut hasher = Sha256::new();
        let mut read_buf = vec![0u8; 64];
        let mut writer: Option<Vec<u8>> = None;

        let err = read_and_generate_chunk_file_data(
            &backend,
            &file,
            0,
            5,
            &mut hasher,
            &mut read_buf,
            &mut writer,
        )
        .await
        .err()
        .expect("truncated input should be rejected");

        let message = err.to_string();
        assert!(message.contains("unexpected EOF"), "{message}");
        assert!(message.contains("expected 5 bytes"), "{message}");
        assert!(message.contains("got 3"), "{message}");
    }

    #[tokio::test]
    async fn reads_exact_expected_length() {
        let data = b"correct input".to_vec();
        let backend = MockBackend {
            data: b"correct input followed by bytes outside the chunk".to_vec(),
        };
        let file = version_file(data.len() as u64);
        let mut hasher = Sha256::new();
        let mut read_buf = vec![0u8; 4];
        let mut writer = Some(Vec::new());

        let entry = read_and_generate_chunk_file_data(
            &backend,
            &file,
            0,
            data.len() as u64,
            &mut hasher,
            &mut read_buf,
            &mut writer,
        )
        .await
        .expect("correct input should be read");

        assert_eq!(entry.filename, "file.bin");
        assert_eq!(entry.length, data.len());
        assert_eq!(writer.unwrap(), data);
        assert_eq!(hasher.finalize(), Sha256::digest(b"correct input"));
    }

    #[tokio::test]
    async fn accepts_zero_length() {
        let backend = MockBackend { data: Vec::new() };
        let file = version_file(0);
        let mut hasher = Sha256::new();
        let mut read_buf = vec![0u8; 64];
        let mut writer = Some(Vec::new());

        let entry = read_and_generate_chunk_file_data(
            &backend,
            &file,
            0,
            0,
            &mut hasher,
            &mut read_buf,
            &mut writer,
        )
        .await
        .expect("zero length should be accepted");

        assert_eq!(entry.length, 0);
        assert_eq!(writer.unwrap(), Vec::<u8>::new());
        assert_eq!(hasher.finalize(), Sha256::digest([]));
    }
}
