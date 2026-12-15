use gpui::{AssetSource, ImageSource, Img, Resource, SharedString, img};

use std::borrow::Cow;

// A bare filename can parse as a URI. The embedded loader also converts SVG
// pixels to the BGRA order that GPUI's Windows renderer expects.
pub(super) fn artwork(path: &'static str) -> Img {
    img(ImageSource::Resource(Resource::Embedded(path.into())))
}

pub(in crate::studio) struct Assets;
impl AssetSource for Assets {
    fn load(&self, path: &str) -> anyhow::Result<Option<Cow<'static, [u8]>>> {
        let d = match path {
            "motarjem.svg" => {
                return Ok(Some(Cow::Borrowed(include_bytes!(
                    "../../../assets/motarjem.svg"
                ))));
            }
            "upload.svg" => "M12 16V3m-7 7 7-7 7 7M3 15v4a2 2 0 0 0 2 2h14a2 2 0 0 0 2-2v-4",
            "diamond.svg" => {
                return Ok(Some(Cow::Borrowed(
                    br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><path d="M8 0 16 8 8 16 0 8Z"/></svg>"#,
                )));
            }
            "play.svg" => "M6 4 20 12 6 20Z",
            "pause.svg" => "M8 5v14M16 5v14",
            "volume.svg" => "M3 9h4l5-4v14l-5-4H3z M15 9q3 3 0 6 M18 6q6 6 0 12",
            "mute.svg" => "M3 9h4l5-4v14l-5-4H3z M16 10l5 5m0-5-5 5",
            "trash.svg" => {
                "M3 6h18M9 6V4a1 1 0 0 1 1-1h4a1 1 0 0 1 1 1v2M5 6l1 14a2 2 0 0 0 2 2h8a2 2 0 0 0 2-2l1-14M10 10v8m4-8v8"
            }
            "pencil.svg" => "M3 21l1-5L16.5 3.5a2.83 2.83 0 0 1 4 4L8 20z M14 6l4 4",
            "fit.svg" => "M7 6V3h10v3M7 18v3h10v-3M3 9h18v6H3z",
            "fill.svg" => "M5 3v14a2 2 0 0 0 2 2h14M3 5h14a2 2 0 0 1 2 2v14",
            "align-right.svg" => "M3 6h18M9 12h12M6 18h15",
            "align-center.svg" => "M3 6h18M6 12h12M4 18h16",
            "align-left.svg" => "M3 6h18M3 12h12M3 18h15",
            "top.svg" => "M3 4h18M8 8v11M16 8v7",
            "middle.svg" => "M3 12h18M8 4v16M16 7v10",
            "bottom.svg" => "M3 20h18M8 5v11M16 9v7",
            "update.svg" => "M21 12a9 9 0 1 1-18 0 9 9 0 0 1 18 0M12 16V8m-4 4 4-4 4 4",
            _ => return gpui_component_assets::Assets.load(path),
        };
        Ok(Some(Cow::Owned(format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="black" stroke-linecap="round" stroke-linejoin="round" stroke-width="2"><path d="{d}"/></svg>"#).into_bytes())))
    }
    fn list(&self, path: &str) -> anyhow::Result<Vec<SharedString>> {
        gpui_component_assets::Assets.list(path)
    }
}
