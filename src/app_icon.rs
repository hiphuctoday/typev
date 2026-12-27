//! Reading the icon of a program file.

use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Storage::FileSystem::FILE_FLAGS_AND_ATTRIBUTES;
use windows::Win32::UI::Shell::{SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON, SHGetFileInfoW};
use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, GetIconInfo, HICON, ICONINFO};
use windows::core::HSTRING;

/// RGBA pixels, top row first.
pub struct Pixels {
    pub width: usize,
    pub height: usize,
    pub rgba: Vec<u8>,
}

pub fn load(path: &str) -> Option<Pixels> {
    let mut info = SHFILEINFOW::default();
    unsafe {
        let found = SHGetFileInfoW(
            &HSTRING::from(path),
            FILE_FLAGS_AND_ATTRIBUTES(0),
            Some(&mut info),
            size_of::<SHFILEINFOW>() as u32,
            SHGFI_ICON | SHGFI_LARGEICON,
        );
        if found == 0 || info.hIcon.is_invalid() {
            return None;
        }
        let pixels = read_icon(info.hIcon);
        let _ = DestroyIcon(info.hIcon);
        pixels
    }
}

unsafe fn read_icon(icon: HICON) -> Option<Pixels> {
    unsafe {
        let mut parts = ICONINFO::default();
        GetIconInfo(icon, &mut parts).ok()?;
        let screen = GetDC(None);
        let pixels = read_bitmap(screen, parts.hbmColor);
        ReleaseDC(None, screen);
        let _ = DeleteObject(parts.hbmColor.into());
        let _ = DeleteObject(parts.hbmMask.into());
        pixels
    }
}

unsafe fn read_bitmap(dc: HDC, bitmap: HBITMAP) -> Option<Pixels> {
    let mut size = BITMAP::default();
    let wanted = size_of::<BITMAP>() as i32;
    let got = unsafe { GetObjectW(bitmap.into(), wanted, Some((&raw mut size).cast())) };
    if got == 0 || size.bmWidth <= 0 || size.bmHeight <= 0 {
        return None;
    }
    let (width, height) = (size.bmWidth as usize, size.bmHeight as usize);
    let mut format = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: size.bmWidth,
            // Negative means the top row comes first.
            biHeight: -size.bmHeight,
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut rgba = vec![0u8; width * height * 4];
    let rows = unsafe {
        GetDIBits(
            dc,
            bitmap,
            0,
            height as u32,
            Some(rgba.as_mut_ptr().cast()),
            &mut format,
            DIB_RGB_COLORS,
        )
    };
    if rows == 0 {
        return None;
    }
    // Old icons have no alpha at all; show them as solid.
    let solid = rgba.as_chunks::<4>().0.iter().all(|p| p[3] == 0);
    for p in rgba.as_chunks_mut::<4>().0 {
        p.swap(0, 2);
        if solid {
            p[3] = 255;
        }
    }
    Some(Pixels { width, height, rgba })
}

#[cfg(test)]
mod tests {
    #[test]
    fn reads_a_real_icon() {
        let windows = std::env::var("WINDIR").unwrap();
        let icon = super::load(&format!(r"{windows}\explorer.exe")).unwrap();
        assert_eq!(icon.rgba.len(), icon.width * icon.height * 4);
        assert!(icon.rgba.as_chunks::<4>().0.iter().any(|p| p[3] > 0));
        assert!(super::load(r"C:\no\such\file.exe").is_none());
    }
}
