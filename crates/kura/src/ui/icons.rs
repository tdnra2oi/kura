use gpui_kit::component::{Icon, Sizable as _, Size};
use gpui_kit::{AssetSource, Result, SharedString};
use std::borrow::Cow;

pub(super) use gpui_kit::assets::IconName;

gpui_kit::assets::icon_assets!(ExtraIcons, [Box, FolderTree, Pencil, SquareStack]);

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
        IconName::Close,
        IconName::Ellipsis,
        IconName::File,
        IconName::Folder,
        IconName::FolderOpen,
        IconName::FolderTree,
        IconName::HardDrive,
        IconName::Loader,
        IconName::Minus,
        IconName::PanelLeftClose,
        IconName::PanelLeftOpen,
        IconName::Pencil,
        IconName::Plus,
        IconName::RefreshCw,
        IconName::Search,
        IconName::SquareStack,
        IconName::Star,
        IconName::StarFill,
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
}
