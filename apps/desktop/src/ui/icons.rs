//! GPUI Kit bundles only the icons its own components need; these are the ones this window adds.
use gpui_kit::{assets::{icon_assets, Assets}, AssetSource, Result, SharedString};
use std::borrow::Cow;

icon_assets!(Extra, [Copy, Download, Folder, Minus, Plus, Share2, Trash, Undo2, X]);

pub struct Icons;
impl AssetSource for Icons {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        match Extra.load(path)? {
            Some(icon) => Ok(Some(icon)),
            None => Assets.load(path),
        }
    }
    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut paths = Assets.list(path)?;
        paths.extend(Extra.list(path)?);
        Ok(paths)
    }
}
