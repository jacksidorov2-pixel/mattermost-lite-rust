//! Bounded-memory file streaming, counting bytes handed to the HTTPS client.
//! Progress is not an acknowledgement that the remote server stored the bytes.
use std::{
    fs::File,
    io::{self, Read},
    sync::{Arc, atomic::{AtomicBool, AtomicU64, Ordering}},
    time::{Duration, Instant},
};

pub type ProgressSink = Arc<dyn Fn(u64, u64) + Send + Sync>;

pub struct TrackedReader<R: Read> {
    source: R,
    cancelled: Arc<AtomicBool>,
    bytes: Arc<AtomicU64>,
    total: u64,
    progress: ProgressSink,
    last_notice: Instant,
}

impl<R: Read> TrackedReader<R> {
    pub fn new(source: R, cancelled: Arc<AtomicBool>,
        bytes: Arc<AtomicU64>, total: u64, progress: ProgressSink) -> Self {
        Self {
            source, cancelled, bytes, total, progress,
            last_notice: Instant::now() - Duration::from_secs(1),
        }
    }
}

impl<R: Read> Read for TrackedReader<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.cancelled.load(Ordering::Acquire) {
            return Err(io::Error::new(io::ErrorKind::Interrupted, "Upload cancelled"));
        }
        // The caller must not allocate a buffer proportional to the file size.
        let count = self.source.read(buf)?;
        if count > 0 {
            let current = self.bytes.fetch_add(count as u64, Ordering::Relaxed)
                .saturating_add(count as u64).min(self.total);
            if current == self.total || self.last_notice.elapsed() >= Duration::from_millis(125) {
                (self.progress)(current, self.total);
                self.last_notice = Instant::now();
            }
        }
        Ok(count)
    }
}

// Keep the standard file reader separate from the UI; large files remain on disk.
pub fn open_file(path: &std::path::Path, cancel: Arc<AtomicBool>,
    uploaded: Arc<AtomicU64>, total: u64, progress: ProgressSink)
    -> io::Result<TrackedReader<File>> {
    Ok(TrackedReader::new(File::open(path)?, cancel, uploaded, total, progress))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    #[test]
    fn counts_incrementally_without_buffering_the_entire_file() {
        let cancelled = Arc::new(AtomicBool::new(false));
        let bytes = Arc::new(AtomicU64::new(0));
        let seen = Arc::new(Mutex::new(Vec::new()));
        let out = Arc::clone(&seen);
        let callback: ProgressSink = Arc::new(move |current, total| {
            out.lock().unwrap().push((current, total));
        });
        let mut reader = TrackedReader::new(io::Cursor::new(vec![42u8; 100]),
            cancelled, Arc::clone(&bytes), 100, callback);
        let mut chunk = [0u8; 16];
        let mut received = 0usize;
        loop {
            let count = reader.read(&mut chunk).unwrap();
            if count == 0 { break; }
            assert!(count <= 16);
            received += count;
        }
        assert_eq!(received, 100);
        assert_eq!(bytes.load(Ordering::Relaxed), 100);
        assert_eq!(seen.lock().unwrap().last(), Some(&(100, 100)));
    }

    #[test]
    fn cancellation_interrupts_read_before_next_chunk() {
        let cancelled = Arc::new(AtomicBool::new(false));
        let bytes = Arc::new(AtomicU64::new(0));
        let callback: ProgressSink = Arc::new(|_, _| {});
        let mut reader = TrackedReader::new(io::Cursor::new(vec![1u8; 64]),
            Arc::clone(&cancelled), Arc::clone(&bytes), 64, callback);
        let mut chunk = [0u8; 8];
        assert_eq!(reader.read(&mut chunk).unwrap(), 8);
        cancelled.store(true, Ordering::Release);
        assert_eq!(reader.read(&mut chunk).unwrap_err().kind(), io::ErrorKind::Interrupted);
        assert_eq!(bytes.load(Ordering::Relaxed), 8);
    }

    #[test]
    fn cancelled_before_first_read_does_not_consume_data() {
        let cancelled = Arc::new(AtomicBool::new(true));
        let bytes = Arc::new(AtomicU64::new(0));
        let callback: ProgressSink = Arc::new(|_, _| {});
        let mut reader = TrackedReader::new(io::Cursor::new(vec![1u8; 12]),
            cancelled, Arc::clone(&bytes), 12, callback);
        assert!(reader.read(&mut [0; 4]).is_err());
        assert_eq!(bytes.load(Ordering::Relaxed), 0);
    }
}
