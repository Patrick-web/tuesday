//! People as round avatars with their initials; the full name shows on hover.

use gpui::{ElementId, SharedString, div, prelude::*, px};
use gpui_kit::component::tooltip::Tooltip;
use tuesday_columns::{FmtCtx, PersonRef};
use tuesday_ui::theme::{Theme, avatar_color};

const SIZE: f32 = 24.;
/// Avatars shown before "+N".
const SHOWN: usize = 3;

/// "Ada Grace Lovelace" → "AG"; "Grace" → "G".
pub fn initials(name: &str) -> SharedString {
    let mut words = name.split_whitespace();
    let first = words.next().and_then(|w| w.chars().next());
    let second = words.next().and_then(|w| w.chars().next());
    first
        .into_iter()
        .chain(second)
        .flat_map(char::to_uppercase)
        .collect::<String>()
        .into()
}

fn name_of(p: &PersonRef, ctx: &FmtCtx) -> String {
    match p {
        PersonRef::Person(id) => ctx.users.get(id).cloned(),
        PersonRef::Team(id) => ctx.teams.get(id).cloned(),
    }
    .unwrap_or_else(|| "Someone".into())
}

/// Overlapping avatars for the people in a cell, then "+N" when there are more.
/// `id` must be unique per cell (avatars need ids for their tooltips).
pub fn avatars(
    id: impl Into<ElementId>,
    people: &[PersonRef],
    ctx: &FmtCtx,
    theme: &Theme,
) -> gpui::Stateful<gpui::Div> {
    let id: ElementId = id.into();
    let names: Vec<String> = people.iter().map(|p| name_of(p, ctx)).collect();
    let extra = names.len().saturating_sub(SHOWN);
    let all = names.join(", ");
    div()
        .id(id)
        .flex()
        .items_center()
        .children(names.iter().take(SHOWN).enumerate().map(|(i, name)| {
            let team = matches!(people[i], PersonRef::Team(_));
            div()
                .size(px(SIZE))
                .flex_none()
                .when(i > 0, |d| d.ml(px(-6.)))
                // Teams are rounded squares, people circles.
                .when(team, |d| d.rounded(px(6.)))
                .when(!team, |d| d.rounded_full())
                .border_2()
                .border_color(theme.surface)
                .bg(avatar_color(name))
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(10.))
                .text_color(theme.on_fill)
                .child(initials(name))
        }))
        .when(extra > 0, |d| {
            d.child(
                div()
                    .ml(px(4.))
                    .text_size(px(11.))
                    .text_color(theme.text_muted)
                    .child(SharedString::from(format!("+{extra}"))),
            )
        })
        .tooltip(move |window, cx| Tooltip::new(all.clone()).build(window, cx))
}

#[cfg(test)]
mod tests {
    use super::initials;

    #[test]
    fn initials_from_names() {
        assert_eq!(initials("Ada Grace Lovelace").as_ref(), "AG");
        assert_eq!(initials("grace").as_ref(), "G");
        assert_eq!(initials("  ").as_ref(), "");
        assert_eq!(initials("Émile Zola").as_ref(), "ÉZ");
    }
}
