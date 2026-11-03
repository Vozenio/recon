//! Short motion that carries information. Every helper takes `reduce_motion` (from
//! `cx.reduce_motion()`) and shows the settled state at once when the system asks for it.
use gpui_kit::{Animation, AnimationExt as _, AnyElement, ElementId, IntoElement, Rgba, Styled};
use std::time::Duration;

/// Fades an element in over `millis`, so it grows out of what opened it instead of snapping in.
pub fn fade_in<E: Styled + IntoElement + 'static>(
    element: E,
    id: impl Into<ElementId>,
    millis: u64,
    reduce_motion: bool,
) -> AnyElement {
    if reduce_motion {
        return element.into_any_element();
    }
    element
        .with_animation(
            id,
            Animation::new(Duration::from_millis(millis)),
            |element, delta| element.opacity(delta),
        )
        .into_any_element()
}

/// A tint over the parent (which must be positioned) that fades from `peak` opacity to nothing.
/// Used to mark a row that has just arrived.
pub fn flash_overlay(
    colour: Rgba,
    id: impl Into<ElementId>,
    millis: u64,
    peak: f32,
) -> impl IntoElement {
    gpui_kit::div()
        .absolute()
        .inset_0()
        .bg(colour)
        .with_animation(
            id,
            Animation::new(Duration::from_millis(millis)),
            move |flash, delta| flash.opacity(peak * (1.0 - delta)),
        )
}
