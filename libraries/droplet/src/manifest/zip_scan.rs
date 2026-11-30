use std::{
    cell::Cell,
    collections::{HashMap, HashSet},
    fs::File,
    io::{self, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    rc::Rc,
    time::{Duration, Instant},
};

use libarchive_drop::{
    archive::{Entry, FileType},
    reader::{Builder, Reader},
};
use tokio::sync::mpsc;

use super::*;

// A job reads the central directory and entry data using one seekable handle.
// The allowance covers format probes and read-ahead on even very small ZIPs.
const PROBE_ALLOWANCE: u64 = 256 * 1024;
const MAX_SCAN_TIME: Duration = Duration::from_secs(6 * 60 * 60);

struct MeteredZip {
    file: File,
    length: u64,
    remaining: Rc<Cell<u64>>,
    started: Instant,
    sender: mpsc::Sender<Event>,
}

impl MeteredZip {
    fn check(&self) -> io::Result<()> {
        if self.sender.is_closed() {
            return Err(io::Error::other("ZIP manifest job cancelled"));
        }
        if self.started.elapsed() > MAX_SCAN_TIME {
            return Err(io::Error::other("ZIP manifest scan timed out"));
        }
        Ok(())
    }
}

impl Read for MeteredZip {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.check()?;
        if self.remaining.get() == 0 {
            return Err(io::Error::other(
                "ZIP manifest scan exceeded its archive read budget",
            ));
        }
        let len = self.remaining.get().min(buf.len() as u64) as usize;
        let count = self.file.read(&mut buf[..len])?;
        self.remaining.set(self.remaining.get() - count as u64);
        Ok(count)
    }
}

impl Seek for MeteredZip {
    fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
        self.check()?;
        let next = match pos {
            SeekFrom::Start(n) => Some(n),
            SeekFrom::End(n) => self.length.checked_add_signed(n),
            SeekFrom::Current(n) => self.file.stream_position()?.checked_add_signed(n),
        };
        match next {
            Some(next) if next <= self.length => self.file.seek(SeekFrom::Start(next)),
            _ => Err(io::Error::other("ZIP seek outside archive")),
        }
    }
}

enum Event {
    Entry(FileEntry, f32),
    Data(Vec<u8>),
}

fn scan(
    path: PathBuf,
    mut selected: HashSet<String>,
    tx: mpsc::Sender<Event>,
) -> anyhow::Result<(u64, u64)> {
    let strict = !selected.is_empty();
    let file = File::open(path)?;
    let length = file.metadata()?.len();
    let budget = length.saturating_mul(2).saturating_add(PROBE_ALLOWANCE);
    let remaining = Rc::new(Cell::new(budget));
    let input = MeteredZip {
        file,
        length,
        remaining: remaining.clone(),
        started: Instant::now(),
        sender: tx.clone(),
    };
    let builder = Builder::new();
    builder.support_seekable_zip()?;
    // The seekable ZIP reader walks local-header offsets in ascending order,
    // using central-directory metadata for ZIP64, sizes, and file types.
    let mut archive = builder.open_seekable(input)?;
    let mut seen = HashSet::new();
    let mut buffer = vec![0; 1024 * 1024];
    loop {
        if tx.is_closed() {
            anyhow::bail!("ZIP manifest job cancelled");
        }
        let Some(header) = archive.next_header_checked()? else {
            break;
        };
        let name = header.pathname_checked()?;
        if matches!(name, "." | "./") && matches!(header.filetype(), FileType::Directory) {
            continue;
        }
        droplet_types::archive_relative_path(name.trim_end_matches('/'))?;
        if strict {
            anyhow::ensure!(
                !header.has_hardlink(),
                "ZIP companions cannot contain hard links"
            );
        }
        match header.filetype() {
            FileType::Directory => continue,
            FileType::RegularFile => (),
            _ if strict => anyhow::bail!("ZIP companions cannot contain links or special entries"),
            _ => continue,
        }
        anyhow::ensure!(!header.has_hardlink(), "ZIP cannot contain hard links");
        anyhow::ensure!(
            seen.insert(name.to_owned()),
            "ZIP contains duplicate entries: {name}"
        );
        if strict && !selected.remove(name) {
            continue;
        }
        anyhow::ensure!(
            !header.is_encrypted(),
            "Password-protected archives are not supported"
        );
        let filename = name.to_owned();
        let size: u64 = header.size().try_into()?;
        let progress = (archive.header_position().max(0) as f64 / length.max(1) as f64 * 100.0)
            .min(99.0) as f32;
        if tx
            .blocking_send(Event::Entry(
                FileEntry {
                    filename,
                    start: 0,
                    length: size.try_into()?,
                    permissions: 0o744,
                },
                progress,
            ))
            .is_err()
        {
            anyhow::bail!("ZIP manifest job cancelled");
        }
        let mut left = size;
        loop {
            if tx.is_closed() {
                anyhow::bail!("ZIP manifest job cancelled");
            }
            // Read through EOF even when the expected size was consumed so the
            // decoder can validate the end of the entry (including its CRC).
            let count = archive.read_data(&mut buffer)?;
            if count == 0 {
                anyhow::ensure!(left == 0, "ZIP entry ended before its declared size");
                break;
            }
            anyhow::ensure!(count as u64 <= left, "ZIP entry exceeds its declared size");
            left -= count as u64;
            if tx
                .blocking_send(Event::Data(buffer[..count].to_vec()))
                .is_err()
            {
                anyhow::bail!("ZIP manifest job cancelled");
            }
        }
    }
    anyhow::ensure!(
        selected.is_empty(),
        "One or more selected ZIP entries are missing"
    );
    Ok((budget - remaining.get(), length))
}

struct Chunk<W> {
    id: String,
    files: Vec<FileEntry>,
    length: u64,
    hash: Sha256,
    writer: Option<W>,
}

impl<W: AsyncWrite + Unpin> Chunk<W> {
    async fn new(factory: Option<&dyn ManifestWriterFactory<Writer = W>>) -> anyhow::Result<Self> {
        let id = uuid::Uuid::new_v4().to_string();
        Ok(Self {
            writer: match factory {
                Some(factory) => Some(factory.create(id.clone()).await?),
                None => None,
            },
            id,
            files: Vec::new(),
            length: 0,
            hash: Sha256::new(),
        })
    }

    async fn finish(
        self,
        factory: Option<&dyn ManifestWriterFactory<Writer = W>>,
        chunks: &mut HashMap<String, ChunkData>,
    ) -> anyhow::Result<()> {
        if let (Some(factory), Some(writer)) = (factory, self.writer) {
            factory.close(writer).await?;
        }
        let mut iv = [0; 16];
        getrandom::fill(&mut iv).map_err(|err| anyhow!("failed to generate IV: {err}"))?;
        chunks.insert(
            self.id,
            ChunkData {
                files: self.files,
                checksum: self.hash.finalize().encode_hex(),
                iv,
            },
        );
        Ok(())
    }
}

pub(super) async fn generate<W: AsyncWrite + Unpin>(
    path: &Path,
    selected_files: &[String],
    progress: impl Fn(f32),
    log: impl Fn(String),
    factory: Option<&dyn ManifestWriterFactory<Writer = W>>,
    semaphore: Option<&Semaphore>,
) -> anyhow::Result<Manifest> {
    let _permit = match semaphore {
        Some(semaphore) => Some(semaphore.acquire().await?),
        None => None,
    };
    log("Indexing and hashing ZIP entries in archive order…".into());
    let (tx, mut rx) = mpsc::channel(2);
    let path = path.to_owned();
    let selected = selected_files.iter().cloned().collect();
    let worker = tokio::task::spawn_blocking(move || scan(path, selected, tx));
    let mut chunks = HashMap::new();
    let mut current: Option<Chunk<W>> = None;
    while let Some(event) = rx.recv().await {
        match event {
            Event::Entry(file, p) => {
                if current.as_ref().is_some_and(|chunk| {
                    chunk.length >= CHUNK_SIZE
                        || chunk.files.len() >= MAX_FILE_COUNT
                        || file.length as u64 >= CHUNK_SIZE
                }) {
                    current.take().unwrap().finish(factory, &mut chunks).await?;
                    progress(p);
                }
                if current.is_none() {
                    current = Some(Chunk::new(factory).await?);
                }
                let chunk = current.as_mut().unwrap();
                chunk.length += file.length as u64;
                chunk.files.push(file);
            }
            Event::Data(buf) => {
                let chunk = current.as_mut().expect("data must follow an entry header");
                if let Some(writer) = &mut chunk.writer {
                    writer.write_all(&buf).await?;
                }
                chunk.hash.update(buf);
            }
        }
    }
    let (read_bytes, archive_size) = worker.await??;
    if let Some(chunk) = current {
        chunk.finish(factory, &mut chunks).await?;
    }
    log(format!(
        "Indexed ZIP into {} chunks; read {read_bytes} of {archive_size} archive bytes",
        chunks.len()
    ));
    progress(100.0);
    finish_manifest(chunks)
}
