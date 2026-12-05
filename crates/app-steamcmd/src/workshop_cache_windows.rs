use std::fs::{File, OpenOptions};
use std::io;
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::path::Path;
use windows_sys::Win32::Storage::FileSystem::*;

pub(super) fn pin_unavailable(error: &io::Error) -> bool {
    error.kind() == io::ErrorKind::PermissionDenied || error.raw_os_error() == Some(32)
}

pub(super) fn pin_ancestors(path: &Path) -> io::Result<Vec<File>> {
    let path = std::path::absolute(path)?;
    let mut ancestors = path
        .ancestors()
        .skip(1)
        .filter(|p| p.has_root())
        .collect::<Vec<_>>();
    ancestors.reverse();
    ancestors.into_iter().map(directory).collect()
}

// FILE_LIST_DIRECTORY participates in delete sharing, so each held parent
// prevents its name from being replaced while a child is opened or removed.
pub(super) fn directory(path: &Path) -> io::Result<File> {
    let handle = OpenOptions::new()
        .read(true)
        .access_mode(FILE_LIST_DIRECTORY | FILE_READ_ATTRIBUTES)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS)
        .open(path)?;
    let info = handle.metadata()?;
    if !info.is_dir() || info.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return Err(crate::steam_depot::invalid(
            "linked or non-directory Workshop ancestor",
        ));
    }
    Ok(handle)
}

pub(super) fn read_child(path: &Path) -> io::Result<File> {
    OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
}

/// The caller holds all parents. Remove a private read-only entry through the
/// inspected handle, without changing attributes on another name for the file.
pub(super) fn remove_readonly(path: &Path) -> io::Result<()> {
    use std::os::windows::io::AsRawHandle;
    let handle = OpenOptions::new()
        .read(true)
        .access_mode(DELETE | FILE_READ_ATTRIBUTES)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?;
    let metadata = handle.metadata()?;
    if !metadata.is_file() || metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return Err(crate::steam_depot::invalid(
            "unexpected private Workshop recovery file",
        ));
    }
    let disposition = FILE_DISPOSITION_INFO_EX {
        Flags: FILE_DISPOSITION_FLAG_DELETE
            | FILE_DISPOSITION_FLAG_IGNORE_READONLY_ATTRIBUTE
            | FILE_DISPOSITION_FLAG_POSIX_SEMANTICS,
    };
    // The file and the fixed-size disposition value outlive the call.
    let result = unsafe {
        SetFileInformationByHandle(
            handle.as_raw_handle().cast(),
            FileDispositionInfoEx,
            (&raw const disposition).cast(),
            std::mem::size_of_val(&disposition) as u32,
        )
    };
    if result != 0 {
        return Ok(());
    }
    let error = io::Error::last_os_error();
    // Older file systems do not implement extended deletion. Clear only the
    // read-only bit on a single-link private copy, then remove that entry.
    if !matches!(error.raw_os_error(), Some(1 | 50 | 87)) {
        return Err(error);
    }
    let mut info = std::mem::MaybeUninit::<BY_HANDLE_FILE_INFORMATION>::uninit();
    if unsafe { GetFileInformationByHandle(handle.as_raw_handle().cast(), info.as_mut_ptr()) } == 0
    {
        return Err(io::Error::last_os_error());
    }
    if unsafe { info.assume_init() }.nNumberOfLinks != 1 {
        return Err(error);
    }
    // No DELETE sharing on our handle allows a replacement during this change.
    use std::os::windows::ffi::OsStrExt;
    let wide = std::fs::canonicalize(path)?
        .as_os_str()
        .encode_wide()
        .chain(Some(0))
        .collect::<Vec<_>>();
    let attributes = metadata.file_attributes() & !FILE_ATTRIBUTE_READONLY;
    if unsafe {
        SetFileAttributesW(
            wide.as_ptr(),
            if attributes == 0 {
                FILE_ATTRIBUTE_NORMAL
            } else {
                attributes
            },
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    drop(handle);
    std::fs::remove_file(path)
}
