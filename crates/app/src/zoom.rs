//! How large the whole window is drawn.

use crate::window::Nesso;
use nesso_ui::t;
use rune::{App, KeyEvent, MenuItem, Tx};

/// How many times larger each step is.
const STEP: f32 = 1.1;
/// From 0.75 to 1.46 times. Beyond, the panels leave no room for the center.
const STEPS: std::ops::RangeInclusive<i32> = -3..=4;

/// In steps from the actual size.
#[derive(Clone, Copy, Default)]
pub struct Zoom(i32);

impl Zoom {
    pub fn new(steps: i64) -> Self {
        let steps = i32::try_from(steps).unwrap_or_default();
        Self(steps.clamp(*STEPS.start(), *STEPS.end()))
    }

    pub fn steps(self) -> i32 {
        self.0
    }

    pub fn factor(self) -> f32 {
        STEP.powi(self.0)
    }

    fn by(self, steps: i32) -> Self {
        Self::new((self.0 + steps).into())
    }
}

fn enlarge(nesso: &mut Nesso, _: &mut Tx) {
    nesso.zoom = nesso.zoom.by(1);
}

fn reduce(nesso: &mut Nesso, _: &mut Tx) {
    nesso.zoom = nesso.zoom.by(-1);
}

fn reset(nesso: &mut Nesso, _: &mut Tx) {
    nesso.zoom = Zoom::default();
}

pub fn menu(app: App<Nesso>) -> App<Nesso> {
    let item = |title: &str, keys: &str, act: fn(&mut Nesso, &mut Tx)| {
        let keys = keys.parse().expect("the shortcut is written here");
        MenuItem::new(title, act).menu("View").key_equivalent(keys)
    };
    app.menu_item(item(t!("zoom.in"), "mod+=", enlarge))
        .menu_item(item(t!("zoom.out"), "mod+-", reduce))
        .menu_item(item(t!("zoom.reset"), "mod+0", reset))
}

/// Where the system has no menus, and for the + of the keyboards that have it on its own key.
pub fn on_key(nesso: &mut Nesso, key: &KeyEvent, tx: &mut Tx) -> bool {
    if key.is_command('=') || key.is_command('+') {
        enlarge(nesso, tx);
    } else if key.is_command('-') {
        reduce(nesso, tx);
    } else if key.is_command('0') {
        reset(nesso, tx);
    } else {
        return false;
    }
    true
}
