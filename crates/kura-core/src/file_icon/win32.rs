use super::{IconCacheKey, IconRequest, ShellIconBitmap};
use std::ffi::OsStr;
use std::mem::size_of;
use std::os::windows::ffi::OsStrExt as _;
use std::ptr::{null, null_mut};
use std::sync::Mutex;
use windows_sys::Win32::Foundation::{RPC_E_CHANGED_MODE, S_FALSE, S_OK};
use windows_sys::Win32::Graphics::Gdi::{
    BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, DeleteObject, GetDC, GetDIBits,
    GetObjectW, HBITMAP, HDC, RGBQUAD, ReleaseDC,
};
use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_NORMAL;
use windows_sys::Win32::System::Com::{
    COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoUninitialize,
};
use windows_sys::Win32::UI::Shell::{
    SHFILEINFOW, SHGFI_ICON, SHGFI_SMALLICON, SHGFI_USEFILEATTRIBUTES, SHGetFileInfoW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{DestroyIcon, GetIconInfo, HICON, ICONINFO};

/// Upper bound on icon width/height in pixels to guard against malformed bitmap headers.
const MAX_ICON_DIMENSION: u32 = 1024;

/// Serializes `SHGetFileInfoW` calls across threads: Windows Shell's internal image list
/// initialization can race and return `0` when called concurrently from multiple threads.
static SHELL_ICON_LOCK: Mutex<()> = Mutex::new(());

/// Resolves a batch of file icon requests via `SHGetFileInfoW`, initializing COM once per batch.
pub(super) fn resolve_file_icons_batch(requests: &[IconRequest]) -> Vec<Option<ShellIconBitmap>> {
    if requests.is_empty() {
        return Vec::new();
    }

    let _guard = SHELL_ICON_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let _com = ComGuard::enter();
    let Some(screen_dc) = ScreenDc::acquire() else {
        tracing::warn!("GetDC(NULL) failed while resolving file icons");
        return vec![None; requests.len()];
    };

    requests
        .iter()
        .map(|request| resolve_single_icon(request, screen_dc.as_raw()))
        .collect()
}

struct ComGuard {
    should_uninitialize: bool,
}

impl ComGuard {
    fn enter() -> Self {
        #[expect(
            unsafe_code,
            reason = "SHGetFileInfoW requires COM initialization on worker threads"
        )]
        let hr = unsafe {
            CoInitializeEx(
                null(),
                (COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) as u32,
            )
        };
        let should_uninitialize = hr == S_OK || hr == S_FALSE;
        if !should_uninitialize && hr != RPC_E_CHANGED_MODE {
            tracing::debug!(
                hresult = format_args!("{hr:#010x}"),
                "CoInitializeEx returned unexpected HRESULT before SHGetFileInfoW"
            );
        }
        Self {
            should_uninitialize,
        }
    }
}

impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.should_uninitialize {
            #[expect(
                unsafe_code,
                reason = "Balanced CoUninitialize for ComGuard::enter on the same thread"
            )]
            unsafe {
                CoUninitialize();
            }
        }
    }
}

struct OwnedHicon(HICON);

impl Drop for OwnedHicon {
    fn drop(&mut self) {
        if !self.0.is_null() {
            #[expect(
                unsafe_code,
                reason = "Destroys HICON returned by SHGetFileInfoW to prevent GDI handle leaks"
            )]
            unsafe {
                DestroyIcon(self.0);
            }
        }
    }
}

struct OwnedIconInfo(ICONINFO);

impl Drop for OwnedIconInfo {
    fn drop(&mut self) {
        if !self.0.hbmColor.is_null() {
            #[expect(
                unsafe_code,
                reason = "Deletes color HBITMAP created by GetIconInfo to prevent GDI handle leaks"
            )]
            unsafe {
                DeleteObject(self.0.hbmColor);
            }
        }
        if !self.0.hbmMask.is_null() {
            #[expect(
                unsafe_code,
                reason = "Deletes mask HBITMAP created by GetIconInfo to prevent GDI handle leaks"
            )]
            unsafe {
                DeleteObject(self.0.hbmMask);
            }
        }
    }
}

struct ScreenDc(HDC);

impl ScreenDc {
    fn acquire() -> Option<Self> {
        #[expect(
            unsafe_code,
            reason = "Acquires screen DC for GetDIBits icon pixel extraction"
        )]
        let dc = unsafe { GetDC(null_mut()) };
        if dc.is_null() { None } else { Some(Self(dc)) }
    }

    fn as_raw(&self) -> HDC {
        self.0
    }
}

impl Drop for ScreenDc {
    fn drop(&mut self) {
        if !self.0.is_null() {
            #[expect(unsafe_code, reason = "Releases screen DC acquired by GetDC(NULL)")]
            unsafe {
                ReleaseDC(null_mut(), self.0);
            }
        }
    }
}

fn resolve_single_icon(request: &IconRequest, dc: HDC) -> Option<ShellIconBitmap> {
    let hicon = fetch_hicon(request)?;
    extract_hicon_bitmap(hicon.0, dc)
}

fn fetch_hicon(request: &IconRequest) -> Option<OwnedHicon> {
    let (wide_path, file_attrs, flags) = match &request.key {
        IconCacheKey::Extension(ext) => {
            let synthetic = format!("file.{ext}");
            (
                to_wide_null(OsStr::new(&synthetic)),
                FILE_ATTRIBUTE_NORMAL,
                SHGFI_ICON | SHGFI_SMALLICON | SHGFI_USEFILEATTRIBUTES,
            )
        }
        IconCacheKey::NoExtension => (
            to_wide_null(OsStr::new("file")),
            FILE_ATTRIBUTE_NORMAL,
            SHGFI_ICON | SHGFI_SMALLICON | SHGFI_USEFILEATTRIBUTES,
        ),
        IconCacheKey::Path(_) => (
            to_wide_null(request.path.as_os_str()),
            0,
            SHGFI_ICON | SHGFI_SMALLICON,
        ),
    };

    let mut info = SHFILEINFOW {
        hIcon: null_mut(),
        iIcon: 0,
        dwAttributes: 0,
        szDisplayName: [0; 260],
        szTypeName: [0; 80],
    };

    let info_size = u32::try_from(size_of::<SHFILEINFOW>()).ok()?;
    #[expect(
        unsafe_code,
        reason = "Queries Windows Shell for the file or extension HICON via SHGetFileInfoW"
    )]
    let result = unsafe {
        SHGetFileInfoW(
            wide_path.as_ptr(),
            file_attrs,
            &raw mut info,
            info_size,
            flags,
        )
    };
    if result == 0 || info.hIcon.is_null() {
        return None;
    }

    Some(OwnedHicon(info.hIcon))
}

fn extract_hicon_bitmap(hicon: HICON, dc: HDC) -> Option<ShellIconBitmap> {
    let mut raw_info = ICONINFO {
        fIcon: 0,
        xHotspot: 0,
        yHotspot: 0,
        hbmMask: null_mut(),
        hbmColor: null_mut(),
    };

    #[expect(
        unsafe_code,
        reason = "Retrieves color and mask HBITMAP handles from a valid HICON"
    )]
    let ok = unsafe { GetIconInfo(hicon, &raw mut raw_info) };
    if ok == 0 {
        return None;
    }
    let info = OwnedIconInfo(raw_info);

    if !info.0.hbmColor.is_null() {
        extract_color_icon(dc, info.0.hbmColor, info.0.hbmMask)
    } else if !info.0.hbmMask.is_null() {
        extract_monochrome_icon(dc, info.0.hbmMask)
    } else {
        None
    }
}

fn extract_color_icon(dc: HDC, hbm_color: HBITMAP, hbm_mask: HBITMAP) -> Option<ShellIconBitmap> {
    let (width, height) = bitmap_dimensions(hbm_color)?;
    let mut bgra = read_top_down_bgra(dc, hbm_color, width, height)?;

    // Legacy 1-bit-mask icons have all-zero alpha bytes in hbmColor and rely on hbmMask
    // (0x00 = opaque, 0xFF = transparent) for transparency.
    let has_alpha = bgra.as_chunks::<4>().0.iter().any(|px| px[3] != 0);
    if !has_alpha && !hbm_mask.is_null() {
        let mask_bgra = read_top_down_bgra(dc, hbm_mask, width, height);
        apply_legacy_mask(&mut bgra, mask_bgra.as_deref());
    }

    ShellIconBitmap::new(width, height, bgra)
}

fn apply_legacy_mask(bgra: &mut [u8], mask_bgra: Option<&[u8]>) {
    if let Some(mask_bgra) = mask_bgra {
        for (color_px, mask_px) in bgra
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(mask_bgra.as_chunks::<4>().0.iter())
        {
            if mask_px[0] == 0 {
                color_px[3] = 255;
            } else {
                *color_px = [0, 0, 0, 0];
            }
        }
    } else {
        for color_px in bgra.as_chunks_mut::<4>().0 {
            color_px[3] = 255;
        }
    }
}

fn extract_monochrome_icon(dc: HDC, hbm_mask: HBITMAP) -> Option<ShellIconBitmap> {
    let (width, full_height) = bitmap_dimensions(hbm_mask)?;
    let height = full_height / 2;
    if height == 0 {
        return None;
    }

    let mask_bgra = read_top_down_bgra(dc, hbm_mask, width, full_height)?;
    decode_monochrome_mask(&mask_bgra, width, height)
}

fn decode_monochrome_mask(mask_bgra: &[u8], width: u32, height: u32) -> Option<ShellIconBitmap> {
    let pixel_count = usize::try_from(width)
        .ok()?
        .checked_mul(usize::try_from(height).ok()?)?;
    let half_bytes = pixel_count.checked_mul(4)?;
    if mask_bgra.len() < half_bytes.checked_mul(2)? {
        return None;
    }

    let (and_half, xor_half) = mask_bgra.split_at(half_bytes);
    let mut bgra = vec![0u8; half_bytes];
    for ((out_px, and_px), xor_px) in bgra
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip(and_half.as_chunks::<4>().0.iter())
        .zip(xor_half.as_chunks::<4>().0.iter())
    {
        let and_opaque = and_px[0] == 0;
        let xor_set = xor_px[0] != 0;
        *out_px = match (and_opaque, xor_set) {
            (true, false) => [0, 0, 0, 255],
            (_, true) => [255, 255, 255, 255],
            (false, false) => [0, 0, 0, 0],
        };
    }

    ShellIconBitmap::new(width, height, bgra)
}

fn bitmap_dimensions(hbm: HBITMAP) -> Option<(u32, u32)> {
    let mut bmp = BITMAP {
        bmType: 0,
        bmWidth: 0,
        bmHeight: 0,
        bmWidthBytes: 0,
        bmPlanes: 0,
        bmBitsPixel: 0,
        bmBits: null_mut(),
    };
    let bmp_size = i32::try_from(size_of::<BITMAP>()).ok()?;

    #[expect(
        unsafe_code,
        reason = "Queries BITMAP dimensions of an HBITMAP owned by OwnedIconInfo"
    )]
    let written = unsafe { GetObjectW(hbm, bmp_size, (&raw mut bmp).cast()) };
    if written <= 0 {
        return None;
    }

    let width = u32::try_from(bmp.bmWidth).ok()?;
    let height = u32::try_from(bmp.bmHeight).ok()?;
    if width == 0 || height == 0 || width > MAX_ICON_DIMENSION || height > MAX_ICON_DIMENSION {
        return None;
    }
    Some((width, height))
}

fn read_top_down_bgra(dc: HDC, hbm: HBITMAP, width: u32, height: u32) -> Option<Vec<u8>> {
    let byte_len = usize::try_from(width)
        .ok()?
        .checked_mul(usize::try_from(height).ok()?)?
        .checked_mul(4)?;
    let mut bgra = vec![0u8; byte_len];

    let header_size = u32::try_from(size_of::<BITMAPINFOHEADER>()).ok()?;
    let bi_width = i32::try_from(width).ok()?;
    let bi_height = i32::try_from(height).ok()?.checked_neg()?;

    let mut bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: header_size,
            biWidth: bi_width,
            biHeight: bi_height,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            biSizeImage: 0,
            biXPelsPerMeter: 0,
            biYPelsPerMeter: 0,
            biClrUsed: 0,
            biClrImportant: 0,
        },
        bmiColors: [RGBQUAD {
            rgbBlue: 0,
            rgbGreen: 0,
            rgbRed: 0,
            rgbReserved: 0,
        }],
    };

    #[expect(
        unsafe_code,
        reason = "Copies 32bpp top-down BGRA pixels from HBITMAP into an appropriately sized buffer"
    )]
    let scanlines = unsafe {
        GetDIBits(
            dc,
            hbm,
            0,
            height,
            bgra.as_mut_ptr().cast(),
            &raw mut bmi,
            DIB_RGB_COLORS,
        )
    };
    if scanlines == 0 {
        return None;
    }

    Some(bgra)
}

fn to_wide_null(os: &OsStr) -> Vec<u16> {
    os.encode_wide().chain(std::iter::once(0)).collect()
}

#[cfg(test)]
mod tests {
    use super::{apply_legacy_mask, decode_monochrome_mask, resolve_file_icons_batch};
    use crate::file_icon::{IconCacheKey, IconRequest};
    use std::path::PathBuf;
    use windows_sys::Win32::System::Threading::{
        GR_GDIOBJECTS, GetCurrentProcess, GetGuiResources,
    };

    fn current_gdi_object_count() -> u32 {
        #[expect(
            unsafe_code,
            reason = "Test queries process GDI handle count via GetGuiResources to detect leaks"
        )]
        unsafe {
            GetGuiResources(GetCurrentProcess(), GR_GDIOBJECTS)
        }
    }

    #[test]
    fn empty_batch_returns_empty_without_shell_calls() {
        assert_eq!(resolve_file_icons_batch(&[]), Vec::new());
    }

    #[test]
    fn apply_legacy_mask_sets_opaque_and_clears_transparent_pixels() {
        let mut color = vec![10, 20, 30, 0, 40, 50, 60, 0];
        let mask = vec![0, 0, 0, 0, 255, 255, 255, 0];
        apply_legacy_mask(&mut color, Some(&mask));
        assert_eq!(color, vec![10, 20, 30, 255, 0, 0, 0, 0]);

        let mut fallback = vec![1, 2, 3, 0, 4, 5, 6, 0];
        apply_legacy_mask(&mut fallback, None);
        assert_eq!(fallback, vec![1, 2, 3, 255, 4, 5, 6, 255]);
    }

    #[test]
    fn decode_monochrome_mask_handles_all_and_xor_combinations_and_short_buffers() {
        // 2x2 icon -> 4 pixels in AND half + 4 pixels in XOR half (32 bytes total).
        let mask = vec![
            // AND half: opaque, opaque, transparent, transparent
            0, 0, 0, 0, 0, 0, 0, 0, 255, 255, 255, 0, 255, 255, 255, 0,
            // XOR half: 0, 255, 0, 255
            0, 0, 0, 0, 255, 255, 255, 0, 0, 0, 0, 0, 255, 255, 255, 0,
        ];
        let bmp = decode_monochrome_mask(&mask, 2, 2).expect("valid 2x2 monochrome bitmap");
        assert_eq!(
            bmp.bgra(),
            &[
                0, 0, 0, 255, // opaque black
                255, 255, 255, 255, // opaque white
                0, 0, 0, 0, // transparent
                255, 255, 255, 255, // inverted -> white
            ]
        );

        assert!(decode_monochrome_mask(&mask[..16], 2, 2).is_none());
    }

    #[test]
    fn resolves_extension_no_extension_and_executable_icons_on_windows() {
        let exe_path = std::env::current_exe().expect("current test executable path");
        let requests = vec![
            IconRequest::for_file(PathBuf::from("notes.txt")),
            IconRequest::for_file(PathBuf::from("Makefile")),
            IconRequest::for_file(exe_path),
        ];

        let results = resolve_file_icons_batch(&requests);
        assert_eq!(results.len(), 3);

        for (ix, result) in results.into_iter().enumerate() {
            let bmp = result.unwrap_or_else(|| panic!("expected icon for request #{ix}"));
            assert!(bmp.width() >= 16, "unexpected narrow width {}", bmp.width());
            assert!(
                bmp.height() >= 16,
                "unexpected short height {}",
                bmp.height()
            );
            assert!(
                bmp.bgra().as_chunks::<4>().0.iter().any(|px| px[3] != 0),
                "expected at least one non-transparent pixel for request #{ix}"
            );
        }
    }

    #[test]
    fn returns_none_for_missing_path_scoped_file() {
        let temp = tempfile::tempdir().expect("tempdir");
        let missing = temp.path().join("does_not_exist.exe");
        let req = IconRequest::for_file(missing);
        assert!(matches!(req.key, IconCacheKey::Path(_)));

        let results = resolve_file_icons_batch(&[req]);
        assert_eq!(results, vec![None]);
    }

    #[test]
    fn repeated_icon_extraction_does_not_leak_gdi_handles() {
        let exe_path = std::env::current_exe().expect("current test executable path");
        let requests = vec![
            IconRequest::for_file(PathBuf::from("doc.txt")),
            IconRequest::for_file(PathBuf::from("data.json")),
            IconRequest::for_file(exe_path),
        ];

        // Warm up Windows Shell internal caches before sampling baseline GDI count.
        let warmup = resolve_file_icons_batch(&requests);
        for (req, res) in requests.iter().zip(warmup.iter()) {
            assert!(res.is_some(), "warmup failed for {req:?}");
        }

        let before = current_gdi_object_count();
        for _ in 0..80 {
            let batch = resolve_file_icons_batch(&requests);
            assert!(batch.iter().all(Option::is_some));
        }
        let after = current_gdi_object_count();

        // 80 * 3 = 240 HICONs (720 GDI handles if HICON + hbmColor + hbmMask leaked).
        // Allow at most tiny OS background noise while catching any systematic leak.
        assert!(
            after <= before + 4,
            "GDI handle leak detected: before={before}, after={after}"
        );
    }

    #[test]
    fn resolves_real_ico_file_and_handles_concurrent_batches_safely() {
        // Minimal valid 1x1 32bpp ICO (ICONDIR 6B + ICONDIRENTRY 16B + BITMAPINFOHEADER 40B + 4B XOR + 4B AND).
        #[rustfmt::skip]
        const MINIMAL_ICO: &[u8] = &[
            // ICONDIR: reserved=0, type=1 (icon), count=1
            0, 0, 1, 0, 1, 0,
            // ICONDIRENTRY: 1x1, 0 colors, reserved=0, planes=1, bpp=32, size=48, offset=22
            1, 1, 0, 0, 1, 0, 32, 0, 48, 0, 0, 0, 22, 0, 0, 0,
            // BITMAPINFOHEADER: size=40, w=1, h=2 (XOR+AND), planes=1, bpp=32, BI_RGB=0
            40, 0, 0, 0, 1, 0, 0, 0, 2, 0, 0, 0, 1, 0, 32, 0,
            0, 0, 0, 0, 8, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
            0, 0, 0, 0, 0, 0, 0, 0,
            // XOR pixel (BGRA: opaque blue) + AND mask row (4-byte padded, 0 = opaque)
            255, 0, 0, 255, 0, 0, 0, 0,
        ];

        let temp = tempfile::tempdir().expect("tempdir");
        let ico_path = temp.path().join("sample.ico");
        std::fs::write(&ico_path, MINIMAL_ICO).expect("write sample.ico");

        let ico_req = IconRequest::for_file(ico_path.clone());
        assert!(matches!(ico_req.key, IconCacheKey::Path(_)));
        let ico_result = resolve_file_icons_batch(&[ico_req]);
        let bmp = ico_result
            .into_iter()
            .next()
            .flatten()
            .expect("expected icon for valid .ico file");
        assert!(bmp.width() >= 16 && bmp.height() >= 16);

        // Concurrent threads calling SHGetFileInfoW must all succeed via SHELL_ICON_LOCK.
        let handles: Vec<_> = (0..4)
            .map(|_| {
                let ico_path = ico_path.clone();
                std::thread::spawn(move || {
                    let requests = vec![
                        IconRequest::for_file(PathBuf::from("concurrent.txt")),
                        IconRequest::for_file(ico_path),
                    ];
                    for _ in 0..10 {
                        let results = resolve_file_icons_batch(&requests);
                        assert!(
                            results.iter().all(Option::is_some),
                            "concurrent SHGetFileInfoW batch returned None"
                        );
                    }
                })
            })
            .collect();

        for handle in handles {
            handle.join().expect("worker thread panicked");
        }
    }
}
