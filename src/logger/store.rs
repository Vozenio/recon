//! The on-disk side of the request history: `history.jsonl` is append-only and bounded by rotation.
//! When it outgrows [`Limits`], the oldest half moves to `history-archive-<n>.jsonl.gz` (written beside it, then renamed) and the main file keeps the newest half.
//! Appends, rewrites and the final swap of a rotation all run under one lock, so a row written while a rotation is in flight is never lost.
use std::io::{BufRead, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard};

/// Rotate when the main file passes this many rows ...
pub const MAX_LINES: u64 = 200_000;
/// ... or this many bytes, whichever comes first.
pub const MAX_BYTES: u64 = 256 * 1024 * 1024;
/// Archives kept per history file; older ones are deleted.
pub const KEEP_ARCHIVES: usize = 5;
/// Appended rows between two size checks, so a flush never scans the file.
pub const CHECK_EVERY: u64 = 2_000;

#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub max_lines: u64,
    pub max_bytes: u64,
    pub keep: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_lines: MAX_LINES,
            max_bytes: MAX_BYTES,
            keep: KEEP_ARCHIVES,
        }
    }
}

static LOCK: Mutex<()> = Mutex::new(());
/// Bumped by every rewrite of a main file; a rotation of that file that started before one
/// gives up. Counted per file: another project's (or another test's) rewrite says nothing
/// about this one.
static GENERATIONS: Mutex<Vec<(std::path::PathBuf, u64)>> = Mutex::new(Vec::new());
pub(super) fn generation_of(main: &Path) -> u64 {
    let counts = GENERATIONS.lock().unwrap_or_else(|p| p.into_inner());
    counts
        .iter()
        .find(|(path, _)| path == main)
        .map_or(0, |(_, count)| *count)
}
static BUSY: AtomicBool = AtomicBool::new(false);
static SINCE_CHECK: AtomicU64 = AtomicU64::new(0);

// External-message collection takes its publication lock before this history lock.
pub(crate) fn lock() -> MutexGuard<'static, ()> {
    LOCK.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

pub(super) fn rewritten(main: &Path) {
    let mut counts = GENERATIONS.lock().unwrap_or_else(|p| p.into_inner());
    match counts.iter_mut().find(|(path, _)| path == main) {
        Some((_, count)) => *count += 1,
        None => counts.push((main.to_path_buf(), 1)),
    }
}

fn archive_prefix(main: &Path) -> String {
    let stem = main
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("history");
    format!("{stem}-archive-")
}

const ARCHIVE_SUFFIX: &str = ".jsonl.gz";

/// Existing archives of `main`, oldest first.
pub fn archives(main: &Path) -> Vec<(u64, PathBuf)> {
    let Some(dir) = main.parent() else {
        return Vec::new();
    };
    let prefix = archive_prefix(main);
    let Ok(read) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut found: Vec<(u64, PathBuf)> = read
        .flatten()
        .filter_map(|item| {
            let name = item.file_name().to_string_lossy().into_owned();
            let seq = name
                .strip_prefix(&prefix)?
                .strip_suffix(ARCHIVE_SUFFIX)?
                .parse()
                .ok()?;
            Some((seq, item.path()))
        })
        .collect();
    found.sort();
    found
}

pub fn open_archive(path: &Path) -> std::io::Result<impl BufRead> {
    let file = std::fs::File::open(path)?;
    Ok(std::io::BufReader::with_capacity(
        64 * 1024,
        flate2::read::MultiGzDecoder::new(file),
    ))
}

pub fn remove_archives(main: &Path) {
    let _guard = lock();
    for (_, path) in archives(main) {
        let _ = std::fs::remove_file(path);
    }
}

/// The last `want` rows `accept` takes, oldest first, read backwards from the end in chunks so the file is never loaded whole.
/// Blank and unparsable lines (a torn write) do not count towards `want`.
pub fn tail<T>(path: &Path, want: usize, mut accept: impl FnMut(&[u8]) -> Option<T>) -> Vec<T> {
    const CHUNK: u64 = 1024 * 1024;
    let mut found = Vec::new();
    let Ok(mut file) = std::fs::File::open(path) else {
        return found;
    };
    let Ok(mut pos) = file.seek(SeekFrom::End(0)) else {
        return found;
    };
    let mut carry: Vec<u8> = Vec::new();
    let mut take = |line: &[u8], found: &mut Vec<T>| {
        if !line.iter().all(u8::is_ascii_whitespace)
            && let Some(item) = accept(line)
        {
            found.push(item);
        }
    };
    while pos > 0 && found.len() < want {
        let size = pos.min(CHUNK);
        pos -= size;
        let mut block = vec![0u8; size as usize];
        if file.seek(SeekFrom::Start(pos)).is_err() || file.read_exact(&mut block).is_err() {
            break;
        }
        block.extend_from_slice(&carry);
        let mut end = block.len();
        // Everything after the first newline in the block is whole lines; the head may continue in the previous chunk.
        while let Some(newline) = block[..end].iter().rposition(|byte| *byte == b'\n') {
            take(&block[newline + 1..end], &mut found);
            end = newline;
            if found.len() >= want {
                break;
            }
        }
        carry = block[..end].to_vec();
        if found.len() >= want {
            carry.clear();
            break;
        }
    }
    if pos == 0 && found.len() < want && !carry.is_empty() {
        take(&carry, &mut found);
    }
    found.truncate(want);
    found.reverse();
    found
}

/// Count appended rows and, every [`CHECK_EVERY`], look at the file on a background thread.
pub fn note_appended(path: &Path, rows: usize, limits: Limits) {
    let total = SINCE_CHECK.fetch_add(rows as u64, Ordering::SeqCst) + rows as u64;
    if total >= CHECK_EVERY {
        SINCE_CHECK.store(0, Ordering::SeqCst);
        maintain_in_background(path.to_path_buf(), limits);
    }
}

pub fn maintain_in_background(path: PathBuf, limits: Limits) {
    if BUSY
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return;
    }
    let spawned = std::thread::Builder::new()
        .name("history-rotation".into())
        .spawn({
            let path = path.clone();
            move || {
                if rotate(&path, limits).is_ok()
                    && let Some(directory) = path.parent()
                {
                    let _ = crate::paths::collect_messages(directory);
                }
                BUSY.store(false, Ordering::SeqCst);
            }
        });
    if spawned.is_err() {
        BUSY.store(false, Ordering::SeqCst);
    }
}

fn count_rows(path: &Path, bytes: u64) -> std::io::Result<u64> {
    let mut reader =
        std::io::BufReader::with_capacity(256 * 1024, std::fs::File::open(path)?).take(bytes);
    let mut rows = 0;
    let mut line = Vec::new();
    loop {
        line.clear();
        if reader.read_until(b'\n', &mut line)? == 0 {
            return Ok(rows);
        }
        rows += 1;
    }
}

/// Rotate `main` if it is over `limits`: the oldest half goes to a new gzip archive, the newest half stays.
/// Returns whether it rotated. Any failure leaves `main` exactly as it was.
pub fn rotate(main: &Path, limits: Limits) -> std::io::Result<bool> {
    let generation = generation_of(main);
    let Some(parent) = main.parent() else {
        return Ok(false);
    };
    let length = match std::fs::metadata(main) {
        Ok(meta) => meta.len(),
        Err(_) => return Ok(false),
    };
    let rows = count_rows(main, length)?;
    if rows <= limits.max_lines && length <= limits.max_bytes {
        return Ok(false);
    }
    let old_rows = rows - rows / 2;
    // Stage the archive: the first `old_rows` rows, gzipped.
    let mut archive = tempfile::NamedTempFile::new_in(parent)?;
    let mut source = std::io::BufReader::with_capacity(256 * 1024, std::fs::File::open(main)?);
    let mut cut = 0u64;
    {
        let mut gz = flate2::write::GzEncoder::new(&mut archive, flate2::Compression::fast());
        let mut line = Vec::new();
        for _ in 0..old_rows {
            line.clear();
            let read = source.read_until(b'\n', &mut line)?;
            if read == 0 {
                break;
            }
            gz.write_all(&line)?;
            cut += read as u64;
        }
        gz.finish()?;
    }
    archive.as_file().sync_all()?;
    // Windows cannot replace a destination still held by this reader.
    drop(source);
    // Stage the new main: everything from the cut up to the length we measured.
    let mut fresh = tempfile::NamedTempFile::new_in(parent)?;
    {
        let mut tail = std::fs::File::open(main)?;
        tail.seek(SeekFrom::Start(cut))?;
        std::io::copy(&mut tail.take(length - cut), &mut fresh)?;
    }
    // Swap under the lock; rows appended since we measured come along.
    let _guard = lock();
    if generation_of(main) != generation {
        return Ok(false);
    }
    {
        let mut live = std::fs::File::open(main)?;
        if live.metadata()?.len() < length {
            return Ok(false);
        }
        live.seek(SeekFrom::Start(length))?;
        std::io::copy(&mut live, &mut fresh)?;
    }
    fresh.as_file().sync_all()?;
    let next = archives(main).last().map_or(1, |(seq, _)| seq + 1);
    let target = parent.join(format!("{}{next}{ARCHIVE_SUFFIX}", archive_prefix(main)));
    archive.persist(&target).map_err(|error| error.error)?;
    if let Err(error) = fresh.persist(main) {
        let _ = std::fs::remove_file(&target);
        return Err(error.error);
    }
    let all = archives(main);
    for (_, old) in all.iter().take(all.len().saturating_sub(limits.keep)) {
        let _ = std::fs::remove_file(old);
    }
    Ok(true)
}
