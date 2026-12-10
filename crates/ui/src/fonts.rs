//! Google Sans Flex, bundled as fixed weights.
//!
//! GPUI ignores a variable font's weight axis (semibold renders as regular), so the
//! weights are cut from the variable font with `fonttools varLib.instancer`
//! (see docs/spike-gpui-2026-12-10.md). Licence: assets/fonts/google-sans-flex/OFL.txt.

use std::borrow::Cow;

pub const FAMILY: &str = "Google Sans Flex";

const REGULAR: &[u8] =
    include_bytes!("../../../assets/fonts/google-sans-flex/GoogleSansFlex-Regular.ttf");
const MEDIUM: &[u8] =
    include_bytes!("../../../assets/fonts/google-sans-flex/GoogleSansFlex-Medium.ttf");
const SEMIBOLD: &[u8] =
    include_bytes!("../../../assets/fonts/google-sans-flex/GoogleSansFlex-SemiBold.ttf");
const BOLD: &[u8] =
    include_bytes!("../../../assets/fonts/google-sans-flex/GoogleSansFlex-Bold.ttf");

pub fn load(cx: &gpui::App) -> anyhow::Result<()> {
    cx.text_system().add_fonts(vec![
        Cow::Borrowed(REGULAR),
        Cow::Borrowed(MEDIUM),
        Cow::Borrowed(SEMIBOLD),
        Cow::Borrowed(BOLD),
    ])
}
