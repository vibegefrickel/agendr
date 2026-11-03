//! The capped diagnostics log. At `LOG_CAP` bytes, the log moves to `agendr.log.1` and replaces
//! the older file there. Then it starts a new file. Thus a long session cannot fill the disk.

use std::{
    fs::{File, OpenOptions},
    io::{self, Write},
    os::unix::fs::OpenOptionsExt as _,
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard, PoisonError},
};

/// The size at which the log starts a new file.
pub(crate) const LOG_CAP: u64 = 10 * 1024 * 1024;

/// A log file that moves aside at its cap. tracing writes through `&CappedLog`.
pub(crate) struct CappedLog {
    path: PathBuf,
    cap: u64,
    /// The open file and its length.
    file: Mutex<(File, u64)>,
}

impl CappedLog {
    /// Opens `path` for appending. A log that is already at the cap moves aside first.
    pub(crate) fn open(path: PathBuf, cap: u64) -> io::Result<Self> {
        let file = open_append(&path)?;
        let length = file.metadata()?.len();
        let log = Self {
            path,
            cap,
            file: Mutex::new((file, length)),
        };
        if length >= cap {
            // If the move fails, the log continues to grow, as in `write`.
            log.rotate(&mut log.lock()).unwrap_or_default();
        }
        Ok(log)
    }

    /// A panic in one log write must not stop all later log writes.
    fn lock(&self) -> MutexGuard<'_, (File, u64)> {
        self.file.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Moves `agendr.log` to `agendr.log.1` and opens a new `agendr.log`.
    fn rotate(&self, open: &mut (File, u64)) -> io::Result<()> {
        let mut old = self.path.clone().into_os_string();
        old.push(".1");
        std::fs::rename(&self.path, old)?;
        *open = (open_append(&self.path)?, 0);
        Ok(())
    }
}

/// The log can contain event titles, so only the owner can read it.
fn open_append(path: &Path) -> io::Result<File> {
    OpenOptions::new()
        .create(true)
        .append(true)
        .mode(0o600)
        .open(path)
}

impl Write for &CappedLog {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let mut open = self.lock();
        let written = open.0.write(buf)?;
        open.1 += written as u64;
        if open.1 >= self.cap {
            // If the move fails, the log continues to grow. A log write must not fail for this.
            self.rotate(&mut open).unwrap_or_default();
        }
        Ok(written)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.lock().0.flush()
    }
}

#[cfg(test)]
mod tests {
    use super::CappedLog;
    use std::{io::Write as _, os::unix::fs::PermissionsExt as _};

    #[test]
    fn the_log_moves_aside_at_its_cap_and_starts_a_new_file() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("agendr.log");
        let old = directory.path().join("agendr.log.1");
        std::fs::write(&path, vec![b'x'; 120]).unwrap();
        // The log is over the cap already, so it moves aside on open.
        let log = CappedLog::open(path.clone(), 100).unwrap();
        assert_eq!(std::fs::metadata(&old).unwrap().len(), 120);
        let mut writer = &log;
        writer.write_all(&[b'a'; 60]).unwrap();
        assert_eq!(std::fs::metadata(&path).unwrap().len(), 60);
        // The write that reaches the cap stays in the old file. Then the log starts a new file.
        writer.write_all(&[b'b'; 40]).unwrap();
        writer.write_all(b"c").unwrap();
        writer.flush().unwrap();
        assert_eq!(std::fs::metadata(&old).unwrap().len(), 100);
        assert_eq!(std::fs::read(&path).unwrap(), b"c");
    }

    #[test]
    fn a_new_log_file_is_readable_only_by_the_owner() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("agendr.log");
        let log = CappedLog::open(path.clone(), 10).unwrap();
        (&log).write_all(&[b'a'; 10]).unwrap();
        for file in [path, directory.path().join("agendr.log.1")] {
            let mode = std::fs::metadata(&file).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600, "{}", file.display());
        }
    }

    #[test]
    fn a_failed_move_on_open_keeps_the_log_open_and_growing() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("agendr.log");
        // A directory that is not empty cannot be the target of a rename.
        std::fs::create_dir_all(directory.path().join("agendr.log.1").join("blocker")).unwrap();
        std::fs::write(&path, vec![b'x'; 120]).unwrap();

        let log = CappedLog::open(path.clone(), 100).unwrap();
        (&log).write_all(b"a").unwrap();

        assert_eq!(std::fs::metadata(&path).unwrap().len(), 121);
    }
}
