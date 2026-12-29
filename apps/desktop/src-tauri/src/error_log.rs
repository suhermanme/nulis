//! A small local file of unexpected errors, so that a crash leaves something
//! to look at. It stays on this computer: Nulis never sends it anywhere.

use std::{
    fs::{self, OpenOptions},
    io::{self, Write as _},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, PoisonError},
    time::{SystemTime, UNIX_EPOCH},
};

const LOG_NAME: &str = "errors.log";
const PREVIOUS_LOG_NAME: &str = "errors.previous.log";
/// A full log becomes the previous one, so at most two of this size exist.
const MAX_LOG_BYTES: u64 = 256 * 1024;
const MAX_ENTRY_BYTES: usize = 8 * 1024;
/// An error that repeats without end must not wear out the disk.
const MAX_ENTRIES_PER_RUN: u32 = 200;

#[derive(Clone, Debug)]
pub struct ErrorLog(Arc<Inner>);

#[derive(Debug)]
struct Inner {
    folder: PathBuf,
    /// The user's home folder, written as `~` so the log does not name them.
    home: Option<String>,
    written: Mutex<u32>,
}

impl ErrorLog {
    pub fn new(folder: PathBuf, home: Option<&Path>) -> Self {
        Self(Arc::new(Inner {
            folder,
            home: home
                .map(|path| path.to_string_lossy().into_owned())
                .filter(|path| path.len() > 1),
            written: Mutex::new(0),
        }))
    }

    /// Adds one error. A log that cannot be written is not itself an error.
    pub fn record(&self, origin: &str, detail: &str) {
        let mut written = self
            .0
            .written
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if *written >= MAX_ENTRIES_PER_RUN {
            return;
        }
        *written += 1;
        let _ = self.append(&self.entry(origin, detail, SystemTime::now()));
    }

    /// Also records every Rust panic, then does what happened before.
    pub fn record_panics(&self) {
        let log = self.clone();
        let previous = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |panic| {
            log.record("core", &panic.to_string());
            previous(panic);
        }));
    }

    /// The log, or `None` while no error has been recorded.
    pub fn path(&self) -> Option<PathBuf> {
        [LOG_NAME, PREVIOUS_LOG_NAME]
            .iter()
            .map(|name| self.0.folder.join(name))
            .find(|path| path.is_file())
    }

    fn entry(&self, origin: &str, detail: &str, at: SystemTime) -> String {
        let detail = self.0.home.as_ref().map_or_else(
            || detail.to_owned(),
            |home| detail.replace(home.as_str(), "~"),
        );
        let mut end = detail.len().min(MAX_ENTRY_BYTES);
        while !detail.is_char_boundary(end) {
            end -= 1;
        }
        // Continued lines are indented, so an entry always starts a line.
        let detail = detail[..end].trim_end().replace('\n', "\n    ");
        format!(
            "{} Nulis {} {} {origin}: {detail}\n",
            timestamp(at),
            env!("CARGO_PKG_VERSION"),
            std::env::consts::OS,
        )
    }

    fn append(&self, entry: &str) -> io::Result<()> {
        fs::create_dir_all(&self.0.folder)?;
        let path = self.0.folder.join(LOG_NAME);
        if fs::metadata(&path).is_ok_and(|metadata| metadata.len() >= MAX_LOG_BYTES) {
            fs::rename(&path, self.0.folder.join(PREVIOUS_LOG_NAME))?;
        }
        OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)?
            .write_all(entry.as_bytes())
    }
}

/// `2026-12-29T04:31:02Z`.
fn timestamp(at: SystemTime) -> String {
    let seconds = at
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs());
    let (days, time) = (seconds / 86_400, seconds % 86_400);
    // Howard Hinnant's days-to-date method, for days since 1970.
    let shifted = days + 719_468;
    let era = shifted / 146_097;
    let day_of_era = shifted % 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_index + 2) / 5 + 1;
    let month = if month_index < 10 {
        month_index + 3
    } else {
        month_index - 9
    };
    let year = era * 400 + year_of_era + u64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        time / 3_600,
        time / 60 % 60,
        time % 60
    )
}

#[cfg(test)]
mod tests {
    use super::{timestamp, ErrorLog, LOG_NAME, MAX_ENTRIES_PER_RUN, MAX_LOG_BYTES};
    use std::{
        fs,
        path::Path,
        time::{Duration, UNIX_EPOCH},
    };

    #[test]
    fn times_are_written_as_utc_dates() {
        for (seconds, expected) in [
            (0, "1970-01-01T00:00:00Z"),
            (951_782_400, "2000-02-29T00:00:00Z"),
            (1_798_518_662, "2026-12-29T04:31:02Z"),
        ] {
            assert_eq!(
                timestamp(UNIX_EPOCH + Duration::from_secs(seconds)),
                expected
            );
        }
    }

    #[test]
    fn errors_are_kept_in_order_without_naming_the_user() {
        let root = tempfile::tempdir().expect("root");
        let log = ErrorLog::new(root.path().join("logs"), Some(Path::new("/Users/someone")));
        assert_eq!(log.path(), None);
        log.record("main window", "first\n  at /Users/someone/notes.txt");
        log.record("core", "second");
        let text = fs::read_to_string(log.path().expect("log")).expect("read");
        assert!(text.contains("main window: first\n      at ~/notes.txt\n"));
        assert!(text.find("first") < text.find("core: second"));
        assert!(!text.contains("someone"));
    }

    #[test]
    fn the_log_stays_small() {
        let root = tempfile::tempdir().expect("root");
        let log = ErrorLog::new(root.path().to_path_buf(), None);
        let path = root.path().join(LOG_NAME);
        fs::write(
            &path,
            vec![b'x'; usize::try_from(MAX_LOG_BYTES).expect("size")],
        )
        .expect("full");
        for _ in 0..MAX_ENTRIES_PER_RUN + 50 {
            log.record("core", "é");
        }
        assert!(fs::metadata(&path).expect("log").len() < MAX_LOG_BYTES);
        let lines = fs::read_to_string(&path).expect("read").lines().count();
        assert_eq!(u32::try_from(lines).expect("count"), MAX_ENTRIES_PER_RUN);
        assert_eq!(fs::read_dir(root.path()).expect("folder").count(), 2);
        // One huge error is cut, at a character.
        let other = ErrorLog::new(root.path().join("other"), None);
        other.record("core", &"é".repeat(50_000));
        assert!(fs::metadata(other.path().expect("log")).expect("log").len() < 9_000);
    }
}
