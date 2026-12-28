//! Claim the default folder before any reader, writer, or socket can use it.

#![allow(unsafe_code)]

use crate::{Error, ErrorCode, commands::new_id, display_path};
use std::{
    ffi::c_void,
    fs, io,
    os::windows::{ffi::OsStrExt, fs::MetadataExt},
    path::{Component, Path, PathBuf, Prefix},
    ptr::null_mut,
};

const MARKER: &str = ".nesso-data";
const MARK: &[u8] = b"dev.nesso.next\n";
const OWNER_DACL: u32 = 1 | 4;

pub(super) fn open(path: PathBuf) -> Result<PathBuf, Error> {
    claim(&path).map_err(|why| {
        Error::because(ErrorCode::Disk, why, |reason| {
            format!(
                "Can't use {} ({reason}); set NESSO_DATA to another private folder",
                display_path(&path)
            )
        })
    })?;
    Ok(path)
}

fn claim(path: &Path) -> io::Result<()> {
    let profile = path.parent().ok_or_else(foreign)?;
    if !matches!(profile.components().next(), Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::Disk(_)))
        || profile.components().any(|c| c == Component::ParentDir)
    {
        return Err(foreign());
    }
    for ancestor in profile.ancestors().filter(|part| part.has_root()) {
        let meta = fs::symlink_metadata(ancestor)?;
        if !meta.is_dir() || meta.file_attributes() & 0x400 != 0 {
            return Err(foreign());
        }
    }
    let security = owner_security()?;
    if let Err(why) = fs::symlink_metadata(path) {
        if why.kind() != io::ErrorKind::NotFound {
            return Err(why);
        }
        let stage = profile.join(format!(
            ".nesso-{}.part",
            new_id().map_err(io::Error::other)?
        ));
        let wide_stage = wide(&stage);
        let attributes = SecurityAttributes {
            size: size_of::<SecurityAttributes>() as u32,
            descriptor: security.0,
            inherit: 0,
        };
        // SAFETY: NUL-terminated path and live SECURITY_ATTRIBUTES; creation is exclusive.
        status(unsafe { CreateDirectoryW(wide_stage.as_ptr(), &attributes) })?;
        let marker = stage.join(MARKER);
        let result = check(&stage, &security).and_then(|()| {
            use io::Write as _;
            let mut file = fs::File::create_new(&marker)?;
            file.write_all(MARK)?;
            file.sync_all()
        });
        // SAFETY: both paths are NUL-terminated. With flags=0 Windows never replaces a destination.
        let result = result.and_then(|()| {
            status(unsafe { MoveFileExW(wide_stage.as_ptr(), wide(path).as_ptr(), 0) })
        });
        if let Err(why) = result {
            fs::remove_file(marker).ok();
            fs::remove_dir(stage).ok();
            if why.kind() != io::ErrorKind::AlreadyExists {
                return Err(why);
            }
        }
    }
    check(path, &security)?;
    let marker = path.join(MARKER);
    let meta = fs::symlink_metadata(&marker).map_err(|_| foreign())?;
    if !meta.is_file()
        || meta.file_attributes() & 0x400 != 0
        || meta.len() != MARK.len() as u64
        || fs::read(marker)? != MARK
    {
        return Err(foreign());
    }
    Ok(())
}

fn foreign() -> io::Error {
    io::Error::other("it isn't a private Nesso data folder")
}

#[repr(C)]
struct SecurityAttributes {
    size: u32,
    descriptor: *mut c_void,
    inherit: i32,
}

fn owner_security() -> io::Result<Local> {
    let mut token = [0_usize; 24];
    let mut needed = 0;
    let (mut sid, mut descriptor) = (null_mut(), null_mut());
    // SAFETY: -4 is GetCurrentProcessToken's pseudo-handle. The aligned TOKEN_USER buffer
    // includes space for its SID, standard Windows limits are well below this size.
    unsafe {
        status(GetTokenInformation(
            -4_isize as _,
            1,
            token.as_mut_ptr().cast(),
            size_of_val(&token) as u32,
            &mut needed,
        ))?;
        status(ConvertSidToStringSidW(token[0] as _, &mut sid))?;
        let sid = Local(sid.cast()).text();
        let sddl: Vec<_> = format!("O:{sid}D:P(A;OICI;FA;;;{sid})")
            .encode_utf16()
            .chain([0])
            .collect();
        status(ConvertStringSecurityDescriptorToSecurityDescriptorW(
            sddl.as_ptr(),
            1,
            &mut descriptor,
            null_mut(),
        ))?;
    }
    Ok(Local(descriptor))
}

fn check(path: &Path, expected: &Local) -> io::Result<()> {
    let meta = fs::symlink_metadata(path)?;
    if !meta.is_dir() || meta.file_attributes() & 0x400 != 0 {
        return Err(foreign());
    }
    let mut actual = null_mut();
    // SAFETY: file-object security lookup with a NUL-terminated path and one writable result.
    let error = unsafe {
        GetNamedSecurityInfoW(
            wide(path).as_ptr(),
            1,
            OWNER_DACL,
            null_mut(),
            null_mut(),
            null_mut(),
            null_mut(),
            &mut actual,
        )
    };
    if error != 0 {
        return Err(io::Error::from_raw_os_error(error as i32));
    }
    let actual = Local(actual).sddl()?;
    // Omit Windows' inheritance bookkeeping; owner, protection, and ACEs must match.
    if actual.replace("D:PAI", "D:P").replace("D:PAR", "D:P") != expected.sddl()? {
        return Err(foreign());
    }
    Ok(())
}

struct Local(*mut c_void);

impl Local {
    fn text(&self) -> String {
        let start = self.0.cast::<u16>();
        // SAFETY: callers pass only a Win32-allocated, NUL-terminated UTF-16 string.
        unsafe {
            let len = (0..).take_while(|i| *start.add(*i) != 0).count();
            String::from_utf16_lossy(std::slice::from_raw_parts(start, len))
        }
    }

    fn sddl(&self) -> io::Result<String> {
        let mut text = null_mut();
        // SAFETY: self is a live security descriptor; Windows allocates the result.
        status(unsafe {
            ConvertSecurityDescriptorToStringSecurityDescriptorW(
                self.0,
                1,
                OWNER_DACL,
                &mut text,
                null_mut(),
            )
        })?;
        Ok(Local(text.cast()).text())
    }
}

impl Drop for Local {
    fn drop(&mut self) {
        // SAFETY: all Local allocations come from APIs documented to require LocalFree.
        unsafe { LocalFree(self.0) };
    }
}

fn wide(path: &Path) -> Vec<u16> {
    path.as_os_str().encode_wide().chain([0]).collect()
}

fn status(ok: i32) -> io::Result<()> {
    if ok == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreateDirectoryW(path: *const u16, attributes: *const SecurityAttributes) -> i32;
    fn MoveFileExW(source: *const u16, dest: *const u16, flags: u32) -> i32;
    fn LocalFree(memory: *mut c_void) -> *mut c_void;
}

#[link(name = "advapi32")]
unsafe extern "system" {
    fn GetTokenInformation(
        token: *mut c_void,
        kind: u32,
        info: *mut c_void,
        size: u32,
        needed: *mut u32,
    ) -> i32;
    fn ConvertSidToStringSidW(sid: *mut c_void, text: *mut *mut u16) -> i32;
    fn ConvertStringSecurityDescriptorToSecurityDescriptorW(
        text: *const u16,
        revision: u32,
        descriptor: *mut *mut c_void,
        bytes: *mut u32,
    ) -> i32;
    fn ConvertSecurityDescriptorToStringSecurityDescriptorW(
        descriptor: *mut c_void,
        revision: u32,
        flags: u32,
        text: *mut *mut u16,
        bytes: *mut u32,
    ) -> i32;
    fn GetNamedSecurityInfoW(
        path: *const u16,
        kind: u32,
        flags: u32,
        owner: *mut *mut c_void,
        group: *mut *mut c_void,
        dacl: *mut *mut c_void,
        sacl: *mut *mut c_void,
        descriptor: *mut *mut c_void,
    ) -> u32;
}
