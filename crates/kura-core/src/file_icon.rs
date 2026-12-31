#[cfg(windows)]
mod win32;

use crate::path::normalize_path;
use std::path::{Path, PathBuf};

/// Lowercase file extensions whose icons are embedded per file or resolved per target
/// rather than shared across all files with the same extension.
const PER_FILE_ICON_EXTENSIONS: &[&str] = &[
    "ani",
    "appref-ms",
    "cpl",
    "cur",
    "exe",
    "ico",
    "lnk",
    "msc",
    "msi",
    "scr",
    "url",
];

/// Cache key identifying how a file's OS icon should be resolved and reused.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum IconCacheKey {
    /// Shared across all files with the same normalized lowercase extension (no leading dot).
    Extension(String),
    /// Shared across all files without an extension (e.g., `Makefile`, `LICENSE`).
    NoExtension,
    /// Unique to an individual file path (e.g., `.exe`, `.lnk`, `.ico`).
    Path(PathBuf),
}

impl IconCacheKey {
    /// Classifies `path` into an extension-level, no-extension, or per-path cache key.
    pub fn for_file(path: &Path) -> Self {
        let Some(ext) = path.extension().and_then(|ext| ext.to_str()) else {
            return Self::NoExtension;
        };
        if ext.is_empty() {
            return Self::NoExtension;
        }
        let lower = ext.to_ascii_lowercase();
        if is_per_file_icon_extension(&lower) {
            Self::Path(normalized_path_key(path))
        } else {
            Self::Extension(lower)
        }
    }

    /// Returns the normalized path when this key is path-scoped (`IconCacheKey::Path`).
    pub fn path(&self) -> Option<&Path> {
        match self {
            Self::Path(path) => Some(path.as_path()),
            Self::Extension(_) | Self::NoExtension => None,
        }
    }
}

/// Request payload pairing a cache key with the concrete file path to resolve.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IconRequest {
    pub key: IconCacheKey,
    pub path: PathBuf,
}

impl IconRequest {
    /// Creates an [`IconRequest`] for `path` with its derived [`IconCacheKey`].
    pub fn for_file(path: PathBuf) -> Self {
        let key = IconCacheKey::for_file(&path);
        Self { key, path }
    }
}

/// Raw 32-bit straight BGRA8 bitmap extracted from an OS file icon.
///
/// Pixel layout is top-down (`width * height * 4` bytes, `[B, G, R, A]` per pixel),
/// matching GPUI's `RenderImage` format directly without channel swapping.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShellIconBitmap {
    width: u32,
    height: u32,
    bgra: Vec<u8>,
}

impl ShellIconBitmap {
    /// Constructs a validated [`ShellIconBitmap`] from dimensions and raw top-down BGRA8 bytes.
    ///
    /// Returns `None` if either dimension is zero or `bgra.len()` does not match `width * height * 4`.
    pub fn new(width: u32, height: u32, bgra: Vec<u8>) -> Option<Self> {
        if width == 0 || height == 0 {
            return None;
        }
        let expected_len = usize::try_from(width)
            .ok()?
            .checked_mul(usize::try_from(height).ok()?)?
            .checked_mul(4)?;
        if bgra.len() != expected_len {
            return None;
        }
        Some(Self {
            width,
            height,
            bgra,
        })
    }

    /// Bitmap width in pixels.
    pub fn width(&self) -> u32 {
        self.width
    }

    /// Bitmap height in pixels.
    pub fn height(&self) -> u32 {
        self.height
    }

    /// Raw top-down BGRA8 pixel bytes.
    pub fn bgra(&self) -> &[u8] {
        &self.bgra
    }

    /// Consumes the bitmap and returns `(width, height, bgra)`.
    pub fn into_parts(self) -> (u32, u32, Vec<u8>) {
        (self.width, self.height, self.bgra)
    }
}

/// Resolves a batch of file icon requests using the platform's native shell icon API.
///
/// Returns a vector of the same length as `requests`, with `None` for any entry whose
/// icon could not be obtained (or on non-Windows platforms).
pub fn resolve_file_icons_batch(requests: &[IconRequest]) -> Vec<Option<ShellIconBitmap>> {
    #[cfg(windows)]
    {
        win32::resolve_file_icons_batch(requests)
    }

    #[cfg(not(windows))]
    {
        vec![None; requests.len()]
    }
}

/// Resolves a single file icon request using the platform's native shell icon API.
pub fn resolve_file_icon(request: &IconRequest) -> Option<ShellIconBitmap> {
    resolve_file_icons_batch(std::slice::from_ref(request))
        .into_iter()
        .next()
        .flatten()
}

fn is_per_file_icon_extension(lower_ext: &str) -> bool {
    PER_FILE_ICON_EXTENSIONS.contains(&lower_ext)
}

fn normalized_path_key(path: &Path) -> PathBuf {
    let normalized = normalize_path(path);
    #[cfg(windows)]
    {
        match normalized.to_str() {
            Some(s) => PathBuf::from(s.to_lowercase()),
            None => normalized,
        }
    }
    #[cfg(not(windows))]
    {
        normalized
    }
}

#[cfg(any(windows, test))]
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

#[cfg(any(windows, test))]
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

#[cfg(test)]
mod tests {
    use super::{
        IconCacheKey, IconRequest, ShellIconBitmap, apply_legacy_mask, decode_monochrome_mask,
    };
    use std::path::{Path, PathBuf};

    #[test]
    fn classifies_regular_extensions_case_insensitively() {
        assert_eq!(
            IconCacheKey::for_file(Path::new("src/main.rs")),
            IconCacheKey::Extension("rs".to_string())
        );
        assert_eq!(
            IconCacheKey::for_file(Path::new("README.TXT")),
            IconCacheKey::Extension("txt".to_string())
        );
        assert_eq!(
            IconCacheKey::for_file(Path::new("archive.tar.GZ")),
            IconCacheKey::Extension("gz".to_string())
        );
        assert_eq!(
            IconCacheKey::for_file(Path::new("library.dll")),
            IconCacheKey::Extension("dll".to_string())
        );
    }

    #[test]
    fn classifies_extensionless_and_dotfiles_as_no_extension() {
        assert_eq!(
            IconCacheKey::for_file(Path::new("Makefile")),
            IconCacheKey::NoExtension
        );
        assert_eq!(
            IconCacheKey::for_file(Path::new(".gitignore")),
            IconCacheKey::NoExtension
        );
        assert_eq!(
            IconCacheKey::for_file(Path::new("trailing.")),
            IconCacheKey::NoExtension
        );
    }

    #[test]
    fn classifies_per_file_icon_extensions_by_normalized_path() {
        for ext in [
            "exe",
            "EXE",
            "lnk",
            "ico",
            "cur",
            "ani",
            "scr",
            "msi",
            "url",
            "msc",
            "appref-ms",
            "cpl",
        ] {
            let path = PathBuf::from(format!("dir/sub/../tool.{ext}"));
            let key = IconCacheKey::for_file(&path);
            assert!(
                matches!(key, IconCacheKey::Path(_)),
                "expected Path key for .{ext}, got {key:?}"
            );
        }

        let a = IconCacheKey::for_file(Path::new("apps/sub/../tool.exe"));
        let b = IconCacheKey::for_file(Path::new("apps/tool.exe"));
        assert_eq!(a, b);
        assert_ne!(a, IconCacheKey::for_file(Path::new("apps/other.exe")));
    }

    #[cfg(windows)]
    #[test]
    fn path_keys_fold_case_on_windows() {
        let upper = IconCacheKey::for_file(Path::new(r"Apps\Tool.EXE"));
        let lower = IconCacheKey::for_file(Path::new(r"apps\tool.exe"));
        assert_eq!(upper, lower);
    }

    #[test]
    fn shell_icon_bitmap_validates_dimensions_and_length() {
        assert!(ShellIconBitmap::new(0, 16, Vec::new()).is_none());
        assert!(ShellIconBitmap::new(16, 0, Vec::new()).is_none());
        assert!(ShellIconBitmap::new(2, 2, vec![0; 15]).is_none());
        assert!(ShellIconBitmap::new(2, 2, vec![0; 17]).is_none());

        let bmp = ShellIconBitmap::new(2, 2, vec![255; 16]).expect("valid 2x2 BGRA bitmap");
        assert_eq!(bmp.width(), 2);
        assert_eq!(bmp.height(), 2);
        assert_eq!(bmp.bgra().len(), 16);
        let (w, h, bytes) = bmp.into_parts();
        assert_eq!((w, h, bytes.len()), (2, 2, 16));
    }

    #[test]
    fn icon_request_preserves_original_path() {
        let path = PathBuf::from("folder/app.exe");
        let req = IconRequest::for_file(path.clone());
        assert_eq!(req.path, path);
        assert!(matches!(req.key, IconCacheKey::Path(_)));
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
}
