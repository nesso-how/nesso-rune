//! Panels beside the main content, with a width the person can drag. The app keeps each width in a
//! [`PaneState`].

use rune::El;
pub use rune_kit::{PaneState, SplitView};

/// Rune Kit's split view without its title bar and rounded corners. Add the panels to it.
pub fn split_view(main: El) -> SplitView {
    SplitView::new(main).titlebar(false).flat_main(true)
}

/// A panel `width` points wide. Dragging never closes it, so it can't disappear by mistake.
pub fn pane(width: f32) -> PaneState {
    PaneState::new(width)
        .range(200.0, 480.0)
        .auto_collapse(false)
}
