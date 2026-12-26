//! The logo that covers the window for a moment when the app starts, so that the document doesn't
//! appear all at once. The document opens meanwhile, and the logo only stays longer if that takes
//! more time.

use crate::window::{Nesso, Phase};
use nesso_ui::{Theme, components::logo::opening_logo};
use rune::{Curve, Easing, El, Transition, Tx, col};

/// Seconds from the first line of the logo until it fades.
const TIME: f64 = 0.43;

/// After the first frame, where Rune moves nothing.
pub fn start(nesso: &mut Nesso, tx: &mut Tx) {
    let until = tx.clock() + TIME;
    nesso.logo = Some(until);
    tx.wake_at(until);
    tx.animated();
}

pub fn poll(nesso: &mut Nesso, now: f64, tx: &mut Tx) -> bool {
    let ready = !matches!(nesso.phase, Phase::Opening);
    let over = nesso.logo.take_if(|until| ready && *until <= now);
    if over.is_some() {
        tx.animated();
    }
    over.is_some()
}

pub fn view(nesso: &Nesso, theme: &Theme, overlays: &mut Vec<El>) {
    // Why the document didn't open comes first.
    if nesso.logo.is_none() || matches!(nesso.phase, Phase::NotOpen(_)) {
        return;
    }
    let fade = Curve::tween(0.13, Easing::EASE_OUT);
    // It covers the document from the start, and only fades away.
    let transition = Transition::asymmetric(Transition::none(), Transition::opacity());
    let cover = col().key("logo").absolute(0.0, 0.0);
    let cover = cover.w_full().h_full().center();
    let cover = cover.fill(theme.c.bg_base).child(opening_logo(theme));
    let cover = cover.transition(transition).transition_motion(fade, fade);
    // The press also does what it does without the logo.
    overlays.push(cover.on_any_press(|nesso: &mut Nesso, _, _, _| nesso.logo = None));
}
