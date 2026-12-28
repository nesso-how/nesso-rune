//! The user's PATH, without expanding or re-encoding existing entries.

#![allow(unsafe_code)]

use super::Link;
use crate::Error;
use rune_core::{
    com::HResult,
    win_reg::{CURRENT_USER, RegKey},
};
use std::{io, os::windows::ffi::OsStrExt, path::Path};

const PATH: &str = "Path";
const SZ: u32 = 1;
const EXPAND_SZ: u32 = 2;

fn read_path(key: &RegKey) -> io::Result<(u32, Vec<u16>)> {
    let value = match key.get_value(PATH) {
        Err(why) if why == HResult::from_win32(2) => return Ok((EXPAND_SZ, Vec::new())),
        value => value.map_err(reg_error)?,
    };
    if !matches!(value.ty, SZ | EXPAND_SZ) || value.bytes.len() % 2 != 0 {
        return Err(io::Error::other("The user Path must be a Windows string"));
    }
    let mut units: Vec<_> = value
        .bytes
        .chunks_exact(2)
        .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
        .collect();
    while units.last() == Some(&0) {
        units.pop();
    }
    if units.contains(&0) {
        return Err(io::Error::other("The user Path contains a NUL character"));
    }
    Ok((value.ty, units))
}

fn reg_error(why: HResult) -> io::Error {
    io::Error::other(format!("Couldn't read or change the user Path ({why})"))
}

fn entries(path: &[u16]) -> impl Iterator<Item = &[u16]> {
    path.split(|&unit| unit == b';' as u16)
        .take(if path.is_empty() { 0 } else { usize::MAX })
}

pub fn read(folder: &Path) -> Result<Link, Error> {
    let key = match CURRENT_USER.open_read("Environment") {
        Err(why) if why == HResult::from_win32(2) => return Ok(Link::Missing),
        key => key.map_err(reg_error)?,
    };
    let (_, path) = read_path(&key)?;
    let entry: Vec<_> = folder.as_os_str().encode_wide().collect();
    Ok(if entries(&path).any(|part| part == entry) {
        Link::Here(folder.to_owned())
    } else {
        Link::Missing
    })
}

pub fn change(folder: &Path, install: bool) -> Result<(), Error> {
    let key = CURRENT_USER
        .create_write("Environment")
        .map_err(reg_error)?;
    let (ty, path) = read_path(&key)?;
    let entry: Vec<_> = folder.as_os_str().encode_wide().collect();
    let mut parts: Vec<_> = entries(&path).collect();
    match (install, parts.iter().rposition(|&part| part == entry)) {
        (false, Some(index)) => {
            parts.remove(index);
        }
        (true, None) => {
            if entry.contains(&(b';' as u16)) || (ty == EXPAND_SZ && entry.contains(&(b'%' as u16)))
            {
                return Err(io::Error::other(
                    "Install Nesso in a folder without ; or % to add it to Path",
                )
                .into());
            }
            parts.push(&entry);
        }
        _ => return Ok(()),
    }
    let next = parts.join(&[b';' as u16][..]);
    let bytes: Vec<_> = next
        .into_iter()
        .chain([0])
        .flat_map(u16::to_le_bytes)
        .collect();
    key.set_bytes(PATH, ty, &bytes).map_err(reg_error)?;
    let environment: Vec<_> = "Environment".encode_utf16().chain([0]).collect();
    // SAFETY: HWND_BROADCAST, WM_SETTINGCHANGE, and a live NUL-terminated setting name.
    unsafe {
        SendMessageTimeoutW(
            0xffff,
            0x001a,
            0,
            environment.as_ptr() as isize,
            2,
            250,
            std::ptr::null_mut(),
        );
    }
    Ok(())
}

#[link(name = "user32")]
unsafe extern "system" {
    fn SendMessageTimeoutW(
        window: isize,
        message: u32,
        wparam: usize,
        lparam: isize,
        flags: u32,
        timeout: u32,
        result: *mut usize,
    ) -> isize;
}
