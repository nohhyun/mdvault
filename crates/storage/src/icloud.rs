//! Keeping background work from downloading iCloud files.

use std::fs::Metadata;
use std::os::darwin::fs::MetadataExt;

const SF_DATALESS: u32 = 0x4000_0000;

const IOPOL_TYPE_VFS_MATERIALIZE_DATALESS_FILES: libc::c_int = 3;
const IOPOL_SCOPE_THREAD: libc::c_int = 1;
const IOPOL_MATERIALIZE_DATALESS_FILES_OFF: libc::c_int = 1;

unsafe extern "C" {
    fn getiopolicy_np(iotype: libc::c_int, scope: libc::c_int) -> libc::c_int;
    fn setiopolicy_np(iotype: libc::c_int, scope: libc::c_int, policy: libc::c_int) -> libc::c_int;
}

/// True if the content is in iCloud but not on this Mac.
pub fn is_placeholder(meta: &Metadata) -> bool {
    meta.st_flags() & SF_DATALESS != 0
}

/// While this exists, reading a placeholder on this thread fails instead of downloading it.
/// The check for `is_placeholder` alone would leave a gap in which iCloud evicts the file.
pub struct NoDownloads {
    previous: libc::c_int,
    /// The setting belongs to one thread, so the guard must stay there.
    _not_send: std::marker::PhantomData<*const ()>,
}

impl NoDownloads {
    pub fn on_this_thread() -> Self {
        // SAFETY: plain integer arguments; affects only this thread's I/O policy.
        let previous = unsafe {
            let previous = getiopolicy_np(
                IOPOL_TYPE_VFS_MATERIALIZE_DATALESS_FILES,
                IOPOL_SCOPE_THREAD,
            );
            setiopolicy_np(
                IOPOL_TYPE_VFS_MATERIALIZE_DATALESS_FILES,
                IOPOL_SCOPE_THREAD,
                IOPOL_MATERIALIZE_DATALESS_FILES_OFF,
            );
            previous
        };
        Self {
            previous: previous.max(0),
            _not_send: std::marker::PhantomData,
        }
    }
}

impl Drop for NoDownloads {
    fn drop(&mut self) {
        // SAFETY: as above; restores the earlier value.
        unsafe {
            setiopolicy_np(
                IOPOL_TYPE_VFS_MATERIALIZE_DATALESS_FILES,
                IOPOL_SCOPE_THREAD,
                self.previous,
            );
        }
    }
}
