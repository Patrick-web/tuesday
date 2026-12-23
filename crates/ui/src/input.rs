//! A single-line text input. The editing itself (IME, selection, clipboard, undo,
//! word moves, mouse) is GPUI Kit's `Input`; this wrapper keeps Tuesday's small API:
//! `Changed`, `Submit` (Enter) and `Cancel` (Escape), with size and colour from the
//! parent.
//!
//! The kit's state needs a window to be created, and many owners (the board, the task
//! window) are made where there is none. So the state is made on first draw, and text
//! set before then waits in `pending`. Focus goes to our own handle, which hands it to
//! the kit's input when drawn.

use gpui::{
    App, Context, Entity, EventEmitter, FocusHandle, Focusable, SharedString, Subscription, Window,
    div, prelude::*,
};
use gpui_kit::component::input::{
    Escape, Input, InputEvent as KitEvent, InputState, MoveDown, MoveUp,
};

/// The clipboard and selection actions, for the Edit menu.
pub use gpui_kit::component::input::{Copy, Cut, Paste, SelectAll};

/// What a [`TextInput`] reports to whoever owns it.
#[derive(Debug, Clone, PartialEq)]
pub enum InputEvent {
    Changed,
    /// Enter.
    Submit,
    /// Shift-Enter.
    SubmitBack,
    /// Escape.
    Cancel,
    /// ↑ and ↓: a single line has nowhere to go, so the owner gets them (a list to
    /// move through, say).
    Up,
    Down,
}

/// One line of editable text.
pub struct TextInput {
    focus: FocusHandle,
    placeholder: SharedString,
    state: Option<Entity<InputState>>,
    /// Text set before the state exists, or since the last draw.
    pending: Option<SharedString>,
    _sub: Option<Subscription>,
}

impl EventEmitter<InputEvent> for TextInput {}

impl TextInput {
    pub fn new(placeholder: impl Into<SharedString>, cx: &mut Context<Self>) -> Self {
        Self {
            focus: cx.focus_handle(),
            placeholder: placeholder.into(),
            state: None,
            pending: None,
            _sub: None,
        }
    }

    pub fn text(&self, cx: &App) -> SharedString {
        match (&self.pending, &self.state) {
            (Some(t), _) => t.clone(),
            (None, Some(s)) => s.read(cx).value(),
            (None, None) => SharedString::default(),
        }
    }

    /// Replace the text and select all of it (typing replaces it). Shown on the next draw.
    pub fn set_text(&mut self, text: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.pending = Some(text.into());
        cx.notify();
    }

    /// Whether the caret is in this input.
    pub fn is_focused(&self, window: &Window, cx: &App) -> bool {
        self.focus.contains_focused(window, cx)
    }

    fn state(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Entity<InputState> {
        if let Some(s) = &self.state {
            return s.clone();
        }
        let placeholder = self.placeholder.clone();
        let state = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
        self._sub = Some(cx.subscribe(&state, |this, _, e: &KitEvent, cx| {
            if this.pending.is_some() {
                return;
            }
            match e {
                KitEvent::Change => cx.emit(InputEvent::Changed),
                KitEvent::PressEnter { shift: true, .. } => cx.emit(InputEvent::SubmitBack),
                KitEvent::PressEnter { .. } => cx.emit(InputEvent::Submit),
                KitEvent::Focus | KitEvent::Blur => {}
            }
        }));
        self.state = Some(state.clone());
        state
    }
}

impl Focusable for TextInput {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for TextInput {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let state = self.state(window, cx);
        if let Some(text) = self.pending.take() {
            state.update(cx, |s, cx| {
                s.set_value(text, window, cx);
                s.select_all(window, cx);
            });
        }
        if self.focus.is_focused(window) {
            // Focus was given to this input: hand it to the kit's editor inside.
            state.update(cx, |s, cx| s.focus(window, cx));
        }
        div()
            .key_context("TextInput")
            .track_focus(&self.focus)
            .w_full()
            // The kit's input passes Escape on when it has nothing of its own to close.
            .on_action(cx.listener(|_, _: &Escape, _, cx| cx.emit(InputEvent::Cancel)))
            // Taken before the kit's input sees them: it would keep them.
            .capture_action(cx.listener(|_, _: &MoveUp, _, cx| {
                cx.stop_propagation();
                cx.emit(InputEvent::Up)
            }))
            .capture_action(cx.listener(|_, _: &MoveDown, _, cx| {
                cx.stop_propagation();
                cx.emit(InputEvent::Down)
            }))
            .child(Input::new(&state).appearance(false))
    }
}
