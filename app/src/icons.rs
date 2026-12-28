use gpui::{AssetSource, SharedString, Svg, prelude::*, px, svg};
use std::borrow::Cow;

macro_rules! icons { ($($n:literal),*) => { const ALL: &[(&str, &[u8])] = &[$(($n, include_bytes!(concat!("../../assets/icons/", $n, ".svg")))),*]; } }
icons!("eye", "arrows-out-cardinal", "stack", "sliders-horizontal", "caret-down", "caret-up", "caret-left", "caret-right", "play", "pause", "arrow-counter-clockwise", "arrow-clockwise", "game-controller", "file-arrow-down", "folder-open", "export", "camera", "gif", "corners-out", "shuffle", "palette", "package", "check", "stop", "magnifying-glass", "lightning");
pub struct Icons;
impl AssetSource for Icons {
    fn load(&self, path: &str) -> gpui::Result<Option<Cow<'static, [u8]>>> { Ok(ALL.iter().find(|i| i.0 == path).map(|i| Cow::Borrowed(i.1))) }
    fn list(&self, _: &str) -> gpui::Result<Vec<SharedString>> { Ok(ALL.iter().map(|i| i.0.into()).collect()) }
}
pub fn icon(name: &'static str, size: f32) -> Svg { debug_assert!(ALL.iter().any(|i| i.0 == name), "no icon {name}"); svg().path(name).size(px(size)).flex_none() }
