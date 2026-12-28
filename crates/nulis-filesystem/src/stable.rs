//! The bytes a document is read from, protected from other programs.
//!
//! A document reads its unedited parts from the file it was opened from. A
//! program that rewrites that file in place would change those parts under
//! the editor, so Nulis reads from a private copy: a clone that shares the
//! file's disk blocks where the file system supports it (any size, at once),
//! else a plain copy of a file up to [`MAX_COPIED_SOURCE_BYTES`]. A larger
//! file is read directly, and [`StableSource::is_intact`] tells whether it
//! still holds what was opened.

use nulis_large_file::{FileSource, ReadAt};
use std::{
    fs::{self, File, Metadata},
    io::{self, Write},
    path::Path,
    time::SystemTime,
};

/// Largest file copied when the file system cannot clone it.
pub const MAX_COPIED_SOURCE_BYTES: u64 = 16 * 1024 * 1024;
const COPY_CHUNK: usize = 256 * 1024;

type Stamp = (u64, Option<SystemTime>);

fn stamp(metadata: &Metadata) -> Stamp {
    (metadata.len(), metadata.modified().ok())
}

/// An open source of document bytes.
#[derive(Debug)]
pub struct StableSource {
    file: File,
    private: bool,
    stamp: Stamp,
}

impl StableSource {
    /// Opens `path`, reading from a private copy kept in `directory` when one
    /// can be made. The copy goes when it is closed: it has no name, except on
    /// Windows, which removes it by itself, even after a crash. Callers
    /// compare the file's fingerprint before and after, as for any open.
    ///
    /// # Errors
    /// Returns an I/O error when the file cannot be opened.
    pub fn open(path: &Path, directory: &Path) -> io::Result<Self> {
        let direct = Self::open_direct(path, false)?;
        // Failing to copy (a full disk) must not stop the file from opening.
        match unnamed_copy(&direct.file, directory) {
            Ok(Some(file)) => {
                let stamp = stamp(&file.metadata()?);
                Ok(Self {
                    file,
                    private: true,
                    stamp,
                })
            }
            Ok(None) | Err(_) => Ok(direct),
        }
    }

    /// Opens a file that belongs to Nulis itself, so nothing else writes it.
    ///
    /// # Errors
    /// Returns an I/O error when the file cannot be opened.
    pub fn open_own(path: &Path) -> io::Result<Self> {
        Self::open_direct(path, true)
    }

    fn open_direct(path: &Path, private: bool) -> io::Result<Self> {
        let file = File::open(path)?;
        let metadata = file.metadata()?;
        if !metadata.is_file() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "source is not a regular file",
            ));
        }
        Ok(Self {
            stamp: stamp(&metadata),
            file,
            private,
        })
    }

    /// A random-access reader over these bytes.
    ///
    /// # Errors
    /// Returns an I/O error when the handle cannot be duplicated.
    pub fn reader(&self) -> io::Result<FileSource> {
        FileSource::from_file(self.file.try_clone()?)
    }

    /// Whether these bytes are out of reach of whoever writes the file.
    #[must_use]
    pub fn is_private(&self) -> bool {
        self.private
    }

    /// Whether the bytes are still the ones that were opened. A file that was
    /// replaced (rather than rewritten) stays intact behind the open handle.
    #[must_use]
    pub fn is_intact(&self) -> bool {
        self.private
            || self
                .file
                .metadata()
                .is_ok_and(|metadata| stamp(&metadata) == self.stamp)
    }

    /// Writes these bytes to a new file at `destination`, for recovery after
    /// the original is gone. Returns false when they are too large to copy.
    ///
    /// # Errors
    /// Returns an I/O error when the copy cannot be written; nothing is left behind.
    pub fn write_copy(&self, destination: &Path) -> io::Result<bool> {
        let result = named_copy(&self.file, destination);
        if !matches!(result, Ok(true)) {
            let _ = fs::remove_file(destination);
        }
        result
    }
}

fn named_copy(source: &File, destination: &Path) -> io::Result<bool> {
    if clone_to(source, destination).is_ok() {
        File::open(destination)?.sync_all()?;
        return Ok(true);
    }
    if source.metadata()?.len() > MAX_COPIED_SOURCE_BYTES {
        return Ok(false);
    }
    let mut file = File::create(destination)?;
    copy_bytes(source, &mut file)?;
    file.sync_all()?;
    Ok(true)
}

#[cfg(target_os = "macos")]
fn unnamed_copy(source: &File, directory: &Path) -> io::Result<Option<File>> {
    // macOS clones to a name only: clone into a folder that is removed at once.
    let folder = tempfile::Builder::new()
        .prefix("source-")
        .tempdir_in(directory)?;
    let path = folder.path().join("copy");
    if clone_to(source, &path).is_ok() {
        if let Ok(file) = File::open(&path) {
            return Ok(Some(file));
        }
    }
    drop(folder);
    plain_copy(source, directory)
}

#[cfg(not(target_os = "macos"))]
fn unnamed_copy(source: &File, directory: &Path) -> io::Result<Option<File>> {
    #[cfg(target_os = "linux")]
    {
        let file = tempfile::tempfile_in(directory)?;
        if rustix::fs::ioctl_ficlone(&file, source).is_ok() {
            return Ok(Some(file));
        }
    }
    plain_copy(source, directory)
}

fn plain_copy(source: &File, directory: &Path) -> io::Result<Option<File>> {
    if source.metadata()?.len() > MAX_COPIED_SOURCE_BYTES {
        return Ok(None);
    }
    let mut file = tempfile::tempfile_in(directory)?;
    copy_bytes(source, &mut file)?;
    Ok(Some(file))
}

#[cfg(target_os = "macos")]
fn clone_to(source: &File, destination: &Path) -> io::Result<()> {
    use std::os::macos::fs::MetadataExt as _;
    // UF_IMMUTABLE, UF_APPEND, SF_IMMUTABLE, SF_APPEND. A clone of a file
    // locked in the Finder is locked too, and could not be removed again.
    const LOCKED: u32 = 0x0006_0006;
    if source.metadata()?.st_flags() & LOCKED != 0 {
        return Err(io::ErrorKind::Unsupported.into());
    }
    rustix::fs::fclonefileat(
        source,
        rustix::fs::CWD,
        destination,
        rustix::fs::CloneFlags::empty(),
    )?;
    Ok(())
}

#[cfg(target_os = "linux")]
fn clone_to(source: &File, destination: &Path) -> io::Result<()> {
    let file = File::create(destination)?;
    rustix::fs::ioctl_ficlone(&file, source)?;
    Ok(())
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
fn clone_to(_source: &File, _destination: &Path) -> io::Result<()> {
    Err(io::ErrorKind::Unsupported.into())
}

/// Copies by position, so the source handle's own cursor is never moved.
fn copy_bytes(source: &File, destination: &mut File) -> io::Result<()> {
    let reader = FileSource::from_file(source.try_clone()?)?;
    let mut buffer = vec![0; COPY_CHUNK];
    let mut offset = 0;
    loop {
        let read = reader.read_at(offset, &mut buffer)?;
        if read == 0 {
            break;
        }
        destination.write_all(&buffer[..read])?;
        offset += read as u64;
    }
    if offset != reader.len() {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    destination.flush()
}

#[cfg(test)]
mod tests {
    use super::StableSource;
    use nulis_large_file::ReadAt;
    use std::fs;

    fn text(source: &StableSource) -> String {
        let reader = source.reader().expect("reader");
        let mut bytes = vec![0; usize::try_from(reader.len()).expect("small")];
        reader.read_exact_at(0, &mut bytes).expect("read");
        String::from_utf8(bytes).expect("utf-8")
    }

    #[test]
    fn rewriting_a_file_in_place_does_not_change_an_opened_source() {
        let root = tempfile::tempdir().expect("root");
        let path = root.path().join("a.txt");
        fs::write(&path, "as opened").expect("file");
        let session = root.path().join("session");
        fs::create_dir(&session).expect("session");
        let source = StableSource::open(&path, &session).expect("open");
        fs::write(&path, "new").expect("rewrite in place");
        assert!(source.is_intact());
        assert_eq!(text(&source), "as opened");
        // Windows shows the copy's name until it is closed.
        let shown = usize::from(cfg!(windows));
        assert_eq!(fs::read_dir(&session).expect("session").count(), shown);
        let copy = session.join("document-1.kept");
        assert!(source.write_copy(&copy).expect("copy"));
        assert_eq!(fs::read_to_string(&copy).expect("copy"), "as opened");
        drop(source);
        fs::remove_file(&copy).expect("remove");
        assert_eq!(
            fs::read_dir(&session).expect("session").count(),
            0,
            "the private copy leaves no file behind"
        );
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_large_file_is_cloned_and_a_locked_one_leaves_nothing_behind() {
        let root = tempfile::tempdir().expect("root");
        let session = root.path().join("session");
        fs::create_dir(&session).expect("session");
        let path = root.path().join("large.bin");
        let len = super::MAX_COPIED_SOURCE_BYTES + 1;
        fs::write(&path, vec![b'a'; usize::try_from(len).expect("size")]).expect("file");
        let source = StableSource::open(&path, &session).expect("open");
        assert!(source.private);
        fs::write(&path, "short").expect("rewrite in place");
        let copy = session.join("document-1.kept");
        assert!(source.write_copy(&copy).expect("copy of a nameless clone"));
        assert_eq!(fs::metadata(&copy).expect("copy").len(), len);
        fs::remove_file(&copy).expect("remove");

        let chflags = |flag: &str| {
            let status = std::process::Command::new("/usr/bin/chflags")
                .arg(flag)
                .arg(&path)
                .status();
            assert!(status.expect("chflags").success());
        };
        chflags("uchg");
        let locked = StableSource::open(&path, &session);
        chflags("nouchg");
        assert_eq!(text(&locked.expect("open locked")), "short");
        assert_eq!(fs::read_dir(&session).expect("session").count(), 0);
    }

    #[test]
    fn a_source_read_directly_knows_when_it_was_rewritten() {
        let root = tempfile::tempdir().expect("root");
        let path = root.path().join("a.txt");
        fs::write(&path, "as opened").expect("file");
        let source = StableSource::open_direct(&path, false).expect("open");
        // Replacing the file leaves the opened bytes alone.
        fs::write(root.path().join("b.txt"), "other").expect("other");
        #[cfg(unix)]
        {
            let moved = root.path().join("moved.txt");
            fs::rename(&path, &moved).expect("move");
            fs::rename(root.path().join("b.txt"), &path).expect("replace");
            assert!(source.is_intact());
            fs::write(&moved, "rewritten bytes").expect("rewrite");
        }
        #[cfg(not(unix))]
        fs::write(&path, "rewritten bytes").expect("rewrite");
        assert!(!source.is_intact());
    }
}
