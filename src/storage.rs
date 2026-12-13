use std::fs::File;
use std::io::{self, Write};
use std::path::Path;

use owly_airdrop::proto::archive::extract::RelPath;
use rustix::fs::{
    AtFlags, Mode, OFlags, RenameFlags, fstatvfs, openat, renameat, renameat_with, statat,
};
use tempfile::TempDir;

pub(crate) struct Staging {
    destination: File,
    directory: File,
    _temp: TempDir,
    active: Option<(String, File)>,
    complete: Vec<String>,
    remaining: u64,
}

impl Staging {
    pub(crate) fn new(destination: &Path, limit: u64) -> io::Result<Self> {
        let destination_fd = File::from(rustix::fs::open(
            destination,
            OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC,
            Mode::empty(),
        )?);
        let temp = tempfile::Builder::new()
            .prefix(".paperdrop-")
            .tempdir_in(destination)?;
        let directory = File::open(temp.path())?;
        Ok(Self {
            destination: destination_fd,
            directory,
            _temp: temp,
            active: None,
            complete: Vec::new(),
            remaining: limit,
        })
    }

    pub(crate) fn create(&mut self, path: &RelPath) -> io::Result<()> {
        if self.active.is_some() || path.components().len() != 1 {
            return Err(invalid("only flat file transfers are supported"));
        }
        let name = path.last();
        validate_name(name)?;
        match statat(&self.destination, name, AtFlags::SYMLINK_NOFOLLOW) {
            Ok(_) => return Err(io::Error::from(io::ErrorKind::AlreadyExists)),
            Err(rustix::io::Errno::NOENT) => {}
            Err(error) => return Err(error.into()),
        }
        let fd = openat(
            &self.directory,
            name,
            OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::CLOEXEC,
            Mode::RUSR | Mode::WUSR,
        )?;
        self.active = Some((name.into(), File::from(fd)));
        Ok(())
    }

    pub(crate) fn write(&mut self, bytes: &[u8]) -> io::Result<()> {
        let remaining = self
            .remaining
            .checked_sub(bytes.len() as u64)
            .ok_or_else(|| invalid("transfer exceeds its size limit"))?;
        let (_, file) = self
            .active
            .as_mut()
            .ok_or_else(|| invalid("no staged file is open"))?;
        let fs = fstatvfs(&self.directory)?;
        check_space(fs.f_bavail.saturating_mul(fs.f_frsize), bytes.len() as u64)?;
        file.write_all(bytes)?;
        self.remaining = remaining;
        Ok(())
    }

    pub(crate) fn end_file(&mut self) -> io::Result<()> {
        let (name, file) = self
            .active
            .take()
            .ok_or_else(|| invalid("no staged file is open"))?;
        file.sync_all()?;
        self.complete.push(name);
        Ok(())
    }

    pub(crate) fn publish(self) -> Result<Vec<String>, (usize, io::Error)> {
        if self.active.is_some() || self.complete.is_empty() {
            return Err((0, invalid("upload has no complete file set")));
        }
        for (published, name) in self.complete.iter().enumerate() {
            rename_noreplace(&self.directory, name, &self.destination)
                .map_err(|error| (published, error))?;
        }
        Ok(self.complete)
    }
}

fn rename_noreplace(directory: &File, name: &str, destination: &File) -> io::Result<()> {
    match renameat_with(directory, name, destination, name, RenameFlags::NOREPLACE) {
        Ok(()) => Ok(()),
        Err(rustix::io::Errno::INVAL) => checked_rename(directory, name, destination),
        Err(error) => Err(error.into()),
    }
}

/// Kindle user storage rejects RENAME_NOREPLACE. Preserve the destination
/// check before using the plain rename supported by that filesystem.
fn checked_rename(directory: &File, name: &str, destination: &File) -> io::Result<()> {
    match statat(destination, name, AtFlags::SYMLINK_NOFOLLOW) {
        Ok(_) => return Err(io::Error::from(io::ErrorKind::AlreadyExists)),
        Err(rustix::io::Errno::NOENT) => {}
        Err(error) => return Err(error.into()),
    }
    renameat(directory, name, destination, name).map_err(io::Error::from)
}

pub(crate) fn validate_name(name: &str) -> io::Result<()> {
    RelPath::file_name(name).map_err(|_| invalid("invalid file name"))?;
    if name.starts_with('.')
        || name.ends_with(['.', ' '])
        || name.contains(['<', '>', ':', '"', '|', '?', '*'])
    {
        return Err(invalid("invalid Kindle document name"));
    }
    let stem = name
        .split('.')
        .next()
        .unwrap_or(name)
        .trim_end_matches(' ')
        .to_ascii_uppercase();
    let reserved_port = stem
        .strip_prefix("COM")
        .or_else(|| stem.strip_prefix("LPT"))
        .is_some_and(|number| {
            matches!(
                number,
                "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
            )
        });
    if matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL") || reserved_port {
        return Err(invalid("reserved Kindle document name"));
    }
    Ok(())
}

fn check_space(available: u64, needed: u64) -> io::Result<()> {
    if needed > available {
        return Err(io::Error::from(io::ErrorKind::StorageFull));
    }
    Ok(())
}

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reports_storage_full_and_accepts_an_exact_fit() {
        assert_eq!(
            check_space(0, 1).unwrap_err().kind(),
            io::ErrorKind::StorageFull
        );
        check_space(512, 512).unwrap();
    }

    #[test]
    fn collision_created_after_staging_preserves_existing_file() {
        let destination = tempfile::tempdir().unwrap();
        let name = RelPath::file_name("book.epub").unwrap();
        let mut staging = Staging::new(destination.path(), 3).unwrap();
        staging.create(&name).unwrap();
        staging.write(b"new").unwrap();
        staging.end_file().unwrap();
        let document = destination.path().join(name.last());
        std::fs::write(&document, b"old").unwrap();
        let (published, error) = staging.publish().unwrap_err();
        assert_eq!(published, 0);
        assert_eq!(error.kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(std::fs::read(document).unwrap(), b"old");
        assert_eq!(destination.path().read_dir().unwrap().count(), 1);
    }

    #[test]
    fn checked_fallback_publishes_a_new_file() {
        let destination = tempfile::tempdir().unwrap();
        let staging = tempfile::tempdir().unwrap();
        std::fs::write(staging.path().join("book.epub"), b"new").unwrap();
        let directory = File::open(staging.path()).unwrap();
        let destination_fd = File::open(destination.path()).unwrap();

        checked_rename(&directory, "book.epub", &destination_fd).unwrap();

        assert_eq!(
            std::fs::read(destination.path().join("book.epub")).unwrap(),
            b"new"
        );
    }

    #[test]
    fn checked_fallback_preserves_an_existing_file() {
        let destination = tempfile::tempdir().unwrap();
        let staging = tempfile::tempdir().unwrap();
        std::fs::write(staging.path().join("book.epub"), b"new").unwrap();
        std::fs::write(destination.path().join("book.epub"), b"old").unwrap();
        let directory = File::open(staging.path()).unwrap();
        let destination_fd = File::open(destination.path()).unwrap();

        let error = checked_rename(&directory, "book.epub", &destination_fd).unwrap_err();

        assert_eq!(error.kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(
            std::fs::read(destination.path().join("book.epub")).unwrap(),
            b"old"
        );
        assert!(staging.path().join("book.epub").exists());
    }
}
