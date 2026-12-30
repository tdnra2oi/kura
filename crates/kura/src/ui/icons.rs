use gpui_kit::component::{Icon, Sizable as _, Size};
use gpui_kit::{AssetSource, Result, SharedString};
use std::borrow::Cow;

pub(super) use gpui_kit::assets::IconName;

gpui_kit::assets::icon_assets!(
    ExtraIcons,
    [
        Box,
        ClipboardPaste,
        Code,
        FolderPlus,
        FolderTree,
        Pencil,
        Scissors,
        SquareStack,
        SquareTerminal,
        Trash
    ]
);

/// Composite asset source serving `gpui-kit`'s default component bundle plus
/// the selected Lucide icons Kura uses outside the default set.
#[derive(Clone, Copy, Debug, Default)]
pub struct KuraAssets;

impl AssetSource for KuraAssets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if let Some(bytes) = ExtraIcons.load(path)? {
            return Ok(Some(bytes));
        }
        gpui_kit::assets::Assets.load(path)
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut paths = gpui_kit::assets::Assets.list(path)?;
        for extra in ExtraIcons.list(path)? {
            if !paths.contains(&extra) {
                paths.push(extra);
            }
        }
        Ok(paths)
    }
}

/// Builds a sized `gpui-kit` SVG icon that inherits the surrounding text color
/// unless overridden by `.text_color(...)`.
pub(super) fn ui_icon(name: IconName, size: Size) -> Icon {
    Icon::new(name).with_size(size)
}

#[cfg(test)]
mod tests {
    use super::{IconName, KuraAssets};
    use gpui_kit::AssetSource as _;

    const KURA_ICONS: &[IconName] = &[
        IconName::ArrowLeft,
        IconName::ArrowRight,
        IconName::ArrowUp,
        IconName::Box,
        IconName::ChevronDown,
        IconName::ChevronRight,
        IconName::ClipboardPaste,
        IconName::Close,
        IconName::Code,
        IconName::Copy,
        IconName::Ellipsis,
        IconName::File,
        IconName::Folder,
        IconName::FolderOpen,
        IconName::FolderPlus,
        IconName::FolderTree,
        IconName::HardDrive,
        IconName::Loader,
        IconName::Minus,
        IconName::PanelLeftClose,
        IconName::PanelLeftOpen,
        IconName::Pencil,
        IconName::Plus,
        IconName::RefreshCw,
        IconName::Scissors,
        IconName::Search,
        IconName::SquareStack,
        IconName::SquareTerminal,
        IconName::Star,
        IconName::StarFill,
        IconName::Trash,
        IconName::TriangleAlert,
    ];

    #[test]
    fn kura_assets_resolves_every_used_icon_as_svg() {
        for &icon in KURA_ICONS {
            let path = icon.path();
            let bytes = KuraAssets
                .load(path.as_ref())
                .unwrap_or_else(|err| panic!("failed to load icon `{path}`: {err}"))
                .unwrap_or_else(|| panic!("missing icon asset `{path}`"));
            let svg = std::str::from_utf8(&bytes)
                .unwrap_or_else(|err| panic!("icon `{path}` is not valid UTF-8: {err}"));
            assert!(
                svg.contains("<svg"),
                "expected SVG markup for `{path}`, got: {svg}"
            );
        }
    }

    #[test]
    fn kura_assets_lists_default_and_extra_icons() {
        let listed = KuraAssets.list("icons/").expect("list icons");
        assert!(listed.contains(&IconName::Folder.path()));
        assert!(listed.contains(&IconName::Box.path()));
        assert!(listed.contains(&IconName::SquareStack.path()));
        assert!(listed.contains(&IconName::Pencil.path()));
        assert!(listed.contains(&IconName::FolderTree.path()));
    }

    #[test]
    fn windows_app_icon_contains_expected_multi_size_frames() {
        let icon_path =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/kura.ico");
        let bytes = std::fs::read(&icon_path)
            .unwrap_or_else(|err| panic!("failed to read `{}`: {err}", icon_path.display()));
        assert!(bytes.len() >= 6, "ICO file too short for ICONDIR header");

        let reserved = u16::from_le_bytes([bytes[0], bytes[1]]);
        let image_type = u16::from_le_bytes([bytes[2], bytes[3]]);
        let count = usize::from(u16::from_le_bytes([bytes[4], bytes[5]]));
        assert_eq!(reserved, 0, "ICONDIR.idReserved must be 0");
        assert_eq!(image_type, 1, "ICONDIR.idType must be 1 (ICO)");
        assert!(
            bytes.len() >= 6 + count * 16,
            "ICO file truncated in ICONDIRENTRY table"
        );

        let mut sizes: Vec<u16> = Vec::with_capacity(count);
        for index in 0..count {
            let entry = &bytes[6 + index * 16..6 + (index + 1) * 16];
            let width = if entry[0] == 0 {
                256
            } else {
                u16::from(entry[0])
            };
            let height = if entry[1] == 0 {
                256
            } else {
                u16::from(entry[1])
            };
            assert_eq!(width, height, "expected square icon frame at index {index}");
            let data_size = u32::from_le_bytes([entry[8], entry[9], entry[10], entry[11]]) as usize;
            let data_offset =
                u32::from_le_bytes([entry[12], entry[13], entry[14], entry[15]]) as usize;
            assert!(
                data_size > 0 && data_offset + data_size <= bytes.len(),
                "icon frame {index} ({width}x{height}) points out of bounds"
            );
            sizes.push(width);
        }
        sizes.sort_unstable();
        assert_eq!(sizes, vec![16, 24, 32, 48, 64, 256]);
    }
}
