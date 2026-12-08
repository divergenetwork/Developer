//! A directory as one archive, cut into chunks, and back.
//!
//! A persisted directory is kept as a tar archive, compressed with
//! zstd, in pieces of a few megabytes: [`pack`] writes one, and
//! [`unpack`] puts it back. Nothing here knows where the pieces go:
//! each is handed to a function as it is made, and asked of one as it
//! is needed, so a directory of any size passes through in the memory
//! of one piece.
//!
//! No part of this is asynchronous. It is run on a thread of its own,
//! and tested as it is.

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use tar::{Builder, EntryType, Header, HeaderMode};

/// How large a piece of an archive is, where its caller does not say:
/// four megabytes.
pub const CHUNK: usize = 4 * 1024 * 1024;

/// How hard the archive is compressed: zstd's own default, which is
/// fast and still a few times smaller for source and for build output.
const LEVEL: i32 = 3;

/// The name every entry of an archive is under: the directory itself
/// is `d`, and what is in it `d/…`. So the directory's own mode and
/// owner are an entry like any other.
const ROOT: &str = "d";

/// A writer that cuts what is written to it into pieces of one size,
/// and hands each to `sink` as it is filled. The last piece is
/// whatever is left, handed over by [`finish`](Self::finish).
pub struct Chunks<S: FnMut(Vec<u8>) -> io::Result<()>> {
    sink: S,
    size: usize,
    held: Vec<u8>,
    bytes: u64,
    chunks: u32,
}

impl<S: FnMut(Vec<u8>) -> io::Result<()>> Chunks<S> {
    /// A writer of pieces of `size` bytes, `size` at least one.
    pub fn new(size: usize, sink: S) -> Self {
        Chunks { sink, size: size.max(1), held: Vec::new(), bytes: 0, chunks: 0 }
    }

    /// Hand one piece over.
    fn emit(&mut self, chunk: Vec<u8>) -> io::Result<()> {
        self.bytes += chunk.len() as u64;
        self.chunks += 1;
        (self.sink)(chunk)
    }

    /// Hand over what is left, and answer how many bytes were written
    /// in all, in how many pieces.
    pub fn finish(mut self) -> io::Result<(u64, u32)> {
        if !self.held.is_empty() {
            let last = std::mem::take(&mut self.held);
            self.emit(last)?;
        }
        Ok((self.bytes, self.chunks))
    }
}

impl<S: FnMut(Vec<u8>) -> io::Result<()>> Write for Chunks<S> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.held.extend_from_slice(bytes);
        while self.held.len() >= self.size {
            let rest = self.held.split_off(self.size);
            let chunk = std::mem::replace(&mut self.held, rest);
            self.emit(chunk)?;
        }
        Ok(bytes.len())
    }

    /// Nothing: a piece is handed over when it is full, or at the
    /// finish, and never for being flushed.
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// A reader over pieces, each asked of `source` as the one before it
/// runs out. `expected` is how many bytes there are in all: a source
/// that ends before them has lost a piece, and that is an error, not
/// an end.
pub struct Joined<S: FnMut() -> io::Result<Option<Vec<u8>>>> {
    source: S,
    current: Vec<u8>,
    at: usize,
    read: u64,
    expected: u64,
}

impl<S: FnMut() -> io::Result<Option<Vec<u8>>>> Joined<S> {
    /// A reader of `expected` bytes, in pieces.
    pub fn new(expected: u64, source: S) -> Self {
        Joined { source, current: Vec::new(), at: 0, read: 0, expected }
    }
}

impl<S: FnMut() -> io::Result<Option<Vec<u8>>>> Read for Joined<S> {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        while self.at == self.current.len() {
            match (self.source)()? {
                Some(chunk) => {
                    self.current = chunk;
                    self.at = 0;
                }
                None if self.read < self.expected => return Err(io::Error::new(io::ErrorKind::UnexpectedEof, format!("the archive ends after {} of its {} bytes", self.read, self.expected))),
                None => return Ok(0),
            }
        }
        let taken = into.len().min(self.current.len() - self.at);
        into[..taken].copy_from_slice(&self.current[self.at..self.at + taken]);
        self.at += taken;
        self.read += taken as u64;
        Ok(taken)
    }
}

/// What a directory packed came to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Packed {
    /// How many files and links are in the archive. Directories are
    /// not counted.
    pub files: u64,
    /// How many bytes the files hold.
    pub bytes: u64,
    /// How many things were left out: sockets, pipes and devices,
    /// which are no part of what a directory keeps.
    pub skipped: u64,
    /// How many bytes the archive is, compressed.
    pub stored_bytes: u64,
    /// How many pieces it is in.
    pub chunks: u32,
}

/// A file read as exactly `left` bytes, whatever has become of it
/// since its size was taken: one that has grown is cut there, and one
/// that has shrunk is filled with zeros. The archive's header has said
/// `left` already, and what follows it must be that long.
struct Exact {
    file: File,
    left: u64,
    ended: bool,
}

impl Read for Exact {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        if self.left == 0 || into.is_empty() {
            return Ok(0);
        }
        let most = into.len().min(usize::try_from(self.left).unwrap_or(usize::MAX));
        let read = if self.ended { 0 } else { self.file.read(&mut into[..most])? };
        let taken = if read == 0 {
            self.ended = true;
            into[..most].fill(0);
            most
        } else {
            read
        };
        self.left -= taken as u64;
        Ok(taken)
    }
}

/// The device and the inode of a file, where there are such things:
/// what tells two names of one file from two files.
#[cfg(unix)]
fn identity(metadata: &fs::Metadata) -> Option<(u64, u64, u64)> {
    use std::os::unix::fs::MetadataExt as _;
    Some((metadata.dev(), metadata.ino(), metadata.nlink()))
}

#[cfg(not(unix))]
fn identity(_metadata: &fs::Metadata) -> Option<(u64, u64, u64)> {
    None
}

/// Pack the directory `root` into an archive, in pieces of `chunk`
/// bytes, each handed to `sink`. The rules:
///
/// 1. **Everything beneath `root` is in it, and `root` itself**, with
///    each one's mode, owner and time of last change.
/// 2. **A link is kept as a link**, and never followed: what it points
///    at is in the archive only where it is beneath `root` too.
/// 3. **A file with two names is kept once**, and the second name is a
///    link to the first.
/// 4. **A socket, a pipe and a device are left out**, and counted.
/// 5. **A directory on another filesystem is not gone into.** It is
///    kept, empty: what is mounted there is not the directory's.
/// 6. **What is gone by the time it is read is left out**: a directory
///    in use loses files while it is walked.
/// 7. **Names are in order**, so the same directory packs the same way.
pub fn pack(root: &Path, chunk: usize, sink: impl FnMut(Vec<u8>) -> io::Result<()>) -> Result<Packed, String> {
    let failed = |what: &str, path: &Path, error: io::Error| format!("{what} {} failed: {error}", path.display());
    let top = fs::symlink_metadata(root).map_err(|error| failed("reading", root, error))?;
    if !top.is_dir() {
        return Err(format!("{} is not a directory", root.display()));
    }
    let device = identity(&top).map(|(device, _, _)| device);
    let encoder = zstd::stream::write::Encoder::new(Chunks::new(chunk, sink), LEVEL).and_then(|mut encoder| encoder.include_checksum(true).map(|()| encoder)).map_err(|error| format!("the archive could not be begun: {error}"))?;
    let mut builder = Builder::new(encoder);
    builder.mode(HeaderMode::Complete);
    builder.follow_symlinks(false);
    let (mut files, mut bytes, mut skipped) = (0u64, 0u64, 0u64);
    // A file's first name in the archive, by what file it is: rule 3.
    let mut named: HashMap<(u64, u64), PathBuf> = HashMap::new();
    // Each still to write: where it is, and its name in the archive.
    let mut pending = vec![(root.to_path_buf(), PathBuf::from(ROOT))];
    while let Some((path, name)) = pending.pop() {
        let metadata = match fs::symlink_metadata(&path) {
            Ok(metadata) => metadata,
            // Rule 6.
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            Err(error) => return Err(failed("reading", &path, error)),
        };
        let mut header = Header::new_gnu();
        header.set_metadata_in_mode(&metadata, HeaderMode::Complete);
        let kind = metadata.file_type();
        let written = if kind.is_dir() {
            header.set_size(0);
            // Rule 5.
            let here = identity(&metadata).map(|(device, _, _)| device);
            if here == device {
                let mut entries: Vec<_> = match fs::read_dir(&path) {
                    Ok(entries) => entries.flatten().collect(),
                    Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
                    Err(error) => return Err(failed("reading", &path, error)),
                };
                // Rule 7: the last pushed is the first written.
                entries.sort_by_key(|entry| std::cmp::Reverse(entry.file_name()));
                pending.extend(entries.into_iter().map(|entry| (entry.path(), name.join(entry.file_name()))));
            }
            builder.append_data(&mut header, &name, io::empty())
        } else if kind.is_symlink() {
            // Rule 2.
            let target = match fs::read_link(&path) {
                Ok(target) => target,
                Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
                Err(error) => return Err(failed("reading", &path, error)),
            };
            header.set_size(0);
            files += 1;
            builder.append_link(&mut header, &name, &target)
        } else if kind.is_file() {
            files += 1;
            // Rule 3.
            let first = identity(&metadata).filter(|(_, _, names)| *names > 1).map(|(device, inode, _)| (device, inode));
            match first.and_then(|file| named.get(&file).cloned()) {
                Some(first) => {
                    header.set_entry_type(EntryType::Link);
                    header.set_size(0);
                    builder.append_link(&mut header, &name, &first)
                }
                None => {
                    let file = match File::open(&path) {
                        Ok(file) => file,
                        Err(error) if error.kind() == io::ErrorKind::NotFound => {
                            files -= 1;
                            continue;
                        }
                        Err(error) => return Err(failed("opening", &path, error)),
                    };
                    if let Some(file) = first {
                        named.insert(file, name.clone());
                    }
                    bytes += metadata.len();
                    builder.append_data(&mut header, &name, Exact { file, left: metadata.len(), ended: false })
                }
            }
        } else {
            // Rule 4.
            skipped += 1;
            continue;
        };
        written.map_err(|error| failed("archiving", &path, error))?;
    }
    // Each layer is ended by name, in order, so that an error of any
    // of them is this function's, and nothing is left half written.
    let ended = |error: io::Error| format!("the archive could not be ended: {error}");
    let (stored_bytes, chunks) = builder.into_inner().map_err(ended)?.finish().map_err(ended)?.finish().map_err(ended)?;
    Ok(Packed { files, bytes, skipped, stored_bytes, chunks })
}

/// A folder beside `path` that no other unpacking writes to.
fn staging(path: &Path) -> PathBuf {
    static COUNT: AtomicU64 = AtomicU64::new(0);
    let name = path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
    path.with_file_name(format!(".{name}.restoring-{}-{}", std::process::id(), COUNT.fetch_add(1, Ordering::Relaxed)))
}

/// Unpack an archive of `expected` bytes, its pieces asked of
/// `source`, as the directory `path`. The rules:
///
/// 1. **It is unpacked beside `path`, and moved into place whole.**
///    `path` is never seen half written.
/// 2. **It is read to its end before anything is moved**: the last
///    piece, the archive's own end, and the checksum over it.
/// 3. **What was at `path` is removed, whatever it was**, so the
///    directory is the archive and nothing else.
/// 4. **A failure leaves `path` as it was**, and nothing beside it.
/// 5. **Nothing is written outside the directory**, whatever the
///    archive names.
pub fn unpack(source: impl FnMut() -> io::Result<Option<Vec<u8>>>, expected: u64, path: &Path) -> Result<(), String> {
    let failed = |what: &str, path: &Path, error: io::Error| format!("{what} {} failed: {error}", path.display());
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|error| failed("making", parent, error))?;
    }
    let staging = staging(path);
    let _ = fs::remove_dir_all(&staging);
    let unpacked = (|| {
        fs::create_dir(&staging).map_err(|error| failed("making", &staging, error))?;
        let decoder = zstd::stream::read::Decoder::new(Joined::new(expected, source)).map_err(|error| format!("the archive could not be read: {error}"))?;
        let mut archive = tar::Archive::new(decoder);
        archive.set_preserve_permissions(true);
        archive.set_preserve_ownerships(true);
        archive.set_preserve_mtime(true);
        archive.set_overwrite(true);
        // Rules 1 and 5.
        archive.unpack(&staging).map_err(|error| format!("the archive could not be unpacked: {error}"))?;
        // Rule 2.
        io::copy(&mut archive.into_inner(), &mut io::sink()).map_err(|error| format!("the archive does not end as it should: {error}"))?;
        let directory = staging.join(ROOT);
        if !directory.is_dir() {
            return Err("the archive holds no directory".to_string());
        }
        // Rule 3.
        match fs::symlink_metadata(path) {
            Ok(there) if there.is_dir() => fs::remove_dir_all(path).map_err(|error| failed("removing", path, error))?,
            Ok(_) => fs::remove_file(path).map_err(|error| failed("removing", path, error))?,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(failed("reading", path, error)),
        }
        fs::rename(&directory, path).map_err(|error| failed("moving the directory to", path, error))
    })();
    // Rule 4: the folder beside it goes either way.
    let _ = fs::remove_dir_all(&staging);
    unpacked
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder of a test's own, not there yet.
    fn fresh(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("developer-sandbox-archive-test-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        folder
    }

    /// Everything beneath `root`: each file's path beneath it and its
    /// contents, and each directory's path with none, in order.
    fn tree(root: &Path) -> Vec<(String, Option<Vec<u8>>)> {
        let mut found = Vec::new();
        let mut pending = vec![root.to_path_buf()];
        while let Some(path) = pending.pop() {
            for entry in fs::read_dir(&path).expect("a directory").flatten() {
                let name = entry.path().strip_prefix(root).expect("beneath the root").to_string_lossy().replace('\\', "/");
                if entry.path().is_dir() {
                    found.push((name, None));
                    pending.push(entry.path());
                } else {
                    found.push((name, Some(fs::read(entry.path()).expect("a file"))));
                }
            }
        }
        found.sort();
        found
    }

    /// Pack `root` in pieces of `chunk` bytes, and answer them.
    fn packed(root: &Path, chunk: usize) -> (Packed, Vec<Vec<u8>>) {
        let mut chunks = Vec::new();
        let packed = pack(root, chunk, |chunk| {
            chunks.push(chunk);
            Ok(())
        })
        .expect("the directory packs");
        (packed, chunks)
    }

    /// Unpack `chunks` as `path`.
    fn unpacked(chunks: &[Vec<u8>], expected: u64, path: &Path) -> Result<(), String> {
        let mut chunks = chunks.iter().cloned();
        unpack(|| Ok(chunks.next()), expected, path)
    }

    #[test]
    fn what_is_written_comes_back_whatever_the_pieces() {
        let written: Vec<u8> = (0..10_000u32).flat_map(u32::to_le_bytes).collect();
        for size in [1, 7, 1024, written.len(), written.len() + 5] {
            let mut chunks = Vec::new();
            let mut writer = Chunks::new(size, |chunk: Vec<u8>| {
                chunks.push(chunk);
                Ok(())
            });
            // Written in pieces of another size than it is cut into.
            for piece in written.chunks(333) {
                writer.write_all(piece).expect("a write");
            }
            let (bytes, count) = writer.finish().expect("the finish");
            assert_eq!((bytes, count as usize), (written.len() as u64, chunks.len()));
            assert!(chunks.iter().rev().skip(1).all(|chunk| chunk.len() == size), "every piece but the last is full");
            let mut pieces = chunks.into_iter();
            let mut read = Vec::new();
            Joined::new(bytes, || Ok(pieces.next())).read_to_end(&mut read).expect("a read");
            assert_eq!(read, written);
        }
    }

    #[test]
    fn a_piece_that_is_lost_is_an_error_and_not_an_end() {
        let mut pieces = vec![vec![1u8; 10], vec![2u8; 10]].into_iter();
        let mut read = Vec::new();
        let error = Joined::new(30, || Ok(pieces.next())).read_to_end(&mut read).expect_err("ten bytes are missing");
        assert_eq!(error.kind(), io::ErrorKind::UnexpectedEof);
    }

    #[test]
    fn a_directory_comes_back_as_it_was() {
        let root = fresh("round-trip");
        fs::create_dir_all(root.join("src").join("deep").join("deeper")).expect("directories");
        fs::create_dir_all(root.join("empty")).expect("a directory");
        fs::write(root.join("Cargo.toml"), "[package]\nname = \"x\"\n").expect("a file");
        fs::write(root.join("src").join("nothing"), "").expect("an empty file");
        fs::write(root.join("src").join("deep").join("deeper").join("large"), (0..200_000u32).flat_map(u32::to_le_bytes).collect::<Vec<u8>>()).expect("a large file");
        let long = "n".repeat(150);
        fs::write(root.join("src").join(&long), "a long name").expect("a long name");
        // In pieces far smaller than the large file.
        let (packed, chunks) = packed(&root, 4096);
        assert_eq!((packed.files, packed.skipped), (4, 0));
        assert_eq!(packed.bytes, 21 + 800_000 + 11);
        assert_eq!((packed.chunks as usize, packed.stored_bytes), (chunks.len(), chunks.iter().map(|chunk| chunk.len() as u64).sum()));
        assert!(chunks.len() > 1);
        // Unpacked where nothing is.
        let copy = fresh("round-trip-copy").join("inner").join("project");
        unpacked(&chunks, packed.stored_bytes, &copy).expect("the archive unpacks");
        assert_eq!(tree(&copy), tree(&root));
        // And nothing is left beside it.
        assert_eq!(fs::read_dir(copy.parent().expect("a parent")).expect("a directory").count(), 1);
        fs::remove_dir_all(&root).expect("removed");
        fs::remove_dir_all(fresh("round-trip-copy")).ok();
    }

    #[test]
    fn what_was_there_is_replaced_by_exactly_the_archive() {
        let root = fresh("replace");
        fs::create_dir_all(&root).expect("a directory");
        fs::write(root.join("kept"), "new").expect("a file");
        let (packed, chunks) = packed(&root, CHUNK);
        let there = fresh("replace-there");
        fs::create_dir_all(there.join("old")).expect("a directory");
        fs::write(there.join("kept"), "old").expect("a file");
        fs::write(there.join("old").join("gone"), "old").expect("a file");
        unpacked(&chunks, packed.stored_bytes, &there).expect("the archive unpacks");
        assert_eq!(tree(&there), vec![("kept".to_string(), Some(b"new".to_vec()))]);
        fs::remove_dir_all(&root).expect("removed");
        fs::remove_dir_all(&there).expect("removed");
    }

    #[test]
    fn an_archive_cut_short_leaves_what_was_there() {
        let root = fresh("short");
        fs::create_dir_all(&root).expect("a directory");
        fs::write(root.join("file"), vec![9u8; 50_000]).expect("a file");
        let (packed, mut chunks) = packed(&root, 64);
        chunks.truncate(chunks.len() / 2);
        let there = fresh("short-there");
        fs::create_dir_all(&there).expect("a directory");
        fs::write(there.join("mine"), "kept").expect("a file");
        assert!(unpacked(&chunks, packed.stored_bytes, &there).is_err());
        assert_eq!(tree(&there), vec![("mine".to_string(), Some(b"kept".to_vec()))]);
        // Nothing is left beside it.
        let beside: Vec<_> = fs::read_dir(there.parent().expect("a parent")).expect("a directory").flatten().filter(|entry| entry.file_name().to_string_lossy().contains("short-there.restoring")).collect();
        assert!(beside.is_empty());
        fs::remove_dir_all(&root).expect("removed");
        fs::remove_dir_all(&there).expect("removed");
    }

    #[test]
    fn what_is_no_directory_is_not_packed() {
        let file = fresh("a-file");
        fs::write(&file, "x").expect("a file");
        assert!(pack(&file, CHUNK, |_| Ok(())).is_err());
        fs::remove_file(&file).expect("removed");
    }

    #[cfg(unix)]
    #[test]
    fn links_modes_and_two_names_come_back() {
        use std::os::unix::fs::{MetadataExt as _, PermissionsExt as _};
        let root = fresh("unix");
        fs::create_dir_all(root.join("bin")).expect("a directory");
        fs::write(root.join("bin").join("run"), "#!/bin/sh\n").expect("a file");
        fs::set_permissions(root.join("bin").join("run"), fs::Permissions::from_mode(0o750)).expect("a mode");
        std::os::unix::fs::symlink("bin/run", root.join("link")).expect("a link");
        std::os::unix::fs::symlink("/nowhere/at/all", root.join("dangling")).expect("a dangling link");
        fs::hard_link(root.join("bin").join("run"), root.join("again")).expect("a second name");
        let (packed, chunks) = packed(&root, CHUNK);
        // Two links and two names of one file, whose bytes are kept once.
        assert_eq!((packed.files, packed.bytes), (4, 10));
        let copy = fresh("unix-copy");
        unpacked(&chunks, packed.stored_bytes, &copy).expect("the archive unpacks");
        assert_eq!(fs::read_link(copy.join("link")).expect("a link"), Path::new("bin/run"));
        assert_eq!(fs::read_link(copy.join("dangling")).expect("a link"), Path::new("/nowhere/at/all"));
        assert_eq!(fs::metadata(copy.join("bin").join("run")).expect("a file").permissions().mode() & 0o777, 0o750);
        assert_eq!(fs::metadata(copy.join("again")).expect("a file").ino(), fs::metadata(copy.join("bin").join("run")).expect("a file").ino());
        fs::remove_dir_all(&root).expect("removed");
        fs::remove_dir_all(&copy).expect("removed");
    }
}
