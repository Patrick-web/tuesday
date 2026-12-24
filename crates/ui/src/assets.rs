//! Images the app draws: GPUI Kit's icons plus a few of Tuesday's own (from Lucide,
//! ISC licence), under `tuesday/`.

use std::borrow::Cow;

use gpui::{AssetSource, Result, SharedString};

/// Tuesday's own icons, by path.
const OWN: &[(&str, &[u8])] = &[
    ("tuesday/pin.svg", include_bytes!("../icons/pin.svg")),
    ("tuesday/fold.svg", include_bytes!("../icons/fold.svg")),
    ("tuesday/unfold.svg", include_bytes!("../icons/unfold.svg")),
    ("tuesday/cloud.svg", include_bytes!("../icons/cloud.svg")),
    (
        "tuesday/corner-down-right.svg",
        include_bytes!("../icons/corner-down-right.svg"),
    ),
    (
        "tuesday/cloud-off.svg",
        include_bytes!("../icons/cloud-off.svg"),
    ),
    (
        "tuesday/cloud-upload.svg",
        include_bytes!("../icons/cloud-upload.svg"),
    ),
    (
        "tuesday/cloud-check.svg",
        include_bytes!("../icons/cloud-check.svg"),
    ),
    ("tuesday/pencil.svg", include_bytes!("../icons/pencil.svg")),
    ("tuesday/grip.svg", include_bytes!("../icons/grip.svg")),
    (
        "tuesday/archive.svg",
        include_bytes!("../icons/archive.svg"),
    ),
    (
        "tuesday/pin-off.svg",
        include_bytes!("../icons/pin-off.svg"),
    ),
];

/// Pass to `Application::with_assets`.
pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if let Some((_, bytes)) = OWN.iter().find(|(p, _)| *p == path) {
            return Ok(Some(Cow::Borrowed(bytes)));
        }
        gpui_kit::assets::Assets.load(path)
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut all = gpui_kit::assets::Assets.list(path)?;
        all.extend(
            OWN.iter()
                .filter(|(p, _)| p.starts_with(path))
                .map(|(p, _)| SharedString::from(*p)),
        );
        Ok(all)
    }
}
