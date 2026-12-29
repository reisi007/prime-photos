//! Private, bounded file sink for the desktop logger. This module owns only
//! the active log, its single archive and a persistent empty lock file.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

const TRUNCATED: &[u8] = b" [truncated]\n";

pub(super) struct RotatingLog {
    path: PathBuf,
    archive: PathBuf,
    file: Option<File>,
    limit: usize,
    // logging::init runs before the app's single-instance guard, including
    // fixture/second-launch processes. Hold an OS lock for the entire sink
    // lifetime, including rotations; contenders log to stderr only.
    _lease: File,
}

fn companion(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_os_string();
    name.push(suffix);
    PathBuf::from(name)
}

// Only the app's exact regular-file names are eligible. In particular,
// never follow an existing symlink or remove a directory at a log path.
fn check_regular(path: &Path) -> io::Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_file() => {
            #[cfg(unix)]
            {
                use std::os::unix::fs::MetadataExt;
                if meta.nlink() != 1 {
                    return Err(io::Error::other("log path is a hard link"));
                }
            }
            Ok(true)
        }
        Ok(_) => Err(io::Error::other("log path is not a regular file")),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error),
    }
}

fn private_options() -> OpenOptions {
    let mut options = OpenOptions::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        // Creation only: keep existing filesystem permissions unchanged.
        options.mode(0o600);
    }
    options.read(true);
    options
}

fn open_append(path: &Path) -> io::Result<File> {
    let existing = check_regular(path)?;
    let mut options = private_options();
    options.append(true);
    if !existing {
        options.create_new(true);
    }
    options.open(path)
}

// The old append-only version may have left a huge file. Read only a bounded
// suffix, retain complete recent lines, and trim only that exact app log.
fn trim_legacy(path: &Path, limit: usize) -> io::Result<()> {
    if !check_regular(path)? {
        return Ok(());
    }
    let mut file = File::open(path)?;
    let size = file.metadata()?.len();
    if size <= limit as u64 {
        return Ok(());
    }
    file.seek(SeekFrom::Start(size - limit as u64))?;
    let mut tail = Vec::with_capacity(limit);
    (&mut file).take(limit as u64).read_to_end(&mut tail)?;
    // The suffix can start mid-record (or mid-UTF-8 character). Keep the
    // complete records after the first newline, through the last newline.
    let start = tail.iter().position(|byte| *byte == b'\n').map(|i| i + 1);
    let end = tail.iter().rposition(|byte| *byte == b'\n').map(|i| i + 1);
    let retained = match (start, end) {
        (Some(start), Some(end)) if start < end => &tail[start..end],
        _ => &[],
    };
    // Replace the named log instead of truncating the opened inode. This
    // also avoids altering another hard-linked name on filesystems where
    // link counts are unavailable. A failed migration can lose old log
    // history, but does not touch any path outside the log family.
    drop(file);
    check_regular(path)?;
    fs::remove_file(path)?;
    open_append(path)?.write_all(retained)
}

impl RotatingLog {
    pub(super) fn open(path: PathBuf, limit: usize) -> io::Result<Self> {
        if limit < TRUNCATED.len() {
            return Err(io::Error::other("log limit too small"));
        }
        let archive = companion(&path, ".1");
        let lock_path = companion(&path, ".lock");
        // Validate both data paths before modifying either. The lock is
        // never removed, since a contender might still hold its inode.
        check_regular(&path)?;
        check_regular(&archive)?;
        let exists = check_regular(&lock_path)?;
        let mut options = private_options();
        options.write(true);
        if !exists {
            options.create_new(true);
        }
        let lease = options.open(lock_path)?;
        lease.try_lock().map_err(|_| io::Error::other("log lease unavailable"))?;

        trim_legacy(&archive, limit)?;
        trim_legacy(&path, limit)?;
        let file = open_append(&path)?;
        Ok(Self {
            path,
            archive,
            file: Some(file),
            limit,
            _lease: lease,
        })
    }

    fn active(&mut self) -> io::Result<&mut File> {
        if self.file.is_none() {
            trim_legacy(&self.path, self.limit)?;
            self.file = Some(open_append(&self.path)?);
        }
        self.file.as_mut().ok_or_else(|| io::Error::other("log unavailable"))
    }

    fn rotate(&mut self) -> io::Result<()> {
        check_regular(&self.path)?;
        check_regular(&self.archive)?;
        // Close before rename for platforms which disallow renaming an
        // open file. If rename fails, neither existing file is deleted.
        drop(self.file.take());
        trim_legacy(&self.path, self.limit)?;
        fs::rename(&self.path, &self.archive)?;
        self.file = Some(open_append(&self.path)?);
        Ok(())
    }
}

impl Write for RotatingLog {
    // DualLogger calls write_all once per fully formatted record. A single
    // huge record is deliberately truncated rather than exceeding the budget
    // or splitting it across archived/current files.
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        let mut prefix = buf.len();
        let truncate = prefix > self.limit;
        if truncate {
            prefix = self.limit - TRUNCATED.len();
            if let Ok(text) = std::str::from_utf8(buf) {
                while !text.is_char_boundary(prefix) {
                    prefix -= 1;
                }
            }
        }
        let length = prefix + if truncate { TRUNCATED.len() } else { 0 };
        let limit = self.limit as u64;
        let size = self.active()?.metadata()?.len();
        if size.saturating_add(length as u64) > limit {
            self.rotate()?;
        }
        let file = self.active()?;
        file.write_all(&buf[..prefix])?;
        if truncate {
            file.write_all(TRUNCATED)?;
        }
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        match self.file.as_mut() {
            Some(file) => file.flush(),
            None => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};

    struct Fixture(PathBuf);

    impl Fixture {
        fn new() -> Self {
            static NEXT: AtomicUsize = AtomicUsize::new(0);
            let dir = std::env::temp_dir().join(format!(
                "prime-log-test-{}-{}-{}",
                std::process::id(),
                SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos(),
                NEXT.fetch_add(1, Ordering::Relaxed),
            ));
            fs::create_dir(&dir).unwrap();
            Self(dir)
        }

        fn log(&self) -> PathBuf {
            self.0.join("prime-photos.log")
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn bounded_rotations_keep_latest_records_and_only_log_files() {
        let f = Fixture::new();
        let path = f.log();
        let archive = companion(&path, ".1");
        let photo = f.0.join("untouched-photo.jpg");
        fs::write(&photo, b"photo sentinel").unwrap();
        let mut log = RotatingLog::open(path.clone(), 64).unwrap();
        for n in 0..100 {
            log.write_all(format!("record {n:03} fixture\n").as_bytes()).unwrap();
            assert!(fs::metadata(&path).unwrap().len() <= 64);
            if archive.exists() {
                assert!(fs::metadata(&archive).unwrap().len() <= 64);
            }
        }
        log.flush().unwrap();
        let current = fs::read_to_string(&path).unwrap();
        let previous = fs::read_to_string(&archive).unwrap();
        assert!(current.contains("record 099 fixture"));
        assert!(!previous.contains("record 000 fixture"));
        assert!(current.len() + previous.len() <= 128);
        assert_eq!(fs::read(photo).unwrap(), b"photo sentinel");
        // Reopening retains the bounded files.
        drop(log);
        let mut again = RotatingLog::open(path.clone(), 64).unwrap();
        again.write_all(b"new launch\n").unwrap();
        assert!(fs::read_to_string(path).unwrap().contains("new launch"));
    }

    #[test]
    fn old_append_only_logs_are_bounded_on_open() {
        let f = Fixture::new();
        let path = f.log();
        let archive = companion(&path, ".1");
        let legacy = format!("{}latest old record\n", "old record\n".repeat(100));
        fs::write(&path, &legacy).unwrap();
        fs::write(&archive, &legacy).unwrap();
        let _log = RotatingLog::open(path.clone(), 64).unwrap();
        for p in [path, archive] {
            let data = fs::read_to_string(p).unwrap();
            assert!(data.len() <= 64);
            assert!(data.ends_with("latest old record\n"));
        }
    }

    #[test]
    fn oversized_utf8_record_is_truncated_at_character_boundary() {
        let f = Fixture::new();
        let path = f.log();
        let mut log = RotatingLog::open(path.clone(), 33).unwrap();
        let record = "🦊".repeat(100);
        log.write_all(record.as_bytes()).unwrap();
        let data = fs::read_to_string(path).unwrap();
        assert!(data.len() <= 33);
        assert!(data.ends_with(" [truncated]\n"));
    }

    #[test]
    fn independent_sink_cannot_take_live_lease() {
        let f = Fixture::new();
        let path = f.log();
        let mut first = RotatingLog::open(path.clone(), 64).unwrap();
        assert!(RotatingLog::open(path.clone(), 64).is_err());
        first.write_all(b"still active\n").unwrap();
        drop(first);
        assert!(RotatingLog::open(path, 64).is_ok());
    }

    #[test]
    fn directory_at_archive_path_is_not_removed() {
        let f = Fixture::new();
        let path = f.log();
        let archive = companion(&path, ".1");
        fs::create_dir(&archive).unwrap();
        fs::write(archive.join("sentinel"), b"keep").unwrap();
        assert!(RotatingLog::open(path, 64).is_err());
        assert_eq!(fs::read(archive.join("sentinel")).unwrap(), b"keep");
    }

    #[test]
    fn failed_rotation_drops_record_and_keeps_existing_files() {
        let f = Fixture::new();
        let path = f.log();
        let archive = companion(&path, ".1");
        let mut log = RotatingLog::open(path.clone(), 32).unwrap();
        log.write_all(b"first complete record\n").unwrap();
        fs::create_dir(&archive).unwrap();
        fs::write(archive.join("sentinel"), b"keep").unwrap();
        assert!(log.write_all(b"second complete record\n").is_err());
        assert_eq!(fs::read(path).unwrap(), b"first complete record\n");
        assert_eq!(fs::read(archive.join("sentinel")).unwrap(), b"keep");
    }

    #[cfg(unix)]
    #[test]
    fn new_log_and_lock_are_private() {
        use std::os::unix::fs::PermissionsExt;
        let f = Fixture::new();
        let path = f.log();
        let mut log = RotatingLog::open(path.clone(), 32).unwrap();
        log.write_all(b"first complete record\n").unwrap();
        log.write_all(b"second complete record\n").unwrap();
        for p in [&path, &companion(&path, ".1"), &companion(&path, ".lock")] {
            assert_eq!(fs::metadata(p).unwrap().permissions().mode() & 0o777, 0o600);
        }
    }

    #[cfg(unix)]
    #[test]
    fn existing_links_are_not_followed() {
        use std::os::unix::fs::symlink;
        let f = Fixture::new();
        let path = f.log();
        let photo = f.0.join("untouched-photo.jpg");
        fs::write(&photo, b"photo sentinel").unwrap();
        symlink(&photo, &path).unwrap();
        assert!(RotatingLog::open(path.clone(), 64).is_err());
        fs::remove_file(&path).unwrap();
        fs::hard_link(&photo, &path).unwrap();
        assert!(RotatingLog::open(path, 64).is_err());
        assert_eq!(fs::read(photo).unwrap(), b"photo sentinel");
    }
}
