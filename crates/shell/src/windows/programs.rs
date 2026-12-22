//! Programs that can open a file.

use std::{io, os::windows::ffi::OsStrExt, path::Path, thread};

use windows::{
    Win32::{
        Foundation::ERROR_CANCELLED,
        Graphics::Gdi::{
            BI_RGB, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, DeleteObject, GetDC, GetDIBits,
            HBITMAP, ReleaseDC,
        },
        Storage::FileSystem::FILE_FLAGS_AND_ATTRIBUTES,
        System::Com::CoTaskMemFree,
        UI::{
            Shell::{
                ASSOC_FILTER_NONE, IAssocHandler, OAIF_ALLOW_REGISTRATION, OAIF_EXEC, OPENASINFO,
                SHAssocEnumHandlers, SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON, SHGetFileInfoW,
                SHOpenWithDialog,
            },
            WindowsAndMessaging::{DestroyIcon, GetIconInfo, HICON, ICONINFO},
        },
    },
    core::{HRESULT, PCWSTR, PWSTR},
};

use super::{Ole, handle, join};
use crate::{Program, Window};

/// Side of an icon, in pixels.
const ICON_SIZE: u16 = 32;
const BYTES_PER_PIXEL: u32 = 4;

pub(crate) fn open_with(window: Window, file: &Path) -> io::Result<()> {
    let file: Vec<u16> = file.as_os_str().encode_wide().chain([0]).collect();
    // The dialog needs an apartment, and to block without stopping the window.
    join(thread::scope(|scope| {
        scope
            .spawn(|| {
                let _ole = Ole::initialize()?;
                let request = OPENASINFO {
                    pcszFile: PCWSTR(file.as_ptr()),
                    pcszClass: PCWSTR::null(),
                    oaifInFlags: OAIF_ALLOW_REGISTRATION | OAIF_EXEC,
                };
                // SAFETY: `request` and the path it points to outlive the call.
                match unsafe { SHOpenWithDialog(Some(handle(window)), &raw const request) } {
                    Err(error) if error.code() == HRESULT::from_win32(ERROR_CANCELLED.0) => Ok(()),
                    result => result,
                }
            })
            .join()
    }))
}

pub(crate) fn programs_for(extension: &str) -> io::Result<Vec<Program>> {
    let extension: Vec<u16> = extension.encode_utf16().chain([0]).collect();
    let mut programs = join(thread::scope(|scope| {
        scope
            .spawn(|| {
                let _ole = Ole::initialize()?;
                list(PCWSTR(extension.as_ptr()))
            })
            .join()
    }))?;
    programs.sort_by_key(|program| (!program.recommended, program.name.to_lowercase()));
    let mut seen = std::collections::HashSet::new();
    programs.retain(|program| seen.insert(program.path.as_os_str().to_ascii_lowercase()));
    Ok(programs)
}

fn list(extension: PCWSTR) -> windows::core::Result<Vec<Program>> {
    // SAFETY: `extension` ends in zero and outlives the call.
    let handlers = unsafe { SHAssocEnumHandlers(extension, ASSOC_FILTER_NONE) }?;
    let mut programs = Vec::new();
    loop {
        let mut next = [None];
        // SAFETY: the array is valid for writing, and its length is known.
        if unsafe { handlers.Next(&mut next, None) }.is_err() {
            break;
        }
        let [Some(handler)] = next else { break };
        programs.extend(describe(&handler));
    }
    Ok(programs)
}

/// Describes a program, unless it cannot be started by its path, as happens
/// with those of the Microsoft Store.
fn describe(handler: &IAssocHandler) -> Option<Program> {
    // SAFETY: the texts belong to the caller, and `take` releases them.
    let (path, name) = unsafe {
        (
            take(handler.GetName().ok()?),
            take(handler.GetUIName().ok()?),
        )
    };
    let path = std::path::PathBuf::from(path?);
    if !path.is_absolute() || !path.is_file() || is_versioned(&path) {
        return None;
    }
    Some(Program {
        name: name?,
        // SAFETY: it has no preconditions.
        recommended: unsafe { handler.IsRecommended() }.is_ok(),
        icon: icon(&path),
        path,
    })
}

/// Programs of the Microsoft Store move to another folder with each update, so
/// their paths are not worth remembering.
fn is_versioned(path: &Path) -> bool {
    std::env::var_os("ProgramFiles")
        .is_some_and(|folder| path.starts_with(Path::new(&folder).join("WindowsApps")))
}

/// Copies a text that has to be released.
///
/// # Safety
///
/// It has to come from the shell, end in zero and not be used again.
unsafe fn take(text: PWSTR) -> Option<String> {
    // SAFETY: as the caller promises.
    unsafe {
        let copy = text.to_string().ok();
        CoTaskMemFree(Some(text.as_ptr().cast()));
        copy
    }
}

fn icon(program: &Path) -> Option<Vec<u8>> {
    let path: Vec<u16> = program.as_os_str().encode_wide().chain([0]).collect();
    let mut info = SHFILEINFOW::default();
    let size = u32::try_from(size_of::<SHFILEINFOW>()).ok()?;
    // SAFETY: `path` ends in zero, and `info` is valid for writing `size` bytes.
    let found = unsafe {
        SHGetFileInfoW(
            PCWSTR(path.as_ptr()),
            FILE_FLAGS_AND_ATTRIBUTES(0),
            Some(&raw mut info),
            size,
            SHGFI_ICON | SHGFI_LARGEICON,
        )
    };
    if found == 0 || info.hIcon.is_invalid() {
        return None;
    }
    let image = pixels(info.hIcon).map(|pixels| bmp(&pixels));
    // SAFETY: the icon belongs to the caller, and is not used again.
    let _ = unsafe { DestroyIcon(info.hIcon) };
    image
}

/// Reads an icon as rows of blue, green, red and alpha, from the bottom up.
fn pixels(icon: HICON) -> Option<Vec<u8>> {
    let mut parts = ICONINFO::default();
    // SAFETY: `parts` is valid for writing.
    unsafe { GetIconInfo(icon, &raw mut parts) }.ok()?;
    let read = read_bitmap(parts.hbmColor);
    // SAFETY: both bitmaps belong to the caller, and are not used again.
    unsafe {
        let _ = DeleteObject(parts.hbmColor.into());
        let _ = DeleteObject(parts.hbmMask.into());
    }
    read
}

fn read_bitmap(bitmap: HBITMAP) -> Option<Vec<u8>> {
    let side = u32::from(ICON_SIZE);
    let mut header = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: u32::try_from(size_of::<BITMAPINFOHEADER>()).ok()?,
            biWidth: ICON_SIZE.into(),
            biHeight: ICON_SIZE.into(),
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..BITMAPINFOHEADER::default()
        },
        ..BITMAPINFO::default()
    };
    let mut pixels = vec![0; usize::try_from(side * side * BYTES_PER_PIXEL).ok()?];
    // SAFETY: `pixels` has room for every row that `header` describes.
    let rows = unsafe {
        let screen = GetDC(None);
        let rows = GetDIBits(
            screen,
            bitmap,
            0,
            side,
            Some(pixels.as_mut_ptr().cast()),
            &raw mut header,
            DIB_RGB_COLORS,
        );
        ReleaseDC(None, screen);
        rows
    };
    // Old icons keep their transparency somewhere else, and would be invisible.
    let visible = pixels.iter().skip(3).step_by(4).any(|&alpha| alpha > 0);
    (rows == i32::from(ICON_SIZE) && visible).then_some(pixels)
}

/// Wraps the pixels of an icon in a format that browsers can show.
fn bmp(pixels: &[u8]) -> Vec<u8> {
    const FILE_HEADER: u32 = 14;
    /// The first version of the header with a mask for transparency.
    const IMAGE_HEADER: u32 = 108;
    const BIT_FIELDS: u32 = 3;
    const MASKS: [u32; 4] = [0x00ff_0000, 0x0000_ff00, 0x0000_00ff, 0xff00_0000];
    /// "sRGB", as a number.
    const COLOR_SPACE: u32 = 0x7352_4742;

    let side = u32::from(ICON_SIZE);
    let length = side * side * BYTES_PER_PIXEL;
    let offset = FILE_HEADER + IMAGE_HEADER;
    let mut image = b"BM".to_vec();
    for value in [offset + length, 0, offset, IMAGE_HEADER, side, side] {
        image.extend(value.to_le_bytes());
    }
    image.extend(1_u16.to_le_bytes());
    image.extend(32_u16.to_le_bytes());
    for value in [BIT_FIELDS, length, 0, 0, 0, 0] {
        image.extend(value.to_le_bytes());
    }
    for value in MASKS.into_iter().chain([COLOR_SPACE]) {
        image.extend(value.to_le_bytes());
    }
    image.resize(offset as usize, 0);
    image.extend(pixels);
    image
}

#[cfg(test)]
mod tests {
    #![expect(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn image_should_have_the_size_it_declares() {
        let image = bmp(&[0; 32 * 32 * 4]);
        let declared = u32::from_le_bytes(image[2..6].try_into().unwrap());
        assert_eq!(image.len(), declared as usize);
    }

    #[test]
    fn programs_should_exist() {
        let programs = programs_for(".txt").unwrap();
        assert!(programs.iter().all(|program| program.path.is_file()));
    }
}
