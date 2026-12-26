use rune::{Curve, Easing, Edge, El, Icon, Transition, col, icon};

use crate::Theme;

static BARS: Icon = Icon::svg("LOGO_BARS", include_str!("../../assets/logo-bars.svg"));
static LINK: Icon = Icon::svg("LOGO_LINK", include_str!("../../assets/logo-link.svg"));
static NAME: Icon = Icon::svg("LOGO_NAME", include_str!("../../assets/logo-name.svg"));

/// The name of Nesso as it is drawn, in the color of the text.
pub fn logo(theme: &Theme) -> El {
    pieces(theme, 1.0, |_, piece| piece)
}

/// The same, larger, that draws itself when it appears.
pub fn opening_logo(theme: &Theme) -> El {
    pieces(theme, 4.2, |at, piece| {
        let (delay, enter) = [
            (0.0, Transition::reveal(Edge::Top)),
            (0.11, Transition::reveal(Edge::Bottom)),
            (
                0.17,
                Transition::offset(8.0, 0.0).combined(Transition::opacity()),
            ),
        ][at];
        let motion = Curve::tween(0.19, Easing::EASE_OUT);
        let piece = piece.transition(enter).transition_motion(motion, motion);
        piece.enter_delay(delay)
    })
}

/// The bars of the N, what links them, and the name, one over the other.
fn pieces(theme: &Theme, scale: f32, each: impl Fn(usize, El) -> El) -> El {
    // An icon is a square, and this one is much wider than tall.
    let (width, height) = (85.0 * scale, 20.0 * scale);
    let pieces = [&BARS, &LINK, &NAME].into_iter().enumerate();
    let pieces = pieces.map(|(at, piece)| {
        let drawn = icon(piece, width).color(theme.c.text_base).a11y_hidden();
        let drawn = drawn.absolute(0.0, (height - width) / 2.0);
        each(at, col().size(width, height).child(drawn)).absolute(0.0, 0.0)
    });
    col()
        .size(width, height)
        .role("img")
        .label("Nesso")
        .children(pieces)
}
