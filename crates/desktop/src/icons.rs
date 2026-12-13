//! The icons the app draws: gpui-kit's default set, plus the few more it
//! picks from the same Lucide set here. Each embeds only what it lists.

use std::borrow::Cow;

use gpui_kit::{AssetSource, Result, SharedString};

gpui_kit::assets::icon_assets!(
    Extra,
    [
        MessageSquare,
        GitPullRequest,
        RotateCcwClock,
        Trash,
        ListFilter
    ]
);

/// Comments, in the top bar.
pub const COMMENTS: &str = "icons/message-square.svg";
/// A pull request's review, in the top bar.
pub const PULL_REQUEST: &str = "icons/git-pull-request.svg";
/// The live History, in the top bar.
pub const HISTORY: &str = "icons/rotate-ccw-clock.svg";
/// Discard, in the file panel.
pub const DISCARD: &str = "icons/trash.svg";
/// Filters, on the home screen's pull requests.
pub const FILTER: &str = "icons/list-filter.svg";
/// Load again, on the home screen's pull requests. In gpui-kit's set.
pub const REFRESH: &str = "icons/refresh-cw.svg";
/// Open in editor, in the file panel.
pub const OPEN: &str = "icons/external-link.svg";

/// The app's assets: the extra icons, then gpui-kit's own.
pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if let Some(bytes) = Extra.load(path)? {
            return Ok(Some(bytes));
        }
        gpui_kit::assets::Assets.load(path)
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut paths = gpui_kit::assets::Assets.list(path)?;
        paths.extend(Extra.list(path)?);
        paths.sort();
        paths.dedup();
        Ok(paths)
    }
}

#[cfg(test)]
mod tests {
    use super::{Assets, COMMENTS, DISCARD, HISTORY, OPEN, PULL_REQUEST};
    use gpui_kit::AssetSource;

    #[test]
    fn the_extra_icons_and_the_default_ones_load() {
        for path in [
            COMMENTS,
            HISTORY,
            PULL_REQUEST,
            DISCARD,
            OPEN,
            "icons/bell.svg",
        ] {
            assert!(Assets.load(path).unwrap().is_some(), "{path}");
        }
    }
}
