// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

//! What a write reads: the chosen file itself, or a private copy made for that write and removed after it.

use std::fs::File;
use std::io::{self, BufReader};
use std::path::{Path, PathBuf};

use crate::config;
use crate::errors::AppError;
use crate::flash::FlashState;
use crate::utils::{leftover_is_stale, older_than_stale_limit, sweep_dir, unique_suffix};
use crate::{log_info, log_warn};

const MODULE: &str = "working_copy";

#[derive(Debug, PartialEq, Eq)]
pub enum PrepError {
    Cancelled,
    /// The chosen file, or the disk it does not fit on.
    Image(AppError),
    /// The profile could not be added.
    Failed(AppError),
}

impl PrepError {
    /// The error a block-device flash returns for this outcome.
    pub fn into_flash_error(self) -> AppError {
        match self {
            PrepError::Cancelled => crate::flash::cancelled_err(),
            PrepError::Image(error) | PrepError::Failed(error) => error,
        }
    }
}

pub fn cancel_check(state: &FlashState) -> Result<(), PrepError> {
    state
        .ensure_not_cancelled()
        .map_err(|_| PrepError::Cancelled)
}

/// Clears the published prep stage when the step it covers ends, errors and panics included.
pub struct PrepStageGuard<'a>(&'a FlashState);

impl<'a> PrepStageGuard<'a> {
    pub fn start(state: &'a FlashState, stage: &'static str) -> Self {
        state.set_prep_stage(Some(stage));
        Self(state)
    }
}

impl Drop for PrepStageGuard<'_> {
    fn drop(&mut self) {
        self.0.set_prep_stage(None);
    }
}

#[cfg(unix)]
pub fn restrict_to_owner(path: &Path, mode: u32) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode))
}

// Elsewhere the per-user cache directory's ACL applies.
#[cfg(not(unix))]
pub fn restrict_to_owner(_path: &Path, _mode: u32) -> io::Result<()> {
    Ok(())
}

/// A file made for one flash and removed on drop. It is only ever built around a file it has just created.
#[derive(Debug)]
pub struct WorkingCopy {
    path: PathBuf,
}

impl WorkingCopy {
    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn create(dir: &Path) -> io::Result<(Self, File)> {
        Self::create_at(free_path(dir)?)
    }

    /// Fails over a file that is already there: the copy would remove it on drop.
    fn create_at(path: PathBuf) -> io::Result<(Self, File)> {
        let mut options = File::options();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(config::autoconfig::FILE_MODE);
        }
        let file = options.open(&path)?;
        Ok((Self { path }, file))
    }

    /// The same bytes as `source`, which is only read.
    pub fn of(source: &Path, dir: &Path) -> io::Result<Self> {
        // A clone takes no time and no space, but not every disk can make one.
        #[cfg(target_os = "macos")]
        if let Ok(copy) = free_path(dir).and_then(|path| Self::clone_at(path, source)) {
            return Ok(copy);
        }
        let input = File::open(source)?;
        let (copy, mut file) = Self::create(dir)?;
        let mut input = BufReader::with_capacity(config::download::CHUNK_SIZE, input);
        io::copy(&mut input, &mut file)?;
        Ok(copy)
    }

    #[cfg(target_os = "macos")]
    fn clone_at(path: PathBuf, source: &Path) -> io::Result<Self> {
        use std::os::{fd::AsRawFd, macos::fs::MetadataExt, unix::ffi::OsStrExt};

        let input = File::open(source)?;
        // A clone keeps the lock of a locked file, and then nothing can remove it.
        if input.metadata()?.st_flags() & (libc::UF_IMMUTABLE | libc::UF_APPEND) != 0 {
            return Err(io::ErrorKind::Unsupported.into());
        }
        let name = std::ffi::CString::new(path.as_os_str().as_bytes())?;
        // SAFETY: the descriptor and the name outlive the call, which refuses a name already taken.
        if unsafe { libc::fclonefileat(input.as_raw_fd(), libc::AT_FDCWD, name.as_ptr(), 0) } != 0 {
            return Err(io::Error::last_os_error());
        }
        let copy = Self { path };
        restrict_to_owner(&copy.path, config::autoconfig::FILE_MODE)?;
        Ok(copy)
    }
}

impl Drop for WorkingCopy {
    fn drop(&mut self) {
        match std::fs::remove_file(&self.path) {
            Ok(()) => log_info!(MODULE, "Removed {}", self.path.display()),
            Err(e) => log_warn!(MODULE, "Failed to remove {}: {}", self.path.display(), e),
        }
    }
}

/// A new name in `dir`, which is created and closed to other users.
fn free_path(dir: &Path) -> io::Result<PathBuf> {
    // set_permissions follows links, so a linked dir would hand the chmod to its target.
    if std::fs::symlink_metadata(dir).is_ok_and(|m| m.file_type().is_symlink()) {
        return Err(io::Error::other(
            "the folder of the working copies is a link; refusing to use it",
        ));
    }
    std::fs::create_dir_all(dir)?;
    restrict_to_owner(dir, config::autoconfig::DIR_MODE)?;
    Ok(dir.join(format!(
        "{}{}",
        unique_suffix(),
        config::images::RAW_IMAGE_EXTENSION
    )))
}

#[derive(Debug)]
pub enum ImageSource {
    /// The file of the user or of the cache, never changed nor removed.
    File(PathBuf),
    Copy(WorkingCopy),
}

impl ImageSource {
    pub fn path(&self) -> &Path {
        match self {
            ImageSource::File(path) => path,
            ImageSource::Copy(copy) => copy.path(),
        }
    }
}

/// Remove the working copies a crashed or killed session left in `dir`; subdirectories are kept.
pub fn sweep_stale_working_copies(dir: &Path) -> usize {
    sweep_dir(MODULE, dir, |name, meta| {
        let modified = meta.modified().ok();
        // By age too: a new process can have the number of the dead one, and a copy may hold passwords.
        !meta.is_dir() && (leftover_is_stale(name, modified) || older_than_stale_limit(modified))
    })
}

#[cfg(test)]
#[path = "../../tests/backend/working_copy.rs"]
mod tests;
