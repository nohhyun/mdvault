//! The macOS file calls that the standard library doesn't offer.

use std::ffi::CString;
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

fn c_path(path: &Path) -> io::Result<CString> {
    Ok(CString::new(path.as_os_str().as_bytes())?)
}

fn check(result: libc::c_int) -> io::Result<()> {
    if result == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

fn renamex(from: &Path, to: &Path, flags: libc::c_uint) -> io::Result<()> {
    let (from, to) = (c_path(from)?, c_path(to)?);
    // SAFETY: both pointers are valid, NUL-terminated strings for the whole call.
    check(unsafe { libc::renamex_np(from.as_ptr(), to.as_ptr(), flags) })
}

/// Atomically exchanges two files.
pub fn swap(a: &Path, b: &Path) -> io::Result<()> {
    renamex(a, b, libc::RENAME_SWAP)
}

/// Atomically renames, failing with `AlreadyExists` if `to` exists.
pub fn rename_new(from: &Path, to: &Path) -> io::Result<()> {
    renamex(from, to, libc::RENAME_EXCL)
}

/// True if the volume doesn't have the requested kind of rename.
pub fn unsupported(error: &io::Error) -> bool {
    matches!(error.raw_os_error(), Some(libc::ENOTSUP | libc::EINVAL))
}

/// The name as stored on disk, which can differ from the one asked for in case or
/// Unicode form. Doesn't open the file, so it never triggers a download.
pub fn stored_name(path: &Path) -> io::Result<String> {
    #[repr(C, packed(4))]
    struct Reply {
        length: u32,
        name: libc::attrreference_t,
        text: [u8; 1024],
    }
    let path = c_path(path)?;
    let mut wanted = libc::attrlist {
        bitmapcount: libc::ATTR_BIT_MAP_COUNT,
        reserved: 0,
        commonattr: libc::ATTR_CMN_NAME,
        volattr: 0,
        dirattr: 0,
        fileattr: 0,
        forkattr: 0,
    };
    let empty = libc::attrreference_t {
        attr_dataoffset: 0,
        attr_length: 0,
    };
    let mut reply = Reply {
        length: 0,
        name: empty,
        text: [0; 1024],
    };
    // SAFETY: the reply buffer is writable for the size passed, and the kernel never
    // writes beyond that size.
    check(unsafe {
        libc::getattrlist(
            path.as_ptr(),
            (&raw mut wanted).cast(),
            (&raw mut reply).cast(),
            size_of::<Reply>(),
            libc::FSOPT_NOFOLLOW as _,
        )
    })?;
    // The offset counts from the reference itself, which the text directly follows.
    let name = reply.name;
    let start = name.attr_dataoffset as usize - size_of::<libc::attrreference_t>();
    let end = start + (name.attr_length as usize).saturating_sub(1);
    let text = reply
        .text
        .get(start..end)
        .ok_or(io::ErrorKind::InvalidData)?;
    String::from_utf8(text.to_vec()).map_err(|_| io::ErrorKind::InvalidData.into())
}

/// Copies permissions, access lists and extended attributes (Finder tags and so on).
pub fn copy_metadata(from: &Path, to: &Path) -> io::Result<()> {
    let (from, to) = (c_path(from)?, c_path(to)?);
    // SAFETY: valid strings, and a null state is allowed.
    check(unsafe {
        libc::copyfile(
            from.as_ptr(),
            to.as_ptr(),
            std::ptr::null_mut(),
            libc::COPYFILE_METADATA,
        )
    })
}
