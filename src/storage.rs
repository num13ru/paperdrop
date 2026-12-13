use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::{self, Write};
use std::path::Path;

use owly_airdrop::proto::archive::extract::RelPath;
use rustix::fs::{
    AtFlags, FileType, Mode, OFlags, RenameFlags, Stat, fstat, fstatvfs, openat, renameat,
    renameat_with, statat, unlinkat,
};
use tempfile::TempDir;

use crate::app::{ConflictPolicy, FileConflict, OfferedFile};

const MAX_SUFFIX: u32 = 4096;

struct FilePlan {
    alternate: Option<String>,
    approved: Option<Stat>,
}

pub(crate) struct PublicationPlan {
    files: HashMap<String, FilePlan>,
    reserved: HashSet<String>,
}

impl PublicationPlan {
    pub(crate) fn inspect(
        destination: &Path,
        files: &[OfferedFile],
    ) -> io::Result<(Self, Vec<FileConflict>)> {
        let destination = File::open(destination)?;
        let mut reserved: HashSet<_> = files.iter().map(|file| name_key(&file.name)).collect();
        let mut seen = HashSet::new();
        let mut approved_entries = HashSet::new();
        let mut plans = HashMap::new();
        let mut conflicts = Vec::new();
        for file in files {
            let name = &file.name;
            let existing = entry(&destination, name)?;
            let first = seen.insert(name_key(name));
            let approved = existing.filter(|stat| {
                regular(stat) && approved_entries.insert((stat.st_dev, stat.st_ino))
            });
            let alternate = if !first || existing.is_some() {
                let alternate = unique_name(name, &reserved, |candidate| {
                    Ok(entry(&destination, candidate)?.is_none())
                })?;
                reserved.insert(name_key(&alternate));
                conflicts.push(FileConflict {
                    name: name.clone(),
                    keep_both_name: alternate.clone(),
                    replaceable: approved.is_some(),
                });
                Some(alternate)
            } else {
                None
            };
            plans.insert(
                name.clone(),
                FilePlan {
                    alternate,
                    approved,
                },
            );
        }
        Ok((
            Self {
                files: plans,
                reserved,
            },
            conflicts,
        ))
    }
}

pub(crate) struct Staging {
    destination: File,
    directory: File,
    temp: TempDir,
    plan: PublicationPlan,
    policy: ConflictPolicy,
    active: Option<(String, File)>,
    complete: Vec<String>,
    remaining: u64,
}

impl Staging {
    pub(crate) fn new(
        destination: &Path,
        limit: u64,
        plan: PublicationPlan,
        policy: ConflictPolicy,
    ) -> io::Result<Self> {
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
            temp,
            plan,
            policy,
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
        if !self.plan.files.contains_key(name) {
            return Err(invalid("file was not offered"));
        }
        // The staging volume can fold case even when the archive treats names as distinct.
        let file = create_exclusive(&self.directory, &staged_name(self.complete.len()))?;
        self.active = Some((name.into(), file));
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

    pub(crate) fn publish(mut self) -> Result<Vec<String>, (usize, io::Error)> {
        if self.active.is_some() || self.complete.is_empty() {
            return Err((0, invalid("upload has no complete file set")));
        }
        if self.policy == ConflictPolicy::ReplaceExisting
            && self.complete.len() != self.plan.files.len()
        {
            return Err((0, invalid("replacement upload is missing offered files")));
        }
        let mut saved = Vec::new();
        let mut replaced = Vec::new();
        for (index, name) in self.complete.iter().enumerate() {
            match self.publish_one(index, name) {
                Ok((actual, replacement)) => {
                    self.plan.reserved.insert(name_key(&actual));
                    saved.push(actual);
                    replaced.extend(replacement);
                }
                Err(error) => {
                    let mut restore_errors = Vec::new();
                    let mut published = saved.len() - replaced.len();
                    for replacement in replaced.into_iter().rev() {
                        if let Err(restore_error) = replacement.restore(&self) {
                            published += 1;
                            restore_errors.push(restore_error.to_string());
                        }
                    }
                    if restore_errors.is_empty() {
                        return Err((published, error));
                    }
                    self.temp.disable_cleanup(true);
                    return Err((
                        published,
                        io::Error::new(
                            error.kind(),
                            format!(
                                "{error}. Recovery copies retained in {}. {}",
                                self.temp.path().display(),
                                restore_errors.join(". ")
                            ),
                        ),
                    ));
                }
            }
        }
        Ok(saved)
    }

    fn publish_one(&self, index: usize, name: &str) -> io::Result<(String, Option<Replacement>)> {
        let source = staged_name(index);
        let plan = &self.plan.files[name];
        if self.policy == ConflictPolicy::ReplaceExisting
            && let Some(approved) = &plan.approved
            && let Some(replacement) = self.replace(index, &source, name, approved)?
        {
            return Ok((name.into(), Some(replacement)));
        }

        let try_publish = |candidate: &str| match publish_new(
            &self.directory,
            &source,
            &self.destination,
            candidate,
        ) {
            Ok(()) => Ok(true),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => Ok(false),
            Err(error) => Err(error),
        };
        let preferred = plan.alternate.as_deref().unwrap_or(name);
        let actual = if try_publish(preferred)? {
            preferred.into()
        } else {
            unique_name(name, &self.plan.reserved, try_publish)?
        };
        Ok((actual, None))
    }

    fn replace(
        &self,
        index: usize,
        source: &str,
        name: &str,
        approved: &Stat,
    ) -> io::Result<Option<Replacement>> {
        if !entry(&self.destination, name)?.is_some_and(|stat| same_version(&stat, approved)) {
            return Ok(None);
        }
        let mut original = match open_read(&self.destination, name) {
            Ok(file) => file,
            Err(error) if matches!(error.raw_os_error(), Some(libc::ENOENT | libc::ELOOP)) => {
                return Ok(None);
            }
            Err(error) => return Err(error),
        };
        if !same_version(&fstat(&original)?, approved) {
            return Ok(None);
        }

        let backup = format!("backup-{index}");
        let metadata = original.metadata()?;
        let mut copy = create_exclusive(&self.directory, &backup)?;
        io::copy(&mut original, &mut copy)?;
        copy.set_permissions(metadata.permissions())?;
        copy.set_times(
            std::fs::FileTimes::new()
                .set_accessed(metadata.accessed()?)
                .set_modified(metadata.modified()?),
        )?;
        copy.sync_all()?;
        let staged = entry(&self.directory, source)?
            .ok_or_else(|| invalid("staged replacement is missing"))?;

        // User storage supports ordinary atomic rename. Recheck the approved
        // entry immediately before it, since this filesystem has no conditional replace.
        if !entry(&self.destination, name)?.is_some_and(|stat| same_version(&stat, approved)) {
            return Ok(None);
        }
        renameat(&self.directory, source, &self.destination, name)?;
        Ok(Some(Replacement {
            name: name.into(),
            backup,
            staged,
        }))
    }
}

struct Replacement {
    name: String,
    backup: String,
    staged: Stat,
}

impl Replacement {
    fn restore(&self, staging: &Staging) -> io::Result<()> {
        if !entry(&staging.destination, &self.name)?
            .is_some_and(|stat| same_contents(&stat, &self.staged))
        {
            return Err(io::Error::other(format!(
                "{} changed during publication (backup {})",
                self.name, self.backup
            )));
        }
        renameat(
            &staging.directory,
            &self.backup,
            &staging.destination,
            &self.name,
        )?;
        Ok(())
    }
}

fn staged_name(index: usize) -> String {
    format!("upload-{index}")
}

fn entry(directory: &File, name: &str) -> io::Result<Option<Stat>> {
    match statat(directory, name, AtFlags::SYMLINK_NOFOLLOW) {
        Ok(stat) => Ok(Some(stat)),
        Err(rustix::io::Errno::NOENT) => Ok(None),
        Err(error) => Err(error.into()),
    }
}

fn regular(stat: &Stat) -> bool {
    FileType::from_raw_mode(stat.st_mode).is_file()
}

fn same_version(first: &Stat, second: &Stat) -> bool {
    same_contents(first, second)
        && first.st_ctime == second.st_ctime
        && first.st_ctime_nsec == second.st_ctime_nsec
}

fn same_contents(first: &Stat, second: &Stat) -> bool {
    regular(first)
        && regular(second)
        && first.st_dev == second.st_dev
        && first.st_ino == second.st_ino
        && first.st_size == second.st_size
        && first.st_mtime == second.st_mtime
        && first.st_mtime_nsec == second.st_mtime_nsec
}

fn name_key(name: &str) -> String {
    name.to_lowercase()
}

fn unique_name(
    name: &str,
    reserved: &HashSet<String>,
    mut try_name: impl FnMut(&str) -> io::Result<bool>,
) -> io::Result<String> {
    let (stem, extension) = name.rfind('.').map_or((name, ""), |dot| name.split_at(dot));
    for number in 1..=MAX_SUFFIX {
        let suffix = format!(" ({number})");
        let available = 255_usize
            .checked_sub(extension.len() + suffix.len())
            .filter(|&bytes| bytes > 0)
            .ok_or_else(|| invalid("extension is too long for a unique filename"))?;
        let stem = &stem[..stem.floor_char_boundary(available.min(stem.len()))];
        let candidate = format!("{stem}{suffix}{extension}");
        if !reserved.contains(&name_key(&candidate)) && try_name(&candidate)? {
            return Ok(candidate);
        }
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "no unique filename available",
    ))
}

fn open_read(directory: &File, name: &str) -> io::Result<File> {
    Ok(File::from(openat(
        directory,
        name,
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
        Mode::empty(),
    )?))
}

fn create_exclusive(directory: &File, name: &str) -> io::Result<File> {
    Ok(File::from(openat(
        directory,
        name,
        OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::RUSR | Mode::WUSR,
    )?))
}

fn publish_new(directory: &File, source: &str, destination: &File, name: &str) -> io::Result<()> {
    match renameat_with(directory, source, destination, name, RenameFlags::NOREPLACE) {
        Ok(()) => Ok(()),
        Err(rustix::io::Errno::INVAL | rustix::io::Errno::NOSYS | rustix::io::Errno::OPNOTSUPP) => {
            copy_exclusive(directory, source, destination, name)
        }
        Err(error) => Err(error.into()),
    }
}

/// Kindle user storage rejects RENAME_NOREPLACE. CREATE | EXCL reserves
/// the destination without opening or overwriting another process's file.
fn copy_exclusive(
    directory: &File,
    source: &str,
    destination: &File,
    name: &str,
) -> io::Result<()> {
    let mut source = open_read(directory, source)?;
    let mut output = create_exclusive(destination, name)?;
    if let Err(error) = io::copy(&mut source, &mut output).and_then(|_| output.sync_all()) {
        let stat = fstat(&output)?;
        if entry(destination, name)?.is_some_and(|current| same_version(&current, &stat)) {
            unlinkat(destination, name, AtFlags::empty())?;
        }
        return Err(error);
    }
    Ok(())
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

    fn stage(destination: &Path, names: &[&str], policy: ConflictPolicy) -> Staging {
        let files: Vec<_> = names
            .iter()
            .map(|&name| OfferedFile {
                name: name.into(),
                size: Some(3),
            })
            .collect();
        let (plan, _) = PublicationPlan::inspect(destination, &files).unwrap();
        let mut staging = Staging::new(destination, 1024, plan, policy).unwrap();
        for &name in names {
            staging.create(&RelPath::file_name(name).unwrap()).unwrap();
            staging.write(b"new").unwrap();
            staging.end_file().unwrap();
        }
        staging
    }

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
        let staging = stage(destination.path(), &["book.epub"], ConflictPolicy::KeepBoth);
        let document = destination.path().join("book.epub");
        std::fs::write(&document, b"old").unwrap();
        assert_eq!(staging.publish().unwrap(), ["book (1).epub"]);
        assert_eq!(std::fs::read(document).unwrap(), b"old");
        assert_eq!(
            std::fs::read(destination.path().join("book (1).epub")).unwrap(),
            b"new"
        );
    }

    #[test]
    fn publication_error_restores_earlier_replacement() {
        let destination = tempfile::tempdir().unwrap();
        let book = destination.path().join("book.epub");
        std::fs::write(&book, b"original").unwrap();
        let staging = stage(
            destination.path(),
            &["book.epub", "notes.txt"],
            ConflictPolicy::ReplaceExisting,
        );
        std::fs::remove_file(staging.temp.path().join(staged_name(1))).unwrap();
        let (published, error) = staging.publish().unwrap_err();
        assert_eq!(published, 0);
        assert_eq!(error.kind(), io::ErrorKind::NotFound);
        assert_eq!(std::fs::read(book).unwrap(), b"original");
        assert_eq!(destination.path().read_dir().unwrap().count(), 1);
    }

    #[test]
    fn proposed_name_preserves_extension_and_utf8_within_component_limit() {
        let name = format!("é{}.epub", "é".repeat(124));
        let candidate = unique_name(&name, &HashSet::new(), |_| Ok(true)).unwrap();
        validate_name(&candidate).unwrap();
        assert!(candidate.ends_with(" (1).epub"));
        assert_eq!(candidate.len(), 255);
    }

    #[test]
    fn exclusive_fallback_publishes_a_new_file() {
        let destination = tempfile::tempdir().unwrap();
        let staging = tempfile::tempdir().unwrap();
        std::fs::write(staging.path().join("book.epub"), b"new").unwrap();
        let directory = File::open(staging.path()).unwrap();
        let destination_fd = File::open(destination.path()).unwrap();

        copy_exclusive(&directory, "book.epub", &destination_fd, "book (1).epub").unwrap();

        assert_eq!(
            std::fs::read(destination.path().join("book (1).epub")).unwrap(),
            b"new"
        );
    }

    #[test]
    fn exclusive_fallback_preserves_an_existing_file() {
        let destination = tempfile::tempdir().unwrap();
        let staging = tempfile::tempdir().unwrap();
        std::fs::write(staging.path().join("book.epub"), b"new").unwrap();
        std::fs::write(destination.path().join("book.epub"), b"old").unwrap();
        let directory = File::open(staging.path()).unwrap();
        let destination_fd = File::open(destination.path()).unwrap();

        let error =
            copy_exclusive(&directory, "book.epub", &destination_fd, "book.epub").unwrap_err();

        assert_eq!(error.kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(
            std::fs::read(destination.path().join("book.epub")).unwrap(),
            b"old"
        );
        assert!(staging.path().join("book.epub").exists());
    }
}
