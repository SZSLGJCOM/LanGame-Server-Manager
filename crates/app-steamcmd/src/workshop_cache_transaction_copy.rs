use std::io;
use std::path::Path;

use crate::workshop_cache_transaction_progress::Progress;
use crate::{InstallCancellation, workshop_cache_integrity::check_cancel};

pub(super) fn copy(
    source: &Path,
    target: &Path,
    size: u64,
    cancellation: &InstallCancellation,
    progress: &mut Progress<'_>,
) -> io::Result<u64> {
    check_cancel(cancellation)?;
    let copied = if size <= 64 * 1024 {
        let bytes = std::fs::copy(source, target)?;
        progress.advance(bytes, 0);
        bytes
    } else {
        copy_large(source, target, cancellation, progress)?
    };
    progress.advance(0, 1);
    check_cancel(cancellation)?;
    Ok(copied)
}

#[cfg(windows)]
fn copy_large(
    source: &Path,
    target: &Path,
    cancellation: &InstallCancellation,
    progress: &mut Progress<'_>,
) -> io::Result<u64> {
    use std::os::windows::ffi::OsStrExt;
    use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
    use windows_sys::Win32::Foundation::HANDLE;
    use windows_sys::Win32::Storage::FileSystem::{
        COPY_FILE_FAIL_IF_EXISTS, CopyFileExW, PROGRESS_CANCEL, PROGRESS_CONTINUE,
    };

    struct Callback<'a, 'b> {
        cancellation: &'a InstallCancellation,
        progress: &'a mut Progress<'b>,
        copied: u64,
        panic: Option<Box<dyn std::any::Any + Send>>,
    }
    unsafe extern "system" fn update(
        _: i64,
        _: i64,
        _: i64,
        transferred: i64,
        stream: u32,
        _: u32,
        _: HANDLE,
        _: HANDLE,
        data: *const std::ffi::c_void,
    ) -> u32 {
        // CopyFileExW invokes the callback synchronously for this copy.
        let state = unsafe { &mut *data.cast_mut().cast::<Callback<'_, '_>>() };
        if state.panic.is_some() || state.cancellation.is_cancelled() {
            return PROGRESS_CANCEL;
        }
        if stream == 1 {
            let transferred = transferred.max(0) as u64;
            if let Err(panic) = catch_unwind(AssertUnwindSafe(|| {
                state
                    .progress
                    .advance(transferred.saturating_sub(state.copied), 0)
            })) {
                state.panic = Some(panic);
                return PROGRESS_CANCEL;
            }
            state.copied = transferred;
        }
        PROGRESS_CONTINUE
    }

    // Canonical parents provide extended-length Win32 paths for deeply nested mods.
    // Keep the native copy so file attributes and alternate streams are retained.
    let extended = |path: &Path| -> io::Result<Vec<u16>> {
        let parent = path
            .parent()
            .ok_or_else(|| io::Error::other("Workshop file has no parent"))?;
        let name = path
            .file_name()
            .ok_or_else(|| io::Error::other("Workshop file has no name"))?;
        Ok(std::fs::canonicalize(parent)?
            .join(name)
            .as_os_str()
            .encode_wide()
            .chain(Some(0))
            .collect())
    };
    let source = extended(source)?;
    let destination = extended(target)?;
    let mut state = Callback {
        cancellation,
        progress,
        copied: 0,
        panic: None,
    };
    // Both paths and the callback state outlive this synchronous native call.
    let ok = unsafe {
        CopyFileExW(
            source.as_ptr(),
            destination.as_ptr(),
            Some(update),
            (&raw mut state).cast(),
            std::ptr::null_mut(),
            COPY_FILE_FAIL_IF_EXISTS,
        )
    };
    if let Some(panic) = state.panic {
        resume_unwind(panic);
    }
    if ok == 0 {
        let error = io::Error::last_os_error();
        check_cancel(cancellation)?;
        return Err(error);
    }
    let bytes = std::fs::metadata(target)?.len();
    state
        .progress
        .advance(bytes.saturating_sub(state.copied), 0);
    Ok(bytes)
}

#[cfg(not(windows))]
fn copy_large(
    source: &Path,
    target: &Path,
    cancellation: &InstallCancellation,
    progress: &mut Progress<'_>,
) -> io::Result<u64> {
    use std::io::{Read, Write};
    let mut input = crate::steam_depot::open_read(source)?;
    let mut output = std::fs::File::create_new(target)?;
    let mut buffer = [0; 64 * 1024];
    let mut copied = 0;
    loop {
        check_cancel(cancellation)?;
        let bytes = input.read(&mut buffer)?;
        if bytes == 0 {
            break;
        }
        output.write_all(&buffer[..bytes])?;
        copied += bytes as u64;
        progress.advance(bytes as u64, 0);
    }
    output.set_permissions(input.metadata()?.permissions())?;
    Ok(copied)
}
