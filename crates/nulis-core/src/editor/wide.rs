//! UTF-16 files. The editor works on UTF-8, so a UTF-16 file is converted to
//! a private UTF-8 copy when it opens and back to UTF-16, byte order and
//! mark included, when it is saved. A file is converted only when that loses
//! nothing; any other file opens as the bytes it holds.

use nulis_document::PieceTable;
use nulis_large_file::ReadAt;
use serde::{Deserialize, Serialize};
use std::io::{self, BufWriter, Write};

/// Largest file converted on opening. A larger one opens as its bytes.
pub(super) const MAX_CONVERTED_BYTES: u64 = 256 * 1024 * 1024;
/// Largest file converted in memory for Find in Files.
pub(super) const MAX_SEARCHED_BYTES: u64 = 16 * 1024 * 1024;
const CHUNK_BYTES: usize = 256 * 1024;

/// How a file on disk stores text the editor holds as UTF-8.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum FileEncoding {
    Utf16Le,
    Utf16Be,
}

impl FileEncoding {
    /// Tells by the byte order mark at the start of a file.
    pub(super) fn detect(source: &dyn ReadAt) -> io::Result<Option<Self>> {
        let mut head = [0; 4];
        let mut filled = 0;
        while filled < head.len() {
            match source.read_at(filled as u64, &mut head[filled..])? {
                0 => break,
                read => filled += read,
            }
        }
        Ok(match &head[..filled] {
            // The mark of UTF-32, which starts with the same two bytes.
            [0xFF, 0xFE, 0, 0] => None,
            [0xFF, 0xFE, ..] => Some(Self::Utf16Le),
            [0xFE, 0xFF, ..] => Some(Self::Utf16Be),
            _ => None,
        })
    }

    fn unit(self, bytes: [u8; 2]) -> u16 {
        match self {
            Self::Utf16Le => u16::from_le_bytes(bytes),
            Self::Utf16Be => u16::from_be_bytes(bytes),
        }
    }

    fn bytes(self, unit: u16) -> [u8; 2] {
        match self {
            Self::Utf16Le => unit.to_le_bytes(),
            Self::Utf16Be => unit.to_be_bytes(),
        }
    }

    /// Writes the text after the byte order mark as UTF-8. Returns false when
    /// the file is not valid UTF-16, so converting it would change it.
    pub(super) fn to_utf8(self, source: &dyn ReadAt, output: &mut dyn Write) -> io::Result<bool> {
        let len = source.len();
        if !len.is_multiple_of(2) {
            return Ok(false);
        }
        let mut buffer = vec![0; CHUNK_BYTES];
        let mut text = String::with_capacity(CHUNK_BYTES);
        let mut high = None;
        let mut offset = 2;
        while offset < len {
            let wanted =
                usize::try_from(len - offset).map_or(CHUNK_BYTES, |left| left.min(CHUNK_BYTES));
            source.read_exact_at(offset, &mut buffer[..wanted])?;
            offset += wanted as u64;
            let units = buffer[..wanted]
                .as_chunks::<2>()
                .0
                .iter()
                .map(|pair| self.unit(*pair));
            text.clear();
            // A surrogate pair may lie across two chunks: its first half waits.
            let mut decoder = char::decode_utf16(high.take().into_iter().chain(units));
            while let Some(decoded) = decoder.next() {
                match decoded {
                    Ok(character) => text.push(character),
                    Err(error) if is_high(error.unpaired_surrogate()) && offset < len => {
                        if decoder.next().is_some() {
                            return Ok(false);
                        }
                        high = Some(error.unpaired_surrogate());
                    }
                    Err(_) => return Ok(false),
                }
            }
            output.write_all(text.as_bytes())?;
        }
        Ok(high.is_none())
    }

    /// Writes a document as UTF-16 with its byte order mark and returns how
    /// many bytes that took.
    pub(super) fn write(self, table: &PieceTable, output: &mut dyn Write) -> io::Result<u64> {
        let mut writer = Utf16Writer {
            encoding: self,
            output: BufWriter::with_capacity(CHUNK_BYTES, output),
            pending: Vec::new(),
            written: 0,
        };
        writer.put('\u{FEFF}')?;
        table.write_to(&mut writer)?;
        if !writer.pending.is_empty() {
            return Err(not_unicode());
        }
        writer.output.flush()?;
        Ok(writer.written)
    }
}

const fn is_high(unit: u16) -> bool {
    matches!(unit, 0xD800..=0xDBFF)
}

fn not_unicode() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "the document holds bytes that are not text and cannot be stored as UTF-16",
    )
}

/// Turns UTF-8 written in pieces of any size into UTF-16.
struct Utf16Writer<'a> {
    encoding: FileEncoding,
    output: BufWriter<&'a mut dyn Write>,
    /// The start of a character whose other bytes come with the next write.
    pending: Vec<u8>,
    written: u64,
}

impl Utf16Writer<'_> {
    fn put(&mut self, character: char) -> io::Result<()> {
        for unit in character.encode_utf16(&mut [0; 2]) {
            self.output.write_all(&self.encoding.bytes(*unit))?;
            self.written += 2;
        }
        Ok(())
    }
}

impl Write for Utf16Writer<'_> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let joined;
        let input = if self.pending.is_empty() {
            bytes
        } else {
            self.pending.extend_from_slice(bytes);
            joined = std::mem::take(&mut self.pending);
            &joined
        };
        let (text, rest) = match std::str::from_utf8(input) {
            Ok(text) => (text, &[][..]),
            Err(error) if error.error_len().is_none() => {
                let (valid, rest) = input.split_at(error.valid_up_to());
                (std::str::from_utf8(valid).map_err(|_| not_unicode())?, rest)
            }
            Err(_) => return Err(not_unicode()),
        };
        for character in text.chars() {
            self.put(character)?;
        }
        self.pending = rest.to_vec();
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        self.output.flush()
    }
}

#[cfg(test)]
mod tests {
    use super::super::{
        DocumentId, DocumentManager, EditorError, FileSearchScope, HexViewportRequest,
        ReplaceTarget, SearchOptions, Selection, TextEncoding,
    };
    use super::{FileEncoding, CHUNK_BYTES};
    use nulis_large_file::MemorySource;
    use std::{fs, path::Path, thread, time::Duration};

    const TEXT: &str = "Windows Registry Editor\r\nnama=\"Édy ꦤꦸꦭꦶꦱ੊\"\r\n😀 end\r\n";

    fn utf16(encoding: FileEncoding, text: &str) -> Vec<u8> {
        std::iter::once(0xFEFF)
            .chain(text.encode_utf16())
            .flat_map(|unit| encoding.bytes(unit))
            .collect()
    }

    fn text(manager: &DocumentManager, id: &DocumentId) -> String {
        manager.markdown_preview_source(id).expect("text").text
    }

    fn rewrite(path: &Path, bytes: &[u8]) {
        thread::sleep(Duration::from_millis(20));
        let temporary = path.with_extension("tmp");
        fs::write(&temporary, bytes).expect("write");
        fs::rename(&temporary, path).expect("replace");
    }

    /// Files of the session folder other than the recovery records.
    fn own_files(sessions: &Path) -> usize {
        fs::read_dir(sessions)
            .expect("folder")
            .filter(|entry| entry.as_ref().is_ok_and(|entry| entry.path().is_file()))
            .count()
    }

    #[test]
    fn a_utf16_file_is_read_edited_and_saved_in_its_own_encoding() {
        for (encoding, crlf_only) in [
            (FileEncoding::Utf16Le, false),
            (FileEncoding::Utf16Be, true),
        ] {
            let root = tempfile::tempdir().expect("root");
            let sessions = root.path().join("sessions");
            let path = root.path().join("export.reg");
            let original = if crlf_only { "a\r\nb\r\n" } else { TEXT };
            fs::write(&path, utf16(encoding, original)).expect("file");
            let manager = DocumentManager::new(sessions.clone());
            let opened = manager.open_file(&path).expect("open");
            let id = &opened.document_id;
            assert_eq!(opened.file_encoding, Some(encoding));
            assert_eq!(opened.encoding, TextEncoding::Utf8);
            assert!(!opened.dirty);
            assert_eq!(text(&manager, id), original);

            // Saved without a change, the file is the same to the byte.
            let saved = manager.save(id, opened.revision).expect("save");
            assert_eq!(fs::read(&path).expect("file"), utf16(encoding, original));
            // Edited, saved, edited and saved again; undo goes back past a save.
            let mut expected = original.to_owned();
            let mut document = saved;
            for typed in ["é", "😀"] {
                document = manager
                    .replace(id, document.revision, 0, 0, typed)
                    .expect("edit");
                assert!(document.dirty);
                expected.insert_str(0, typed);
                document = manager.save(id, document.revision).expect("save");
                assert!(!document.dirty);
                assert_eq!(document.file_encoding, Some(encoding));
                assert_eq!(fs::read(&path).expect("file"), utf16(encoding, &expected));
                assert_eq!(text(&manager, id), expected);
            }
            assert_eq!(manager.external_changes().expect("changes"), vec![]);
            manager.undo(id).expect("undo");
            let undone = manager.undo(id).expect("undo");
            assert_eq!(text(&manager, id), original);
            manager.save(id, undone.revision).expect("save");
            assert_eq!(fs::read(&path).expect("file"), utf16(encoding, original));

            // Save As keeps the encoding too, and closing leaves nothing behind.
            let copy = root.path().join("copy.txt");
            let revision = manager.summary(id).expect("summary").revision;
            manager.save_as(id, revision, &copy).expect("save as");
            assert_eq!(fs::read(&copy).expect("copy"), utf16(encoding, original));
            manager.close_document(id, false).expect("close");
            assert_eq!(own_files(&sessions), 0);
        }
    }

    #[test]
    fn characters_across_chunk_borders_survive_both_ways() {
        // One unit before the border, a pair on it, for every width of UTF-8.
        for lead in 0..4 {
            let long = format!("{}{}", "x".repeat(lead), "😀é€".repeat(CHUNK_BYTES / 4));
            let root = tempfile::tempdir().expect("root");
            let path = root.path().join("long.txt");
            let bytes = utf16(FileEncoding::Utf16Le, &long);
            fs::write(&path, &bytes).expect("file");
            let mut converted = Vec::new();
            assert!(FileEncoding::Utf16Le
                .to_utf8(&MemorySource::new(bytes.clone()), &mut converted)
                .expect("convert"));
            assert!(converted == long.as_bytes());
            let manager = DocumentManager::new(root.path().join("sessions"));
            let opened = manager.open_file(&path).expect("open");
            manager
                .save(&opened.document_id, opened.revision)
                .expect("save");
            assert!(fs::read(&path).expect("file") == bytes);
        }
    }

    #[test]
    fn a_file_that_would_not_survive_opens_and_saves_as_its_bytes() {
        let lone_high = [0xFF, 0xFE, b'a', 0, 0x3D, 0xD8];
        let lone_low = [0xFE, 0xFF, 0xDE, 0x00, 0, b'a'];
        let high_then_letter = [0xFF, 0xFE, 0x3D, 0xD8, b'a', 0];
        let odd = [0xFF, 0xFE, b'a', 0, b'b'];
        let utf32 = [0xFF, 0xFE, 0, 0, b'a', 0, 0, 0];
        for bytes in [
            &lone_high[..],
            &lone_low,
            &high_then_letter,
            &odd,
            &utf32,
            &[0xFF],
        ] {
            let root = tempfile::tempdir().expect("root");
            let path = root.path().join("file.bin");
            fs::write(&path, bytes).expect("file");
            let manager = DocumentManager::new(root.path().join("sessions"));
            let opened = manager.open_file(&path).expect("open");
            assert_eq!(opened.file_encoding, None, "{bytes:?}");
            assert_eq!(opened.byte_len, bytes.len() as u64);
            let saved = manager
                .save(&opened.document_id, opened.revision)
                .expect("save");
            assert_eq!(fs::read(&path).expect("file"), bytes);
            assert_eq!(saved.file_encoding, None);
        }
        // Repaired in the editor, it still saves as the bytes it shows.
        let root = tempfile::tempdir().expect("root");
        let path = root.path().join("odd.txt");
        fs::write(&path, odd).expect("file");
        let manager = DocumentManager::new(root.path().join("sessions"));
        let opened = manager.open_file(&path).expect("open");
        let shorter = manager
            .replace(&opened.document_id, 0, 4, 5, "")
            .expect("edit");
        let saved = manager
            .save(&opened.document_id, shorter.revision)
            .expect("save");
        assert_eq!(saved.file_encoding, None);
        assert_eq!(saved.byte_len, 4);
        assert_eq!(fs::read(&path).expect("file"), &odd[..4]);
    }

    #[test]
    fn an_empty_file_with_only_a_mark_keeps_it() {
        let root = tempfile::tempdir().expect("root");
        let path = root.path().join("empty.txt");
        fs::write(&path, [0xFF, 0xFE]).expect("file");
        let manager = DocumentManager::new(root.path().join("sessions"));
        let opened = manager.open_file(&path).expect("open");
        assert_eq!(
            (opened.byte_len, opened.file_encoding),
            (0, Some(FileEncoding::Utf16Le))
        );
        let edited = manager
            .insert_text(&opened.document_id, opened.revision, "hai", false)
            .expect("type");
        manager
            .save(&opened.document_id, edited.revision)
            .expect("save");
        assert_eq!(
            fs::read(&path).expect("file"),
            utf16(FileEncoding::Utf16Le, "hai")
        );
    }

    #[test]
    fn unsaved_edits_are_recovered_and_saved_as_utf16() {
        let root = tempfile::tempdir().expect("root");
        let sessions = root.path().join("sessions");
        let path = root.path().join("notes.txt");
        fs::write(&path, utf16(FileEncoding::Utf16Be, TEXT)).expect("file");
        {
            let manager = DocumentManager::new(sessions.clone());
            let opened = manager.open_file(&path).expect("open");
            manager
                .replace(&opened.document_id, opened.revision, 0, 0, "é")
                .expect("edit");
            manager.checkpoint_unsaved();
        }
        let manager = DocumentManager::new(sessions.clone());
        let candidate = manager.recovery_candidates().expect("list").remove(0);
        assert!(!candidate.source_changed);
        let restored = manager
            .restore_recovery(&candidate.recovery_id)
            .expect("restore");
        assert_eq!(restored.file_encoding, Some(FileEncoding::Utf16Be));
        assert_eq!(text(&manager, &restored.document_id), format!("é{TEXT}"));
        assert_eq!(manager.external_changes().expect("changes"), vec![]);
        manager
            .save(&restored.document_id, restored.revision)
            .expect("save");
        assert_eq!(
            fs::read(&path).expect("file"),
            utf16(FileEncoding::Utf16Be, &format!("é{TEXT}"))
        );
        manager
            .close_document(&restored.document_id, false)
            .expect("close");
        assert_eq!(own_files(&sessions), 0);
    }

    #[test]
    fn a_reload_follows_the_files_encoding() {
        let root = tempfile::tempdir().expect("root");
        let sessions = root.path().join("sessions");
        let path = root.path().join("notes.txt");
        fs::write(&path, "plain").expect("file");
        let manager = DocumentManager::new(sessions.clone());
        let id = manager.open_file(&path).expect("open").document_id;
        manager
            .set_encoding(&id, TextEncoding::Windows1252)
            .expect("encoding");

        rewrite(&path, &utf16(FileEncoding::Utf16Le, "lebar é"));
        let wide = manager.reload(&id, false).expect("reload");
        assert_eq!(wide.file_encoding, Some(FileEncoding::Utf16Le));
        assert_eq!(wide.encoding, TextEncoding::Utf8);
        assert_eq!(text(&manager, &id), "lebar é");

        rewrite(&path, "narrow é".as_bytes());
        // Saving over the change is refused, and keeping the text here works.
        let edited = manager
            .insert_text(&id, wide.revision, "my ", false)
            .expect("edit");
        assert!(manager.save(&id, edited.revision).is_err());
        assert_eq!(fs::read(&path).expect("file"), "narrow é".as_bytes());
        let narrow = manager.reload(&id, true).expect("reload");
        assert_eq!(narrow.file_encoding, None);
        assert_eq!(text(&manager, &id), "narrow é");
        manager.close_document(&id, false).expect("close");
        assert_eq!(own_files(&sessions), 0);
    }

    #[test]
    fn keeping_the_text_here_writes_it_back_as_utf16() {
        let root = tempfile::tempdir().expect("root");
        let sessions = root.path().join("sessions");
        let path = root.path().join("notes.txt");
        fs::write(&path, utf16(FileEncoding::Utf16Le, "mine é")).expect("file");
        let manager = DocumentManager::new(sessions.clone());
        let id = manager.open_file(&path).expect("open").document_id;
        rewrite(&path, b"theirs");
        let kept = manager.keep_external_version(&id).expect("keep");
        assert!(kept.dirty);
        manager.save(&id, kept.revision).expect("save");
        assert_eq!(
            fs::read(&path).expect("file"),
            utf16(FileEncoding::Utf16Le, "mine é")
        );
        manager.close_document(&id, false).expect("close");
        assert_eq!(own_files(&sessions), 0);
    }

    #[test]
    fn xml_that_declares_utf16_is_valid_and_has_a_tree() {
        let root = tempfile::tempdir().expect("root");
        let path = root.path().join("data.xml");
        let xml = "<?xml version=\"1.0\" encoding=\"UTF-16\"?>\r\n<a><b>é</b></a>\r\n";
        fs::write(&path, utf16(FileEncoding::Utf16Le, xml)).expect("file");
        let manager = DocumentManager::new(root.path().join("sessions"));
        let id = manager.open_file(&path).expect("open").document_id;
        let report = manager.validate_document(&id).expect("validate");
        assert!(report.valid, "{report:?}");
        let state = manager.structure_state(&id).expect("tree");
        assert!(state.available, "{state:?}");
    }

    #[test]
    fn views_of_the_files_bytes_are_refused() {
        let root = tempfile::tempdir().expect("root");
        let path = root.path().join("notes.txt");
        fs::write(&path, utf16(FileEncoding::Utf16Le, "abc")).expect("file");
        let manager = DocumentManager::new(root.path().join("sessions"));
        let opened = manager.open_file(&path).expect("open");
        let id = opened.document_id;
        assert_eq!(
            manager.set_encoding(&id, TextEncoding::Windows1252),
            Err(EditorError::ConvertedEncoding)
        );
        manager.set_encoding(&id, TextEncoding::Utf8).expect("same");
        let request = HexViewportRequest {
            document_id: id.clone(),
            start_byte: 0,
            bytes_per_row: 16,
            max_bytes: 256,
        };
        assert_eq!(
            manager.hex_viewport(&request),
            Err(EditorError::ConvertedEncoding)
        );
        assert_eq!(
            manager.replace_hex_bytes(&id, opened.revision, "FF", false),
            Err(EditorError::ConvertedEncoding)
        );
        assert_eq!(text(&manager, &id), "abc");
    }

    #[test]
    fn find_and_replace_in_files_read_utf16() {
        let root = tempfile::tempdir().expect("root");
        let folder = root.path().join("files");
        fs::create_dir(&folder).expect("folder");
        let path = folder.join("wide.txt");
        fs::write(
            &path,
            utf16(FileEncoding::Utf16Le, "é one\r\ntwo é one\r\n"),
        )
        .expect("file");
        let manager = DocumentManager::new(root.path().join("sessions"));
        let options = SearchOptions::default();
        let found = manager
            .find_in_files(&folder, "one", options, &FileSearchScope::default(), 10)
            .expect("find");
        assert_eq!(found.matches.len(), 2);
        assert_eq!(found.matches[1].line_text, "two é one");
        // The place is the one the open document has.
        let opened = manager.open_file(&path).expect("open");
        manager
            .set_selections(
                &opened.document_id,
                vec![Selection {
                    anchor_byte: found.matches[1].start_byte,
                    active_byte: found.matches[1].end_byte,
                }],
            )
            .expect("select");
        assert_eq!(
            manager
                .selection_text(&opened.document_id)
                .expect("text")
                .text,
            "one"
        );
        manager
            .close_document(&opened.document_id, false)
            .expect("close");

        let preview = manager
            .preview_replace_in_files(&folder, "one", options, &FileSearchScope::default())
            .expect("preview");
        let targets = preview
            .files
            .iter()
            .map(|file| ReplaceTarget {
                path: file.path.clone(),
                stamp: file.stamp.clone(),
            })
            .collect::<Vec<_>>();
        manager
            .replace_in_files(&targets, "one", "1", options)
            .expect("replace");
        assert_eq!(
            fs::read(&path).expect("file"),
            utf16(FileEncoding::Utf16Le, "é 1\r\ntwo é 1\r\n")
        );
    }
}
