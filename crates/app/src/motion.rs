//! Motion and glass: the app's few animations and its see-through (glass) window, in one place so
//! they share timings and one curve.
//!
//! Tuesday is used all day, mostly from the keyboard, so motion is kept for moments that
//! happen now and then (a bar appearing, a change arriving) and never for keyboard paths
//! (the palette, moving around the table, the sidebar shortcut).
//!
//! macOS "Reduce motion" sets GPUI's `reduce_motion`, which shows every animation's last
//! frame at once; "Reduce transparency" turns the glass off. Both are read at start and
//! whenever the window comes back to the front.

use std::time::Duration;

use gpui::{
    Animation, AnimationExt as _, AnyElement, App, ElementId, Global, Hsla, IntoElement, Styled,
    Window, WindowBackgroundAppearance, div, px,
};

/// Small things: a value fading in, a picker opening.
pub const QUICK: Duration = Duration::from_millis(120);
/// Bars and panels entering.
pub const BASE: Duration = Duration::from_millis(200);
/// A row's highlight fading out after it changed.
pub const FLASH: Duration = Duration::from_millis(700);
/// A refused action shaking.
pub const SHAKE: Duration = Duration::from_millis(260);
/// A one-off pulse (the sync dot when everything has been sent).
pub const PULSE: Duration = Duration::from_millis(420);

/// Ease-out, `cubic-bezier(0.23, 1, 0.32, 1)`: quick to start, gentle to land.
pub fn ease_out(t: f32) -> f32 {
    cubic_bezier(0.23, 1.0, 0.32, 1.0, t)
}

/// The y of a CSS-style cubic Bézier at x = `x` (both ends fixed at 0 and 1).
fn cubic_bezier(x1: f32, y1: f32, x2: f32, y2: f32, x: f32) -> f32 {
    let x = x.clamp(0., 1.);
    let curve = |a: f32, b: f32, t: f32| {
        let u = 1. - t;
        3. * u * u * t * a + 3. * u * t * t * b + t * t * t
    };
    let slope = |a: f32, b: f32, t: f32| {
        let u = 1. - t;
        3. * u * u * a + 6. * u * t * (b - a) + 3. * t * t * (1. - b)
    };
    // Newton's method finds the t whose x is `x`; bisection if the slope is flat.
    let mut t = x;
    for _ in 0..8 {
        let dx = curve(x1, x2, t) - x;
        if dx.abs() < 1e-5 {
            return curve(y1, y2, t);
        }
        let d = slope(x1, x2, t);
        if d.abs() < 1e-6 {
            break;
        }
        t = (t - dx / d).clamp(0., 1.);
    }
    let (mut lo, mut hi) = (0f32, 1f32);
    for _ in 0..20 {
        t = (lo + hi) / 2.;
        if curve(x1, x2, t) < x {
            lo = t;
        } else {
            hi = t;
        }
    }
    curve(y1, y2, t)
}

/// A one-off animation of `d` on the shared curve.
pub fn animation(d: Duration) -> Animation {
    Animation::new(d).with_easing(ease_out)
}

/// Fade in once, the first time the element shows (a new `id` plays it again).
pub fn fade_in<E: Styled + IntoElement + 'static>(
    el: E,
    id: impl Into<ElementId>,
    d: Duration,
) -> impl IntoElement {
    el.with_animation(id, animation(d), |el, t| el.opacity(t))
}

/// Fade from `from` (0–1) up to full, once.
pub fn fade_from<E: Styled + IntoElement + 'static>(
    el: E,
    id: impl Into<ElementId>,
    d: Duration,
    from: f32,
) -> impl IntoElement {
    el.with_animation(id, animation(d), move |el, t| {
        el.opacity(from + (1. - from) * t)
    })
}

/// Fade in while rising `distance` px into place.
pub fn rise_in<E: Styled + IntoElement + 'static>(
    el: E,
    id: impl Into<ElementId>,
    d: Duration,
    distance: f32,
) -> impl IntoElement {
    el.relative()
        .with_animation(id, animation(d), move |el, t| {
            el.top(px(distance * (1. - t))).opacity(t)
        })
}

/// Shake sideways, 4 px, fading out: "that didn't work". Plays when it first shows.
pub fn shake<E: Styled + IntoElement + 'static>(
    el: E,
    id: impl Into<ElementId>,
) -> impl IntoElement {
    el.relative()
        .with_animation(id, Animation::new(SHAKE), |el, t| {
            let x = (t * std::f32::consts::PI * 6.).sin() * 4. * (1. - t);
            el.left(px(x))
        })
}

/// Text that starts in `accent` and settles back to `base`, once: "that worked".
pub fn glow<E: Styled + IntoElement + 'static>(
    el: E,
    id: impl Into<ElementId>,
    base: Hsla,
    accent: Hsla,
) -> impl IntoElement {
    el.with_animation(id, animation(PULSE), move |el, t| {
        el.text_color(base.blend(accent.opacity(1. - t)))
    })
}

/// A highlight over a row that holds for `hold`, then fades out over [`FLASH`]. Put it
/// first in a `relative()` row so the row's content draws over it. With Reduce motion
/// it stays at half strength, without fading, for as long as the caller shows it.
pub fn flash(id: impl Into<ElementId>, color: Hsla, hold: Duration, cx: &App) -> AnyElement {
    let overlay = div().absolute().top_0().left_0().size_full();
    if cx.reduce_motion() {
        return overlay.bg(color.opacity(0.5)).into_any_element();
    }
    let total = hold + FLASH;
    let held = hold.as_secs_f32() / total.as_secs_f32();
    overlay
        .bg(color)
        .with_animation(id, Animation::new(total), move |el, t| {
            let fade = if t <= held {
                0.
            } else {
                ease_out((t - held) / (1. - held))
            };
            el.bg(color.opacity(1. - fade))
        })
        .into_any_element()
}

/// What macOS asks for, read at start and when the window comes back to the front.
#[derive(Default)]
struct System {
    reduce_transparency: bool,
}

impl Global for System {}

/// Read macOS's Reduce motion and Reduce transparency settings.
pub fn read_system(cx: &mut App) {
    #[cfg(target_os = "macos")]
    let (motion, transparency) = {
        let ws = objc2_app_kit::NSWorkspace::sharedWorkspace();
        (
            ws.accessibilityDisplayShouldReduceMotion(),
            ws.accessibilityDisplayShouldReduceTransparency(),
        )
    };
    #[cfg(not(target_os = "macos"))]
    let (motion, transparency) = (false, true);
    // Test runs photograph the window: no animation half-way, no desktop showing through.
    // `TUESDAY_GLASS=1` keeps the glass on in a test run, to photograph it.
    let bench = std::env::var_os("TUESDAY_BENCH").is_some();
    let force_glass = std::env::var_os("TUESDAY_GLASS").is_some();
    cx.set_reduce_motion(motion || bench);
    cx.set_global(System {
        reduce_transparency: !force_glass && (transparency || bench),
    });
}

/// Whether the window should be glass: the setting is on and macOS doesn't ask for less
/// transparency.
pub fn glass(cx: &App) -> bool {
    crate::settings::get(cx).appearance.translucent_window
        && !cx
            .try_global::<System>()
            .is_some_and(|s| s.reduce_transparency)
}

/// Make the window and its backgrounds match [`glass`]. Cheap when nothing changed. Call it
/// once the kit's root exists (it paints a solid background of its own, cleared here).
pub fn apply_glass(window: &mut Window, cx: &mut App) {
    let on = glass(cx);
    if let Some(Some(root)) = window.root::<gpui_kit::base::Root>() {
        root.update(cx, |r, cx| {
            let clear = cx.global::<tuesday_ui::Theme>().bg.opacity(0.);
            let want = on.then(|| clear.into());
            if r.style().background != want {
                r.style().background = want;
                cx.notify();
            }
        });
    }
    use tuesday_settings::GlassAmount;
    use tuesday_ui::theme::Glass;
    let glass = match (on, crate::settings::get(cx).appearance.glass_amount) {
        (false, _) => Glass::Off,
        (true, GlassAmount::Subtle) => Glass::Subtle,
        (true, GlassAmount::Medium) => Glass::Medium,
        (true, GlassAmount::Strong) => Glass::Strong,
    };
    let was_glass = cx.global::<tuesday_ui::Theme>().is_glass();
    if cx.global::<tuesday_ui::Theme>().glass != glass {
        tuesday_ui::theme::set_glass(glass, cx);
    }
    if was_glass == on {
        return;
    }
    window.set_background_appearance(if on {
        WindowBackgroundAppearance::Blurred
    } else {
        WindowBackgroundAppearance::Opaque
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ease_out_starts_fast_and_lands() {
        assert_eq!(ease_out(0.), 0.);
        assert!((ease_out(1.) - 1.).abs() < 1e-4);
        // Most of the way there by a third of the time.
        assert!(ease_out(0.33) > 0.8, "{}", ease_out(0.33));
        let mut last = 0.;
        for i in 1..=20 {
            let y = ease_out(i as f32 / 20.);
            assert!(y >= last);
            last = y;
        }
    }
}
