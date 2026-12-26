//! The Updates page: whether Tuesday keeps itself up to date.

use gpui::{App, Window};
use gpui_kit::component::setting::{SettingField, SettingGroup, SettingItem, SettingPage};

use super::Pages;
use crate::settings;

pub fn page(_: &Pages, _: &mut Window, _: &mut App) -> SettingPage {
    SettingPage::new("Updates").group(
        SettingGroup::new()
            .title(concat!("Tuesday ", env!("CARGO_PKG_VERSION")))
            .item(
                SettingItem::new(
                    "Update automatically",
                    SettingField::switch(
                        |cx: &App| settings::get(cx).updates.automatic,
                        |on: bool, cx: &mut App| {
                            settings::update(cx, |s| s.updates.automatic = on)
                        },
                    )
                    .default_value(true),
                )
                .description(
                    "New versions download in the background. Tuesday never restarts by itself: the status bar offers it. When this is off, use Tuesday → Check for Updates….",
                )
                .keywords(["update", "upgrade", "version", "automatic", "download"]),
            ),
    )
}
