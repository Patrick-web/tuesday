//! The Boards page: how boards open.

use gpui::{App, SharedString, Window};
use gpui_kit::component::setting::{SettingField, SettingGroup, SettingItem, SettingPage};
use tuesday_settings::ViewKind;

use super::Pages;
use crate::settings;

pub fn page(_: &Pages, _: &mut Window, _: &mut App) -> SettingPage {
    let options = ViewKind::ALL
        .into_iter()
        .map(|v| (SharedString::from(v.id()), SharedString::from(v.name())))
        .collect();
    SettingPage::new("Boards").group(
        SettingGroup::new().title("Views").item(
            SettingItem::new(
                "Default view",
                SettingField::dropdown(
                    options,
                    |cx: &App| settings::get(cx).boards.default_view.id().into(),
                    |id: SharedString, cx: &mut App| {
                        let view = ViewKind::from(id.to_string());
                        settings::update(cx, |s| s.boards.default_view = view);
                    },
                )
                .default_value(SharedString::from(ViewKind::Table.id())),
            )
            .description("How a board opens until you pick a view for it with ⌘1, ⌘2 or ⌘3.")
            .keywords(["view", "table", "outline", "columns", "tree", "finder"]),
        ),
    )
}
