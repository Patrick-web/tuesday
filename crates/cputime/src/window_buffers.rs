//! How many screen-sized images the window keeps. Each is width × height × 4 bytes: 29 MB
//! for a full-screen window on a 14-inch MacBook, the largest part of the app's memory.
//! GPUI asks for three and has no setting for it, so this speaks to its layer directly.

use raw_window_handle::HasWindowHandle;

/// Keep two buffers (one on screen, one being drawn), not three. Call it once, when the
/// window opens.
#[cfg(target_os = "macos")]
pub fn use_two(window: &impl HasWindowHandle) {
    if let Some(layer) = metal_layer(window) {
        // SAFETY: `layer` is a CAMetalLayer, whose maximumDrawableCount takes 2 or 3.
        unsafe { objc2::msg_send![&*layer, setMaximumDrawableCount: 2usize] }
    }
}

/// Let go of the buffer that isn't on screen. The next frame makes it again, so this is
/// for a window that has stopped changing.
#[cfg(target_os = "macos")]
pub fn drop_spare(window: &impl HasWindowHandle) {
    use objc2_core_foundation::CGSize;
    let Some(layer) = metal_layer(window) else {
        return;
    };
    // A layer drops its unused buffers when their size changes, and has no other way to
    // ask. The size is put back before anything draws, so nothing is seen.
    // SAFETY: `layer` is a CAMetalLayer; drawableSize is a CGSize property.
    unsafe {
        let size: CGSize = objc2::msg_send![&*layer, drawableSize];
        let other = CGSize::new(size.width + 1.0, size.height);
        let _: () = objc2::msg_send![&*layer, setDrawableSize: other];
        let _: () = objc2::msg_send![&*layer, setDrawableSize: size];
    }
}

#[cfg(target_os = "macos")]
fn metal_layer(
    window: &impl HasWindowHandle,
) -> Option<objc2::rc::Retained<objc2::runtime::AnyObject>> {
    use objc2::{msg_send, rc::Retained, runtime::AnyObject};
    let raw_window_handle::RawWindowHandle::AppKit(handle) = window.window_handle().ok()?.as_raw()
    else {
        return None;
    };
    let class = objc2::runtime::AnyClass::get(c"CAMetalLayer")?;
    // SAFETY: the handle holds a live NSView for as long as `window` is borrowed, and
    // `layer` returns a CALayer or nil. The class is checked before it is used as one.
    unsafe {
        let view = handle.ns_view.cast::<AnyObject>().as_ref();
        let layer: Option<Retained<AnyObject>> = msg_send![view, layer];
        layer.filter(|l| msg_send![&**l, isKindOfClass: class])
    }
}

/// Only macOS's window layer needs this.
#[cfg(not(target_os = "macos"))]
pub fn use_two(_: &impl HasWindowHandle) {}

/// Only macOS's window layer needs this.
#[cfg(not(target_os = "macos"))]
pub fn drop_spare(_: &impl HasWindowHandle) {}
