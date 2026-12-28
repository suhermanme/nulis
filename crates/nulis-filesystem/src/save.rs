use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File, Metadata},
    io::{self, Write},
    path::{Path, PathBuf},
    time::SystemTime,
};
use tempfile::{Builder, NamedTempFile};
use thiserror::Error;

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileFingerprint {
    pub len: u64,
    pub modified: Option<SystemTime>,
    #[cfg(unix)]
    device: u64,
    #[cfg(unix)]
    inode: u64,
}

impl FileFingerprint {
    fn from_metadata(metadata: &Metadata) -> Self {
        #[cfg(unix)]
        use std::os::unix::fs::MetadataExt;
        Self {
            len: metadata.len(),
            modified: metadata.modified().ok(),
            #[cfg(unix)]
            device: metadata.dev(),
            #[cfg(unix)]
            inode: metadata.ino(),
        }
    }
}

/// Captures cheap identity/change metadata without reading file contents.
///
/// # Errors
/// Returns an I/O error other than a missing path.
pub fn fingerprint(path: &Path) -> io::Result<Option<FileFingerprint>> {
    match fs::metadata(path) {
        Ok(metadata) => Ok(Some(FileFingerprint::from_metadata(&metadata))),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

/// Writes a same-directory temporary file, validates and syncs it, checks that
/// the destination has not changed, and atomically replaces it where supported.
/// A symbolic link is followed: the file it points to is replaced, not the link.
/// Extended attributes (such as Finder tags) are kept. A file with other hard
/// links is rewritten in place once the new content is safely on disk beside
/// it, because replacing it would leave the other names with the old content.
///
/// # Errors
/// Returns without replacing the destination if writing, validation, syncing,
/// concurrent-change detection, or platform replacement fails.
pub fn save_atomic<F>(
    destination: &Path,
    expected: Option<&FileFingerprint>,
    writer: F,
) -> Result<FileFingerprint, SaveError>
where
    F: FnOnce(&mut File) -> io::Result<u64>,
{
    let resolved = resolve_link(destination)?;
    let destination = resolved.as_path();
    let before = fingerprint(destination)?;
    if before.as_ref() != expected {
        return Err(SaveError::ConcurrentModification);
    }
    let parent = destination
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let destination_name = destination
        .file_name()
        .and_then(std::ffi::OsStr::to_str)
        .unwrap_or("document");
    let prefix = format!(".{destination_name}.nulis-save-");
    let mut temporary = Builder::new()
        .prefix(&prefix)
        .suffix(".tmp")
        .tempfile_in(parent)?;
    if before.is_some() {
        // Before the permissions: attributes cannot be set on a read-only file.
        copy_attributes(destination, temporary.as_file());
        temporary
            .as_file()
            .set_permissions(fs::metadata(destination)?.permissions())?;
    }

    let expected_len = writer(temporary.as_file_mut())?;
    temporary.as_file_mut().flush()?;
    temporary.as_file().sync_all()?;
    let actual_len = temporary.as_file().metadata()?.len();
    if actual_len != expected_len {
        return Err(SaveError::LengthMismatch {
            expected: expected_len,
            actual: actual_len,
        });
    }
    if fingerprint(destination)?.as_ref() != expected {
        return Err(SaveError::ConcurrentModification);
    }

    let persisted = if before.is_some() {
        if let Some(linked) = open_hard_linked(destination)? {
            return rewrite_in_place(temporary, linked, destination);
        }
        replace_destination(temporary, destination)?
    } else {
        temporary
            .persist_noclobber(destination)
            .map_err(|error| SaveError::Io(error.error))?
    };
    // The new content is synced and in place: a folder that cannot be synced
    // (one that may not be listed, some network disks) is not a failed save.
    let _ = persisted.sync_all();
    let _ = sync_directory(parent);
    fingerprint(destination)?.ok_or(SaveError::ReplacementMissing)
}

/// Copies extended attributes. One that cannot be read or set (the system
/// protects some, and some file systems have none) does not stop a save.
#[cfg(any(target_os = "macos", target_os = "linux"))]
fn copy_attributes(source: &Path, destination: &File) {
    use rustix::fs::{fgetxattr, flistxattr, fsetxattr, XattrFlags};
    let Ok(source) = File::open(source) else {
        return;
    };
    let mut names = Vec::new();
    if !read_attribute(&mut names, |buffer| flistxattr(&source, buffer)) {
        return;
    }
    let mut value = Vec::new();
    for name in names
        .split(|&byte| byte == 0)
        .filter(|name| !name.is_empty())
    {
        if read_attribute(&mut value, |buffer| fgetxattr(&source, name, buffer)) {
            let _ = fsetxattr(destination, name, &value, XattrFlags::empty());
        }
    }
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
fn copy_attributes(_source: &Path, _destination: &File) {}

/// Reads into a buffer that grows until the attribute fits.
#[cfg(any(target_os = "macos", target_os = "linux"))]
fn read_attribute(
    buffer: &mut Vec<u8>,
    read: impl Fn(&mut [u8]) -> rustix::io::Result<usize>,
) -> bool {
    const LARGEST: usize = 64 * 1024 * 1024;
    let mut size = 4096;
    while size <= LARGEST {
        buffer.resize(size, 0);
        match read(buffer.as_mut_slice()) {
            // A full buffer may have been cut short.
            Ok(len) if len < size => {
                buffer.truncate(len);
                return true;
            }
            Ok(_) | Err(rustix::io::Errno::RANGE) => size *= 4,
            Err(_) => return false,
        }
    }
    false
}

/// Whether saving to `path` rewrites the file in place because it has other
/// hard links.
#[must_use]
pub fn is_rewritten_in_place(path: &Path) -> bool {
    open_hard_linked(path).is_ok_and(|linked| linked.is_some())
}

/// The file, open for writing, when it has more than one name. One that may
/// not be written is replaced like any other, as before.
#[cfg(unix)]
fn open_hard_linked(path: &Path) -> io::Result<Option<File>> {
    use std::os::unix::fs::MetadataExt as _;
    if fs::metadata(path)?.nlink() < 2 {
        return Ok(None);
    }
    match fs::OpenOptions::new().write(true).open(path) {
        Ok(file) => Ok(Some(file)),
        Err(error) if error.kind() == io::ErrorKind::PermissionDenied => Ok(None),
        Err(error) => Err(error),
    }
}

/// Rust's standard library does not report hard links on Windows.
#[cfg(not(unix))]
#[allow(clippy::unnecessary_wraps)]
fn open_hard_linked(_path: &Path) -> io::Result<Option<File>> {
    Ok(None)
}

/// Copies the finished temporary file over `linked`, keeping its other names.
/// If that fails half way, the temporary file stays and the error names it.
fn rewrite_in_place(
    temporary: NamedTempFile,
    mut linked: File,
    destination: &Path,
) -> Result<FileFingerprint, SaveError> {
    let mut finished = temporary.reopen()?;
    let copied = io::copy(&mut finished, &mut linked)
        .and_then(|len| linked.set_len(len))
        .and_then(|()| linked.sync_all());
    match copied {
        Ok(()) => fingerprint(destination)?.ok_or(SaveError::ReplacementMissing),
        Err(error) => {
            let (_, kept) = temporary.keep().map_err(|error| error.error)?;
            Err(SaveError::Interrupted { error, kept })
        }
    }
}

/// The file a symbolic link leads to, or the path itself when it is not one.
fn resolve_link(path: &Path) -> io::Result<PathBuf> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_symlink() => match fs::canonicalize(path) {
            // The link's file is gone: create it where the link points.
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                let target = fs::read_link(path)?;
                Ok(path.parent().unwrap_or(Path::new("")).join(target))
            }
            resolved => resolved,
        },
        _ => Ok(path.to_path_buf()),
    }
}

/// Atomically replaces `destination` with the finished temporary file.
#[cfg(unix)]
fn replace_destination(temporary: NamedTempFile, destination: &Path) -> io::Result<File> {
    temporary.persist(destination).map_err(|error| error.error)
}

/// Atomically replaces `destination` with the finished temporary file.
///
/// The editor keeps the file it is saving open for reading, and on Windows a
/// plain `MoveFileExW` replacement of an open file is refused with "access is
/// denied". `std::fs::rename` asks for POSIX rename semantics, which replace
/// the name while existing readers keep the old content until they close.
#[cfg(windows)]
fn replace_destination(temporary: NamedTempFile, destination: &Path) -> io::Result<File> {
    let (file, path) = temporary.keep().map_err(|error| error.error)?;
    match fs::rename(&path, destination) {
        Ok(()) => Ok(file),
        Err(error) => {
            let _ = fs::remove_file(&path);
            Err(error)
        }
    }
}

#[cfg(unix)]
fn sync_directory(path: &Path) -> io::Result<()> {
    File::open(path)?.sync_all()
}

#[cfg(windows)]
// The signature matches the Unix implementation, which can fail.
#[allow(clippy::unnecessary_wraps)]
fn sync_directory(_path: &Path) -> io::Result<()> {
    Ok(())
}

#[derive(Debug, Error)]
pub enum SaveError {
    #[error("the destination changed since it was opened")]
    ConcurrentModification,
    #[error("writer reported {expected} bytes but temporary output contains {actual}")]
    LengthMismatch { expected: u64, actual: u64 },
    #[error("the file was only partly written ({error}); all of its new content is in {}", kept.display())]
    Interrupted { error: io::Error, kept: PathBuf },
    #[error("destination is missing after replacement")]
    ReplacementMissing,
    #[error(transparent)]
    Io(#[from] io::Error),
}

#[cfg(test)]
mod tests {
    use super::{fingerprint, save_atomic, SaveError};
    use nulis_document::PieceTable;
    use std::{
        fs, io,
        path::{Path, PathBuf},
    };

    fn fixture(name: &str) -> PathBuf {
        let directory =
            std::env::temp_dir().join(format!("nulis-save-test-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&directory);
        fs::create_dir(&directory).expect("fixture directory");
        directory
    }

    fn assert_no_temporary_files(directory: &Path) {
        let leftovers = fs::read_dir(directory)
            .expect("read directory")
            .filter_map(Result::ok)
            .filter(|entry| entry.file_name().to_string_lossy().contains(".nulis-save-"))
            .count();
        assert_eq!(leftovers, 0);
    }

    #[test]
    fn interrupted_write_preserves_original_and_cleans_temporary_file() {
        let directory = fixture("interrupted");
        let path = directory.join("data.txt");
        fs::write(&path, b"original").expect("original");
        let expected = fingerprint(&path).expect("fingerprint").expect("exists");
        let result = save_atomic(&path, Some(&expected), |file| {
            use std::io::Write as _;
            file.write_all(b"partial")?;
            Err(io::Error::other("simulated interruption"))
        });
        assert!(matches!(result, Err(SaveError::Io(_))));
        assert_eq!(fs::read(&path).expect("read"), b"original");
        assert_no_temporary_files(&directory);
        fs::remove_dir_all(directory).expect("cleanup");
    }

    #[test]
    fn concurrent_change_is_rejected_without_overwrite() {
        let directory = fixture("concurrent");
        let path = directory.join("data.txt");
        fs::write(&path, b"first").expect("original");
        let expected = fingerprint(&path).expect("fingerprint").expect("exists");
        fs::write(&path, b"external change with another length").expect("external edit");
        let result = save_atomic(&path, Some(&expected), |file| {
            use std::io::Write as _;
            file.write_all(b"ours")?;
            Ok(4)
        });
        assert!(matches!(result, Err(SaveError::ConcurrentModification)));
        assert_eq!(
            fs::read(&path).expect("read"),
            b"external change with another length"
        );
        assert_no_temporary_files(&directory);
        fs::remove_dir_all(directory).expect("cleanup");
    }

    #[test]
    fn successful_save_replaces_complete_output() {
        let directory = fixture("success");
        let path = directory.join("data.txt");
        fs::write(&path, b"old").expect("original");
        let expected = fingerprint(&path).expect("fingerprint").expect("exists");
        let saved = save_atomic(&path, Some(&expected), |file| {
            use std::io::Write as _;
            file.write_all(b"new contents")?;
            Ok(12)
        })
        .expect("save");
        assert_eq!(saved.len, 12);
        assert_eq!(fs::read(&path).expect("read"), b"new contents");
        assert_no_temporary_files(&directory);
        fs::remove_dir_all(directory).expect("cleanup");
    }

    #[test]
    fn piece_table_streams_directly_into_safe_save() {
        let directory = fixture("piece-table");
        let path = directory.join("data.txt");
        fs::write(&path, b"0123456789").expect("original");
        let expected = fingerprint(&path).expect("fingerprint").expect("exists");
        let mut table = PieceTable::from_bytes(b"0123456789".to_vec());
        table.replace(3, 4, b"Nulis").expect("edit");
        save_atomic(&path, Some(&expected), |file| table.write_to(file)).expect("save");
        assert_eq!(fs::read(&path).expect("read"), b"012Nulis789");
        fs::remove_dir_all(directory).expect("cleanup");
    }

    #[cfg(unix)]
    #[test]
    fn saving_through_a_symbolic_link_keeps_the_link() {
        use std::os::unix::fs::symlink;
        let directory = fixture("symlink");
        fs::create_dir(directory.join("real")).expect("folder");
        let real = directory.join("real/data.txt");
        let link = directory.join("link.txt");
        fs::write(&real, b"old").expect("original");
        symlink("real/data.txt", &link).expect("link");
        for text in ["first save", "second save"] {
            let expected = fingerprint(&link).expect("fingerprint");
            save_atomic(&link, expected.as_ref(), |file| {
                use std::io::Write as _;
                file.write_all(text.as_bytes())?;
                Ok(text.len() as u64)
            })
            .expect("save");
            assert!(fs::symlink_metadata(&link).expect("link").is_symlink());
            assert_eq!(fs::read_to_string(&real).expect("real file"), text);
            // A link whose file was removed creates it again.
            fs::remove_file(&real).expect("remove");
        }
        assert_no_temporary_files(&directory.join("real"));
        fs::remove_dir_all(directory).expect("cleanup");
    }

    #[cfg(unix)]
    fn save_text(path: &Path, text: &str) {
        let expected = fingerprint(path).expect("fingerprint");
        save_atomic(path, expected.as_ref(), |file| {
            use std::io::Write as _;
            file.write_all(text.as_bytes())?;
            Ok(text.len() as u64)
        })
        .expect("save");
    }

    #[cfg(unix)]
    #[test]
    fn a_folder_that_cannot_be_listed_does_not_fail_a_finished_save() {
        use std::os::unix::fs::PermissionsExt as _;
        let root = tempfile::tempdir().expect("root");
        let folder = root.path().join("drop box");
        fs::create_dir(&folder).expect("folder");
        let path = folder.join("a.txt");
        fs::write(&path, "old").expect("file");
        let before = fingerprint(&path).expect("fingerprint");
        // Files can be written here, but the folder cannot be opened to sync it.
        let mode = |mode| fs::set_permissions(&folder, fs::Permissions::from_mode(mode));
        mode(0o300).expect("restrict");
        let saved = save_atomic(&path, before.as_ref(), |file| {
            io::Write::write_all(file, b"new")?;
            Ok(3)
        });
        mode(0o700).expect("restore");
        saved.expect("saved");
        assert_eq!(fs::read(&path).expect("read"), b"new");
    }

    #[cfg(any(target_os = "macos", target_os = "linux"))]
    #[test]
    fn saving_keeps_extended_attributes() {
        use rustix::fs::{getxattr, setxattr, XattrFlags};
        use std::os::unix::fs::PermissionsExt as _;
        let directory = fixture("attributes");
        let path = directory.join("tagged.txt");
        fs::write(&path, "old").expect("file");
        let long = vec![b'x'; 9000];
        let attributes: [(&str, &[u8]); 3] = [
            ("user.nulis.tag", b"red"),
            ("user.nulis.empty", b""),
            (
                "user.nulis.long",
                if cfg!(target_os = "macos") {
                    &long
                } else {
                    b"short"
                },
            ),
        ];
        for (name, value) in attributes {
            if setxattr(&path, name, value, XattrFlags::empty()).is_err() {
                // This file system has no user attributes, so none can be lost.
                fs::remove_dir_all(directory).expect("cleanup");
                return;
            }
        }
        fs::set_permissions(&path, fs::Permissions::from_mode(0o444)).expect("read-only");
        save_text(&path, "new");
        assert_eq!(fs::read_to_string(&path).expect("saved"), "new");
        for (name, value) in attributes {
            let mut buffer = vec![0; 10_000];
            let len = getxattr(&path, name, buffer.as_mut_slice()).expect(name);
            assert_eq!(&buffer[..len], value, "{name}");
        }
        assert_eq!(
            fs::metadata(&path).expect("metadata").permissions().mode() & 0o777,
            0o444
        );
        fs::remove_dir_all(directory).expect("cleanup");
    }

    #[cfg(unix)]
    #[test]
    fn saving_a_hard_linked_file_changes_every_name() {
        let directory = fixture("hard-link");
        let path = directory.join("one.txt");
        let other = directory.join("two.txt");
        fs::write(&path, "a longer old text").expect("file");
        fs::hard_link(&path, &other).expect("link");
        for text in ["short", "longer than it was before this save"] {
            save_text(&path, text);
            assert_eq!(fs::read_to_string(&path).expect("saved"), text);
            assert_eq!(fs::read_to_string(&other).expect("other name"), text);
        }
        assert_no_temporary_files(&directory);
        fs::remove_dir_all(directory).expect("cleanup");
    }

    #[test]
    fn new_file_save_does_not_require_a_preexisting_destination() {
        let directory = fixture("new-file");
        let path = directory.join("data.txt");
        let saved = save_atomic(&path, None, |file| {
            use std::io::Write as _;
            file.write_all(b"created")?;
            Ok(7)
        })
        .expect("save");
        assert_eq!(saved.len, 7);
        assert_eq!(fs::read(&path).expect("read"), b"created");
        assert_no_temporary_files(&directory);
        fs::remove_dir_all(directory).expect("cleanup");
    }
}
